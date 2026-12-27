//! Private scratch storage. Never serialize a spool handle.
use std::{
    io::{Read, Seek, SeekFrom, Write},
    sync::{
        Mutex,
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
pub struct Spool(Mutex<std::fs::File>, Budget);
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
        if self.budget.0 + add > 256 << 20
            || USED
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                    (n + add <= 512 << 20).then_some(n + add)
                })
                .is_err()
        {
            self.fail();
            return;
        }
        #[cfg(test)]
        if crate::transport::FULL_AFTER
            .try_with(|n| self.budget.0 >= *n as u64)
            .unwrap_or(false)
        {
            self.fail();
            return;
        }
        self.budget.0 += add;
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
        Some(Spool(Mutex::new(f.into_std().await), self.budget))
    }
}
impl Spool {
    pub fn size(&self) -> u64 {
        self.1.0
    }
}
impl crate::transport::Reply {
    pub fn retained(&self) -> u64 {
        self.spool
            .as_ref()
            .map_or(self.preview.len() as u64, Spool::size)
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
            let mut f = file.0.lock().map_err(|_| "Storage unavailable")?;
            let mut out = vec![0; count];
            f.seek(SeekFrom::Start(start))
                .and_then(|_| f.read_exact(&mut out))
                .map_err(|_| "Cannot read response")?;
            Ok(out)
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
