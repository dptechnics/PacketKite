//! Private scratch storage. Never serialize a spool handle.
use std::{
    io::{Read, Seek, SeekFrom, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::io::AsyncWriteExt;
static USED: AtomicU64 = AtomicU64::new(0);
#[derive(Default)]
struct Budget(u64);
impl Drop for Budget {
    fn drop(&mut self) {
        USED.fetch_sub(self.0, Ordering::Relaxed);
    }
}
struct Storage(std::fs::File, Budget);
pub struct Spool(Arc<Mutex<Storage>>, u64, u64);

impl Budget {
    fn reserve(&mut self, add: u64) -> bool {
        if self.0 + add > 256 << 20
            || USED
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                    (n + add <= 512 << 20).then_some(n + add)
                })
                .is_err()
        {
            return false;
        }
        self.0 += add;
        true
    }
}

/// One anonymous append-only file per recording generation for small bodies.
/// Readers own immutable ranges. The shared budget follows the last range.
#[derive(Clone, Default)]
pub struct Pack(Arc<Mutex<Option<Arc<Mutex<Storage>>>>>);
impl Pack {
    pub(crate) async fn append(&self, bytes: &[u8]) -> Option<Arc<Spool>> {
        let pack = self.clone();
        let data = bytes.to_vec();
        tokio::task::spawn_blocking(move || {
            let mut slot = pack.0.lock().ok()?;
            if slot.is_none() {
                *slot = Some(Arc::new(Mutex::new(Storage(
                    tempfile::tempfile().ok()?,
                    Budget::default(),
                ))));
            }
            let file = slot.as_ref()?.clone();
            let mut storage = file.lock().ok()?;
            let start = storage.0.seek(SeekFrom::End(0)).ok()?;
            let len = data.len() as u64;
            if !storage.1.reserve(len) {
                return None;
            }
            if storage.0.write_all(&data).is_err() {
                // Undo a partial append without touching previously published ranges.
                // If truncation fails, keep any remaining bytes charged to this file.
                let kept = if storage.0.set_len(start).is_ok() {
                    0
                } else {
                    storage
                        .0
                        .metadata()
                        .map_or(len, |m| m.len().saturating_sub(start).min(len))
                };
                storage.1.0 -= len - kept;
                USED.fetch_sub(len - kept, Ordering::Relaxed);
                return None;
            }
            drop(storage);
            Some(Arc::new(Spool(file, start, len)))
        })
        .await
        .ok()
        .flatten()
    }
}
#[derive(Default)]
pub(crate) struct Writer {
    file: Option<tokio::fs::File>,
    budget: Budget,
    stopped: bool,
}
impl Writer {
    fn fail(&mut self) {
        self.file = None;
        self.budget = Budget::default();
        self.stopped = true;
    }
    pub async fn push(&mut self, preview: &[u8], bytes: &[u8]) {
        if self.stopped {
            return;
        }
        let first = self.file.is_none();
        let add = (bytes.len() + if first { preview.len() } else { 0 }) as u64;
        #[cfg(test)]
        if crate::transport::FULL_AFTER
            .try_with(|n| self.budget.0 >= *n as u64)
            .unwrap_or(false)
        {
            self.fail();
            return;
        }
        if !self.budget.reserve(add) {
            self.fail();
            return;
        }
        if first {
            let Ok(Ok(file)) = tokio::task::spawn_blocking(tempfile::tempfile).await else {
                self.fail();
                return;
            };
            self.file = Some(tokio::fs::File::from_std(file));
        }
        if let Some(f) = &mut self.file
            && ((first && f.write_all(preview).await.is_err()) || f.write_all(bytes).await.is_err())
        {
            self.fail()
        }
    }
    pub async fn finish(self) -> Option<Spool> {
        if self.stopped {
            return None;
        }
        let mut f = self.file?;
        f.flush().await.ok()?;
        let len = self.budget.0;
        Some(Spool(
            Arc::new(Mutex::new(Storage(f.into_std().await, self.budget))),
            0,
            len,
        ))
    }
}
impl Spool {
    /// Read at most one requested range on a blocking worker.
    pub fn window(&self, start: u64, limit: usize) -> Result<Vec<u8>, String> {
        let mut storage = self.0.lock().map_err(|_| "Storage unavailable")?;
        let mut out = vec![0; limit.min(self.size().saturating_sub(start) as usize)];
        if !out.is_empty() {
            storage
                .0
                .seek(SeekFrom::Start(self.1 + start))
                .and_then(|_| storage.0.read_exact(&mut out))
                .map_err(|_| "Cannot read temporary body")?;
        }
        Ok(out)
    }
    pub fn size(&self) -> u64 {
        self.2
    }
}
impl crate::transport::Reply {
    pub fn retained(&self) -> u64 {
        self.spool
            .as_ref()
            .map_or(self.preview.len() as u64, |s| s.size())
    }
    pub fn complete(&self) -> bool {
        !self.omitted && self.interrupted.is_none() && self.retained() == self.bytes
    }
    /// Run on a blocking worker. Reads at most the requested window.
    pub fn window(&self, start: u64, len: usize) -> Result<Vec<u8>, String> {
        let count = (self.retained().saturating_sub(start)).min(len as u64) as usize;
        if count == 0 {
            return Ok(vec![]);
        }
        if let Some(file) = &self.spool {
            file.window(start, count)
        } else {
            Ok(self.preview[start as usize..start as usize + count].to_vec())
        }
    }
    pub fn export(
        &self,
        mut out: impl Write,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        if !self.complete() {
            return Err("Incomplete response. Only the retained preview is available.".into());
        }
        let mut pos = 0;
        while pos < self.bytes {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            let data = self.window(pos, 65536)?;
            out.write_all(&data).map_err(|e| e.to_string())?;
            pos += data.len() as u64
        }
        Ok(())
    }
    /// Find a match in either direction, including across page boundaries.
    pub fn find(
        &self,
        key: &[u8],
        start: u64,
        back: bool,
        case: bool,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<u64, String> {
        if key.is_empty() || key.len() > 8192 {
            return Err("Enter 1 to 8192 search bytes".into());
        }
        let mut pos = start.min(self.retained());
        let mut key = key.to_vec();
        if !case {
            key.make_ascii_lowercase()
        }
        let finder = memchr::memmem::Finder::new(&key);
        let rev = memchr::memmem::FinderRev::new(&key);
        while if back { pos > 0 } else { pos < self.retained() } {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            let base = if back { pos.saturating_sub(65536) } else { pos };
            let width = if back { (pos - base) as usize } else { 65536 };
            let mut buf = self.window(base, width + key.len() - 1)?;
            if !case {
                buf.make_ascii_lowercase()
            }
            if let Some(i) = if back {
                rev.rfind(&buf)
            } else {
                finder.find(&buf)
            } {
                return Ok(base + i as u64);
            }
            pos = if back { base } else { pos + 65536 }
        }
        Err("No further match".into())
    }
}

impl crate::transport::Reply {
    /// Copy an explicitly selected retained byte range, even in a partial preview.
    pub fn export_range(
        &self,
        range: std::ops::Range<u64>,
        mut out: impl Write,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        if range.start > range.end || range.end > self.retained() {
            return Err("Selection outside retained data".into());
        }
        let mut at = range.start;
        while at < range.end {
            super::data::check(stop)?;
            let chunk = self.window(at, 65536.min((range.end - at) as usize))?;
            out.write_all(&chunk).map_err(|e| e.to_string())?;
            at += chunk.len() as u64;
        }
        Ok(())
    }
    /// Count non-overlapping matches and select one by absolute position with wraparound.
    pub fn matches(
        &self,
        key: &[u8],
        start: u64,
        back: bool,
        case: bool,
        word: bool,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(u64, u64, u64), String> {
        self.match_range(key, start, back, case, word, stop)
            .map(|(r, n, t)| (r.start, n, t))
    }
    /// Return the original byte range even when Unicode lowercase expands.
    pub fn match_range(
        &self,
        key: &[u8],
        start: u64,
        back: bool,
        case: bool,
        word: bool,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(std::ops::Range<u64>, u64, u64), String> {
        let mut count = 0;
        let (mut first, mut last, mut chosen) = (None, None, None);
        super::search::scan(
            self.retained() as usize,
            key,
            case,
            word,
            |r| {
                super::data::check(stop)?;
                self.window(r.start as u64, r.len())
            },
            |r| {
                count += 1;
                let p = r.start as u64;
                let h = (p..r.end as u64, count);
                first.get_or_insert_with(|| h.clone());
                last = Some(h.clone());
                if back && p < start || !back && p >= start && chosen.is_none() {
                    chosen = Some(h)
                }
            },
        )?;
        let (p, n) = chosen
            .or(if back { last } else { first })
            .ok_or("No matches in retained bytes")?;
        Ok((p, n, count))
    }
}

#[cfg(test)]
mod faults {
    use super::*;
    #[tokio::test]
    async fn beta3_pack_rolls_back_failed_append() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        let file = Arc::new(Mutex::new(Storage(
            std::fs::File::open(temp.path()).unwrap(),
            Budget::default(),
        )));
        let pack = Pack(Arc::new(Mutex::new(Some(file.clone()))));
        assert!(pack.append(b"rejected").await.is_none());
        assert_eq!(file.lock().unwrap().1.0, 0);
        file.lock().unwrap().0 = temp.reopen().unwrap();
        let spool = pack.append(b"ok").await.unwrap();
        assert_eq!(spool.window(0, 2).unwrap(), b"ok");
        assert_eq!(file.lock().unwrap().1.0, 2);
    }
    #[tokio::test]
    async fn failed_spool_releases_budget() {
        let dir = tempfile::tempdir().unwrap();
        let file = std::fs::File::create(dir.path().join("input")).unwrap();
        drop(file);
        let mut w = Writer {
            file: Some(
                tokio::fs::File::open(dir.path().join("input"))
                    .await
                    .unwrap(),
            ),
            ..Default::default()
        };
        w.push(&[], b"partial").await;
        // Tokio can defer the OS write error to the next write or flush.
        w.push(&[], b"second").await;
        assert!(w.finish().await.is_none());
        let mut retry = Writer::default();
        retry.push(&[], b"retry").await;
        assert_eq!(retry.finish().await.unwrap().size(), 5)
    }
}
