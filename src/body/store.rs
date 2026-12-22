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
            self.stopped = true;
            return;
        }
        self.budget.0 += add;
        if first {
            let Ok(Ok(file)) = tokio::task::spawn_blocking(tempfile::tempfile).await else {
                self.stopped = true;
                return;
            };
            self.file = Some(tokio::fs::File::from_std(file));
        }
        if let Some(f) = &mut self.file
            && ((first && f.write_all(preview).await.is_err()) || f.write_all(bytes).await.is_err())
        {
            self.stopped = true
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
        if key.is_empty() || key.len() > 8192 {
            return Err("Enter 1 to 8192 search bytes".into());
        }
        let mut needle = key.to_vec();
        if !case {
            needle.make_ascii_lowercase()
        }
        let finder = memchr::memmem::Finder::new(&needle);
        let (mut pos, mut count, mut resume) = (0, 0, 0);
        let (mut first, mut last, mut chosen) = (None, None, None);
        let is_word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 128;
        while pos < self.retained() {
            super::data::check(stop)?;
            let base = pos.saturating_sub(1);
            let mut buf = self.window(base, 65537 + key.len())?;
            if !case {
                buf.make_ascii_lowercase()
            }
            let mut at = (resume.max(pos) - base) as usize;
            while let Some(i) = finder.find(&buf[at..]) {
                let i = i + at;
                let absolute = base + i as u64;
                if absolute >= pos + 65536 {
                    break;
                }
                if word
                    && (i > 0 && is_word(&buf[i - 1])
                        || buf.get(i + key.len()).is_some_and(is_word))
                {
                    at = i + 1;
                    continue;
                }
                at = i + key.len();
                resume = base + at as u64;
                count += 1;
                let hit = (absolute, count);
                first.get_or_insert(hit);
                last = Some(hit);
                if (back && absolute < start) || (!back && absolute >= start && chosen.is_none()) {
                    chosen = Some(hit)
                }
            }
            pos += 65536;
        }
        let (p, n) = chosen
            .or(if back { last } else { first })
            .ok_or("No matches in retained bytes")?;
        Ok((p, n, count))
    }
}
