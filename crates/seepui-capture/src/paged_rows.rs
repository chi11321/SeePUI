//! Disk-spilling segmented row storage for unbounded bidirectional scrolling captures.
//!
//! Inspired by `snapit`'s `PagedRows` + `DiskImage` design:
//! - Both downward appends (`append_down`) and upward prepends (`prepend_up`) are `O(new_rows)`
//!   with signed virtual row indices (negative rows above the initial frame, non-negative below).
//! - Hot working RAM is capped at 32 MiB; cold segments automatically spill to temporary raw RGBA
//!   files in `std::env::temp_dir()`, keeping live memory usage flat even on 30,000px Retina scrolls.
//! - A bounded 48 MiB LRU chunk cache accelerates repeated reads for seam placement & preview rendering.
//! - All temporary files are automatically deleted on `Drop`.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use crate::backend::{CaptureError, Result};

const SEGMENT_ROWS: u32 = 512;
const HOT_MEMORY_BYTES: usize = 12 * 1024 * 1024;
const CACHE_BYTES: usize = 18 * 1024 * 1024;
const CACHE_ROWS: u32 = 256;
const MAX_READ_BYTES: usize = 64 * 1024 * 1024;

static NEXT_TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

fn stitch_err(msg: impl Into<String>) -> CaptureError {
    CaptureError::Stitch(msg.into())
}

/// Temporary file-backed raw tightly-packed RGBA segment that deletes itself on `Drop`.
#[derive(Debug, Clone)]
pub(crate) struct TempDiskSegment {
    path: Arc<PathBuf>,
    width: u32,
    height: u32,
}

impl TempDiskSegment {
    pub(crate) fn create(width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(stitch_err("disk segment is empty"));
        }
        let row_bytes = (width as usize)
            .checked_mul(4)
            .ok_or_else(|| stitch_err("disk segment row size overflow"))?;
        let total_bytes = row_bytes
            .checked_mul(height as usize)
            .ok_or_else(|| stitch_err("disk segment byte size overflow"))?;
        let seq = NEXT_TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "seepui-scroll-{}-{nonce}-{seq}.rgba",
            std::process::id()
        ));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| stitch_err(format!("failed to create {}: {e}", path.display())))?;
        let seg = Self {
            path: Arc::new(path),
            width,
            height,
        };
        if let Err(e) = file.set_len(total_bytes as u64) {
            // Close handle before Drop deletes the file (important on Windows).
            drop(file);
            return Err(stitch_err(format!(
                "failed to size {}: {e}",
                seg.path.display()
            )));
        }
        Ok(seg)
    }

    pub(crate) fn height(&self) -> u32 {
        self.height
    }

    pub(crate) fn read_rows_raw(&self, start: u32, rows: u32) -> Result<Vec<u8>> {
        if rows == 0 {
            return Err(stitch_err("disk segment read is empty"));
        }
        if start
            .checked_add(rows)
            .map_or(true, |end| end > self.height)
        {
            return Err(stitch_err("disk segment read out of bounds"));
        }
        let row_bytes = (self.width as usize) * 4;
        let len = row_bytes
            .checked_mul(rows as usize)
            .ok_or_else(|| stitch_err("disk segment read size overflow"))?;
        if len > MAX_READ_BYTES {
            return Err(stitch_err(format!(
                "disk segment read ({len} bytes) exceeds {} MiB limit",
                MAX_READ_BYTES / (1024 * 1024)
            )));
        }
        let mut bytes = vec![0u8; len];
        let mut file = File::open(self.path.as_path())
            .map_err(|e| stitch_err(format!("failed to open {}: {e}", self.path.display())))?;
        file.seek(SeekFrom::Start(start as u64 * row_bytes as u64))
            .map_err(|e| stitch_err(format!("failed to seek disk segment: {e}")))?;
        file.read_exact(&mut bytes)
            .map_err(|e| stitch_err(format!("failed to read disk segment: {e}")))?;
        Ok(bytes)
    }

    pub(crate) fn write_raw_rows_at(&self, start: u32, rows: u32, raw: &[u8]) -> Result<()> {
        if rows == 0 {
            return Err(stitch_err("disk segment write is empty"));
        }
        if start
            .checked_add(rows)
            .map_or(true, |end| end > self.height)
        {
            return Err(stitch_err("disk segment write out of bounds"));
        }
        let expected_len = (self.width as usize)
            .checked_mul(4)
            .and_then(|rb| rb.checked_mul(rows as usize))
            .ok_or_else(|| stitch_err("disk segment write size overflow"))?;
        if raw.len() != expected_len {
            return Err(stitch_err("disk segment write byte length mismatch"));
        }
        let mut file = OpenOptions::new()
            .write(true)
            .open(self.path.as_path())
            .map_err(|e| stitch_err(format!("failed to open {}: {e}", self.path.display())))?;
        file.seek(SeekFrom::Start(start as u64 * (self.width as u64) * 4))
            .map_err(|e| stitch_err(format!("failed to seek disk segment: {e}")))?;
        file.write_all(raw)
            .map_err(|e| stitch_err(format!("failed to write disk segment: {e}")))?;
        Ok(())
    }
}

impl Drop for TempDiskSegment {
    fn drop(&mut self) {
        if Arc::strong_count(&self.path) != 1 {
            return;
        }
        let _ = std::fs::remove_file(self.path.as_path());
    }
}

/// Removes stale `seepui-scroll-*.rgba` temp files older than 24 hours left behind by hard crashes.
pub fn cleanup_stale_scroll_temp_files() {
    cleanup_stale_in(&std::env::temp_dir(), Duration::from_secs(24 * 60 * 60));
}

fn cleanup_stale_in(dir: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_ours = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("seepui-scroll-") && (n.ends_with(".rgba") || n.ends_with(".bin")));
        if !is_ours || !entry.file_type().is_ok_and(|k| k.is_file()) {
            continue;
        }
        let expired = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > max_age);
        if expired {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[derive(Debug, Clone)]
enum SegmentData {
    Memory(Vec<u8>),
    Disk(TempDiskSegment),
}

#[derive(Debug, Clone)]
struct Segment {
    id: u64,
    start: i64,
    rows: u32,
    data: SegmentData,
}

#[derive(Debug, Clone)]
struct CachedRows {
    segment: u64,
    start: u32,
    rows: u32,
    bytes: Arc<Vec<u8>>,
}

/// Virtual-coordinate row store that spills cold segments to temporary disk files once hot RAM
/// exceeds 32 MiB, enabling long bidirectional scrolls with bounded memory.
#[derive(Debug, Clone)]
pub(crate) struct PagedRows {
    width: u32,
    segments: Vec<Segment>,
    top: i64,
    rows: u32,
    memory_bytes: usize,
    hot_memory_bytes: usize,
    cache: VecDeque<CachedRows>,
    cache_bytes: usize,
    next_id: u64,
}

impl PagedRows {
    pub(crate) fn new(width: u32) -> Self {
        Self::with_hot_memory_bytes(width, HOT_MEMORY_BYTES)
    }

    pub(crate) fn with_hot_memory_bytes(width: u32, hot_memory_bytes: usize) -> Self {
        Self {
            width,
            segments: Vec::new(),
            top: 0,
            rows: 0,
            memory_bytes: 0,
            hot_memory_bytes,
            cache: VecDeque::new(),
            cache_bytes: 0,
            next_id: 1,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn len(&self) -> u32 {
        self.rows
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows == 0
    }

    pub(crate) fn clear_cache(&mut self) {
        self.cache.clear();
        self.cache.shrink_to_fit();
        self.cache_bytes = 0;
    }

    pub(crate) fn clear_and_shrink(&mut self) {
        self.width = 0;
        self.segments = Vec::new();
        self.top = 0;
        self.rows = 0;
        self.memory_bytes = 0;
        self.cache = VecDeque::new();
        self.cache_bytes = 0;
    }

    #[cfg(test)]
    pub(crate) fn read_row(&mut self, y: i32) -> Result<Vec<u8>> {
        let offset = i64::from(y) - self.top;
        if offset < 0 || offset >= i64::from(self.rows) {
            return Err(stitch_err(format!("paged row {y} is outside the canvas")));
        }
        let mut output = vec![0u8; self.width as usize * 4];
        self.copy_to(y, 1, &mut output)?;
        Ok(output)
    }

    pub(crate) fn read_rows_raw(&mut self, start: i32, rows: u32) -> Result<Vec<u8>> {
        if rows == 0 {
            return Err(stitch_err("paged row read is empty"));
        }
        let bytes = (self.width as usize)
            .checked_mul(4)
            .and_then(|stride| stride.checked_mul(rows as usize))
            .ok_or_else(|| stitch_err("paged row read is too large"))?;
        if bytes > MAX_READ_BYTES {
            return Err(stitch_err("paged row read exceeds 64 MiB"));
        }
        let mut output = vec![0u8; bytes];
        self.copy_to(start, rows, &mut output)?;
        Ok(output)
    }

    #[cfg(test)]
    pub(crate) fn write_row(&mut self, y: i32, pixels: &[u8]) -> Result<()> {
        self.write_rows(y, 1, pixels)
    }

    pub(crate) fn write_rows(&mut self, start: i32, rows: u32, pixels: &[u8]) -> Result<()> {
        let stride = self.width as usize * 4;
        if rows == 0 || stride == 0 {
            return Err(stitch_err("paged row write is empty"));
        }
        let expected = stride
            .checked_mul(rows as usize)
            .ok_or_else(|| stitch_err("paged row write is too large"))?;
        if pixels.len() != expected {
            return Err(stitch_err("paged row write size mismatch"));
        }
        let end = i64::from(start)
            .checked_add(i64::from(rows))
            .ok_or_else(|| stitch_err("paged row write range overflows"))?;
        if i64::from(start) < self.top || end > self.top + i64::from(self.rows) {
            return Err(stitch_err("paged row write is outside the canvas"));
        }
        let mut index = self.segment_index(start)?;
        let mut done = 0u32;
        while done < rows {
            let (id, segment_start, segment_rows) = {
                let segment = &self.segments[index];
                (segment.id, segment.start, segment.rows)
            };
            let local = (i64::from(start) + i64::from(done) - segment_start) as u32;
            let take = (rows - done).min(segment_rows - local);
            let offset = done as usize * stride;
            let chunk = &pixels[offset..offset + take as usize * stride];
            let disk = match &mut self.segments[index].data {
                SegmentData::Memory(buf) => {
                    let dst_start = local as usize * stride;
                    buf[dst_start..dst_start + chunk.len()].copy_from_slice(chunk);
                    None
                }
                SegmentData::Disk(seg) => Some(seg.clone()),
            };
            if let Some(seg) = disk {
                seg.write_raw_rows_at(local, take, chunk)?;
                self.invalidate_range(id, local, take);
            }
            done += take;
            if local + take == segment_rows {
                index += 1;
            }
        }
        Ok(())
    }

    pub(crate) fn append_down(&mut self, start: i32, pixels: &[u8]) -> Result<()> {
        self.append(start, false, pixels)
    }

    pub(crate) fn prepend_up(&mut self, end: i32, pixels: &[u8]) -> Result<()> {
        self.append(end, true, pixels)
    }

    fn append(&mut self, boundary: i32, prepend: bool, pixels: &[u8]) -> Result<()> {
        let stride = self.width as usize * 4;
        if stride == 0 || pixels.is_empty() || pixels.len() % stride != 0 {
            return Err(stitch_err("invalid paged row batch"));
        }
        let count = (pixels.len() / stride) as u32;
        let expected_top = if prepend {
            i64::from(boundary) - i64::from(count)
        } else {
            i64::from(boundary)
        };
        if !self.is_empty() {
            if prepend {
                if i64::from(boundary) != self.top {
                    return Err(stitch_err(format!(
                        "paged prepend is not adjacent: boundary={boundary}, top={}, rows={}",
                        self.top, self.rows
                    )));
                }
            } else if i64::from(boundary) != self.top + i64::from(self.rows) {
                return Err(stitch_err(format!(
                    "paged append is not adjacent: boundary={boundary}, top={}, rows={}",
                    self.top, self.rows
                )));
            }
        }

        let segment_rows = (8 * 1024 * 1024 / stride).clamp(1, SEGMENT_ROWS as usize) as u32;
        if prepend {
            let mut made = Vec::new();
            for (chunk, bytes) in pixels.chunks(stride * segment_rows as usize).enumerate() {
                let rows = (bytes.len() / stride) as u32;
                let local_start = chunk as u32 * segment_rows;
                let start = expected_top + i64::from(local_start);
                made.push(Segment {
                    id: self.next_id,
                    start,
                    rows,
                    data: SegmentData::Memory(bytes.to_vec()),
                });
                self.next_id += 1;
                self.memory_bytes += bytes.len();
            }
            self.top = expected_top;
            self.rows += count;
            made.append(&mut self.segments);
            self.segments = made;
        } else {
            if self.is_empty() {
                self.top = expected_top;
            }
            let mut remaining = pixels;
            if let Some(last) = self.segments.last_mut() {
                if let SegmentData::Memory(buf) = &mut last.data {
                    if last.rows < segment_rows {
                        let room_rows = (segment_rows - last.rows) as usize;
                        let take_rows = room_rows.min(remaining.len() / stride);
                        if take_rows > 0 {
                            let take_bytes = take_rows * stride;
                            buf.extend_from_slice(&remaining[..take_bytes]);
                            last.rows += take_rows as u32;
                            self.memory_bytes += take_bytes;
                            self.rows += take_rows as u32;
                            remaining = &remaining[take_bytes..];
                        }
                    }
                }
            }
            for bytes in remaining.chunks(stride * segment_rows as usize) {
                let rows = (bytes.len() / stride) as u32;
                let start = self.top + i64::from(self.rows);
                self.segments.push(Segment {
                    id: self.next_id,
                    start,
                    rows,
                    data: SegmentData::Memory(bytes.to_vec()),
                });
                self.next_id += 1;
                self.memory_bytes += bytes.len();
                self.rows += rows;
            }
        }
        self.spill_cold_segments(prepend)
    }

    fn spill_cold_segments(&mut self, prefer_keep_front: bool) -> Result<()> {
        while self.memory_bytes > self.hot_memory_bytes {
            let len = self.segments.len();
            let idx = if prefer_keep_front {
                (1..len)
                    .rev()
                    .find(|&i| matches!(self.segments[i].data, SegmentData::Memory(_)))
                    .or_else(|| {
                        self.segments
                            .iter()
                            .rposition(|s| matches!(s.data, SegmentData::Memory(_)))
                    })
            } else {
                (0..len.saturating_sub(1))
                    .find(|&i| matches!(self.segments[i].data, SegmentData::Memory(_)))
                    .or_else(|| {
                        self.segments
                            .iter()
                            .position(|s| matches!(s.data, SegmentData::Memory(_)))
                    })
            };
            let Some(idx) = idx else {
                break;
            };
            let rows = self.segments[idx].rows;
            let disk = TempDiskSegment::create(self.width, rows)?;
            let SegmentData::Memory(buf) = &mut self.segments[idx].data else {
                unreachable!();
            };
            let taken = std::mem::take(buf);
            let taken_len = taken.len();
            if let Err(err) = disk.write_raw_rows_at(0, rows, &taken) {
                *buf = taken;
                return Err(err);
            }
            self.memory_bytes -= taken_len;
            self.segments[idx].data = SegmentData::Disk(disk);
        }
        while self.cache_bytes + self.memory_bytes > CACHE_BYTES {
            let Some(old) = self.cache.pop_front() else {
                break;
            };
            self.cache_bytes -= old.bytes.len();
        }
        Ok(())
    }

    pub(crate) fn trim_top(&mut self, count: u32) -> Result<()> {
        let count = count.min(self.rows);
        let stride = self.width as usize * 4;
        let mut left = count;
        let mut replacements = Vec::with_capacity(self.segments.len());
        let mut invalidated = Vec::new();
        for segment in std::mem::take(&mut self.segments) {
            if left == 0 {
                replacements.push(segment);
                continue;
            }
            let take = left.min(segment.rows);
            if take == segment.rows {
                match segment.data {
                    SegmentData::Memory(buf) => self.memory_bytes -= buf.len(),
                    SegmentData::Disk(_) => invalidated.push(segment.id),
                }
            } else {
                match segment.data {
                    SegmentData::Memory(mut buf) => {
                        let drop_bytes = take as usize * stride;
                        buf.drain(..drop_bytes);
                        self.memory_bytes -= drop_bytes;
                        replacements.push(Segment {
                            id: segment.id,
                            start: segment.start + i64::from(take),
                            rows: segment.rows - take,
                            data: SegmentData::Memory(buf),
                        });
                    }
                    SegmentData::Disk(disk) => {
                        let keep_rows = segment.rows - take;
                        let replacement = TempDiskSegment::create(self.width, keep_rows)?;
                        let rows = disk.read_rows_raw(take, keep_rows)?;
                        replacement.write_raw_rows_at(0, keep_rows, &rows)?;
                        invalidated.push(segment.id);
                        replacements.push(Segment {
                            id: segment.id,
                            start: segment.start + i64::from(take),
                            rows: keep_rows,
                            data: SegmentData::Disk(replacement),
                        });
                    }
                }
            }
            left -= take;
        }
        if left != 0 {
            return Err(stitch_err("paged trim exceeds the canvas"));
        }
        for id in invalidated {
            self.invalidate_segment(id);
        }
        self.segments = replacements;
        self.top += i64::from(count);
        self.rows -= count;
        Ok(())
    }

    pub(crate) fn trim_top_with_origin_shift(&mut self, count: u32, shift: u32) -> Result<()> {
        let count = count.min(self.rows);
        let shift = shift.min(count);
        let origin = self.top;
        self.trim_top(count)?;
        let adjustment = i64::from(shift) - i64::from(count);
        for segment in &mut self.segments {
            segment.start += adjustment;
        }
        self.top = origin + i64::from(shift);
        Ok(())
    }

    pub(crate) fn trim_bottom(&mut self, count: u32) -> Result<()> {
        let count = count.min(self.rows);
        let stride = self.width as usize * 4;
        let mut left = count;
        let mut replacements = Vec::with_capacity(self.segments.len());
        let mut invalidated = Vec::new();
        for segment in std::mem::take(&mut self.segments).into_iter().rev() {
            if left == 0 {
                replacements.push(segment);
                continue;
            }
            let take = left.min(segment.rows);
            if take == segment.rows {
                match segment.data {
                    SegmentData::Memory(buf) => self.memory_bytes -= buf.len(),
                    SegmentData::Disk(_) => invalidated.push(segment.id),
                }
            } else {
                match segment.data {
                    SegmentData::Memory(mut buf) => {
                        let keep_rows = segment.rows - take;
                        let keep_bytes = keep_rows as usize * stride;
                        let drop_bytes = buf.len() - keep_bytes;
                        buf.truncate(keep_bytes);
                        self.memory_bytes -= drop_bytes;
                        replacements.push(Segment {
                            id: segment.id,
                            start: segment.start,
                            rows: keep_rows,
                            data: SegmentData::Memory(buf),
                        });
                    }
                    SegmentData::Disk(disk) => {
                        let keep_rows = segment.rows - take;
                        let replacement = TempDiskSegment::create(self.width, keep_rows)?;
                        let rows = disk.read_rows_raw(0, keep_rows)?;
                        replacement.write_raw_rows_at(0, keep_rows, &rows)?;
                        invalidated.push(segment.id);
                        replacements.push(Segment {
                            id: segment.id,
                            start: segment.start,
                            rows: keep_rows,
                            data: SegmentData::Disk(replacement),
                        });
                    }
                }
            }
            left -= take;
        }
        if left != 0 {
            return Err(stitch_err("paged trim exceeds the canvas"));
        }
        replacements.reverse();
        for id in invalidated {
            self.invalidate_segment(id);
        }
        self.segments = replacements;
        self.rows -= count;
        Ok(())
    }

    pub(crate) fn copy_to(&mut self, start: i32, rows: u32, output: &mut [u8]) -> Result<()> {
        let stride = self.width as usize * 4;
        if output.len() != rows as usize * stride {
            return Err(stitch_err("paged output size mismatch"));
        }
        let offset = i64::from(start) - self.top;
        if offset < 0 || offset + i64::from(rows) > i64::from(self.rows) {
            return Err(stitch_err("paged range is outside the canvas"));
        }
        if rows == 0 {
            return Ok(());
        }
        let mut segment_index = self.segment_index(start)?;
        let mut done = 0u32;
        while done < rows {
            let (id, segment_start, segment_rows) = {
                let segment = &self.segments[segment_index];
                (segment.id, segment.start, segment.rows)
            };
            let local = (i64::from(start) + i64::from(done) - segment_start).max(0) as u32;
            let take = match &self.segments[segment_index].data {
                SegmentData::Memory(buf) => {
                    let take = (rows - done).min(segment_rows - local);
                    let src_start = local as usize * stride;
                    let src = &buf[src_start..src_start + take as usize * stride];
                    let dst = done as usize * stride..(done + take) as usize * stride;
                    output[dst].copy_from_slice(src);
                    take
                }
                SegmentData::Disk(seg) => {
                    let seg = seg.clone();
                    let cache_left = CACHE_ROWS - local % CACHE_ROWS;
                    let take = (rows - done).min(segment_rows - local).min(cache_left);
                    let cached = self.cached(id, &seg, local)?;
                    let src = &cached.bytes[(local - cached.start) as usize * stride..]
                        [..take as usize * stride];
                    let dst = done as usize * stride..(done + take) as usize * stride;
                    output[dst].copy_from_slice(src);
                    take
                }
            };
            done += take;
            if local + take == segment_rows {
                segment_index += 1;
            }
        }
        Ok(())
    }

    /// Copies `rows` starting at `start` without inserting disk chunks into the LRU read cache.
    /// Ideal for single-pass sequential streaming (e.g. PNG encoding) so cache RAM stays flat.
    pub(crate) fn copy_to_uncached(&self, start: i32, rows: u32, output: &mut [u8]) -> Result<()> {
        let stride = self.width as usize * 4;
        if output.len() != rows as usize * stride {
            return Err(stitch_err("paged output size mismatch"));
        }
        let offset = i64::from(start) - self.top;
        if offset < 0 || offset + i64::from(rows) > i64::from(self.rows) {
            return Err(stitch_err("paged range is outside the canvas"));
        }
        if rows == 0 {
            return Ok(());
        }
        let mut segment_index = self.segment_index(start)?;
        let mut done = 0u32;
        while done < rows {
            let segment = &self.segments[segment_index];
            let local = (i64::from(start) + i64::from(done) - segment.start).max(0) as u32;
            let take = (rows - done).min(segment.rows - local);
            let dst = done as usize * stride..(done + take) as usize * stride;
            match &segment.data {
                SegmentData::Memory(buf) => {
                    let src_start = local as usize * stride;
                    output[dst].copy_from_slice(&buf[src_start..src_start + take as usize * stride]);
                }
                SegmentData::Disk(seg) => {
                    let raw = seg.read_rows_raw(local, take)?;
                    output[dst].copy_from_slice(&raw);
                }
            }
            done += take;
            if local + take == segment.rows {
                segment_index += 1;
            }
        }
        Ok(())
    }

    /// Copies all stored rows into `output` while dropping each segment's RAM buffer immediately
    /// after copying it out, reducing simultaneous peak memory during terminal assembly.
    pub(crate) fn drain_into(&mut self, output: &mut [u8]) -> Result<()> {
        self.clear_cache();
        let stride = self.width as usize * 4;
        if output.len() != self.rows as usize * stride {
            return Err(stitch_err("paged drain output size mismatch"));
        }
        let mut offset = 0usize;
        for segment in std::mem::take(&mut self.segments) {
            let bytes = segment.rows as usize * stride;
            match segment.data {
                SegmentData::Memory(buf) => {
                    self.memory_bytes = self.memory_bytes.saturating_sub(buf.len());
                    output[offset..offset + bytes].copy_from_slice(&buf[..bytes]);
                    drop(buf);
                }
                SegmentData::Disk(seg) => {
                    let mut done = 0u32;
                    while done < segment.rows {
                        let take = (segment.rows - done).min(256);
                        let raw = seg.read_rows_raw(done, take)?;
                        let dst_start = offset + done as usize * stride;
                        output[dst_start..dst_start + raw.len()].copy_from_slice(&raw);
                        done += take;
                    }
                    drop(seg);
                }
            }
            offset += bytes;
        }
        self.top = 0;
        self.rows = 0;
        self.memory_bytes = 0;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn cached_bytes(&self) -> usize {
        self.cache_bytes + self.memory_bytes
    }

    fn segment_index(&self, y: i32) -> Result<usize> {
        let y = i64::from(y);
        let index = self
            .segments
            .partition_point(|segment| segment.start <= y)
            .checked_sub(1)
            .ok_or_else(|| stitch_err("missing canvas segment"))?;
        let segment = self
            .segments
            .get(index)
            .ok_or_else(|| stitch_err("missing canvas segment"))?;
        if y < segment.start || y >= segment.start + i64::from(segment.rows) {
            return Err(stitch_err(format!("row {y} missing from segment {index}")));
        }
        Ok(index)
    }

    fn cached(&mut self, segment_id: u64, seg: &TempDiskSegment, start: u32) -> Result<CachedRows> {
        let chunk = start / CACHE_ROWS;
        let chunk_start = chunk * CACHE_ROWS;
        let chunk_rows = CACHE_ROWS.min(seg.height() - chunk_start);
        if let Some(index) = self
            .cache
            .iter()
            .position(|entry| entry.segment == segment_id && entry.start == chunk_start)
        {
            let entry = self.cache.remove(index).unwrap();
            self.cache.push_back(entry.clone());
            return Ok(entry);
        }
        let bytes = seg.read_rows_raw(chunk_start, chunk_rows)?;
        self.cache_bytes += bytes.len();
        let entry = CachedRows {
            segment: segment_id,
            start: chunk_start,
            rows: chunk_rows,
            bytes: Arc::new(bytes),
        };
        self.cache.push_back(entry.clone());
        while self.cache_bytes + self.memory_bytes > CACHE_BYTES && self.cache.len() > 1 {
            let old = self.cache.pop_front().unwrap();
            self.cache_bytes -= old.bytes.len();
        }
        Ok(entry)
    }

    fn invalidate_range(&mut self, segment: u64, start: u32, rows: u32) {
        let end = start.saturating_add(rows);
        self.cache.retain(|entry| {
            let keep =
                entry.segment != segment || end <= entry.start || start >= entry.start + entry.rows;
            if !keep {
                self.cache_bytes -= entry.bytes.len();
            }
            keep
        });
    }

    fn invalidate_segment(&mut self, segment: u64) {
        self.cache.retain(|entry| {
            let keep = entry.segment != segment;
            if !keep {
                self.cache_bytes -= entry.bytes.len();
            }
            keep
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(width: u32, value: u8) -> Vec<u8> {
        vec![value; width as usize * 4]
    }

    #[test]
    fn appends_prepends_overwrites_and_trims_across_segments() {
        let mut rows = PagedRows::new(3);
        let mut down = Vec::new();
        for value in 0u16..600 {
            down.extend(row(3, value as u8));
        }
        rows.append_down(0, &down).unwrap();
        let mut up = Vec::new();
        for value in (0u16..600).rev() {
            up.extend(row(3, value as u8));
        }
        rows.prepend_up(0, &up).unwrap();
        assert_eq!(rows.len(), 1200);
        for y in -600..600 {
            let expected = if y < 0 { (-y - 1) as u8 } else { y as u8 };
            assert_eq!(rows.read_row(y).unwrap(), row(3, expected), "row {y}");
        }
        rows.write_row(-343, &row(3, 201)).unwrap();
        rows.write_row(341, &row(3, 202)).unwrap();
        rows.trim_top(257).unwrap();
        rows.trim_bottom(258).unwrap();
        assert_eq!(rows.len(), 685);
        assert_eq!(rows.read_row(-343).unwrap(), row(3, 201));
        assert_eq!(rows.read_row(341).unwrap(), row(3, 202));
    }

    #[test]
    fn spills_cold_segments_to_disk_and_keeps_ram_bounded() {
        let width = 1024u32;
        let stride = width as usize * 4;
        let mut rows = PagedRows::with_hot_memory_bytes(width, 16 * 1024 * 1024);
        // 160 * 30 = 4800 rows * 4096 bytes ~= 19.6 MiB > hot_memory_bytes (16 MiB).
        for step in 0..30u32 {
            let mut batch = Vec::with_capacity(160 * stride);
            for local_y in 0..160u32 {
                let y = step * 160 + local_y;
                for _ in 0..width {
                    batch.extend_from_slice(&[(y & 0xff) as u8, ((y >> 8) & 0xff) as u8, 77, 255]);
                }
            }
            rows.append_down((step * 160) as i32, &batch).unwrap();
            assert!(rows.cached_bytes() <= CACHE_BYTES);
        }
        assert!(rows.memory_bytes <= rows.hot_memory_bytes);
        assert!(
            rows.segments
                .iter()
                .any(|seg| matches!(seg.data, SegmentData::Disk(_)))
        );
        for y in [0i32, 511, 512, 2400, 4799] {
            let got = rows.read_row(y).unwrap();
            assert_eq!(got[0], (y as u32 & 0xff) as u8);
            assert_eq!(got[1], ((y as u32 >> 8) & 0xff) as u8);
        }
    }

    #[test]
    fn overwrite_and_read_across_disk_and_memory_boundary() {
        let width = 1024u32;
        let stride = width as usize * 4;
        let mut rows = PagedRows::with_hot_memory_bytes(width, 16 * 1024 * 1024);
        for step in 0..25u32 {
            let batch = vec![(step % 200) as u8; 200 * stride];
            rows.append_down((step * 200) as i32, &batch).unwrap();
        }
        assert!(matches!(rows.segments[0].data, SegmentData::Disk(_)));
        let _ = rows.read_row(500).unwrap();
        let disk_end = rows
            .segments
            .iter()
            .take_while(|seg| matches!(seg.data, SegmentData::Disk(_)))
            .map(|seg| seg.rows)
            .sum::<u32>() as i32;
        let replacement = vec![222u8; 40 * stride];
        rows.write_rows(disk_end - 20, 40, &replacement).unwrap();
        assert_eq!(rows.read_row(disk_end - 20).unwrap()[0], 222);
        assert_eq!(rows.read_row(disk_end + 19).unwrap()[0], 222);
        assert!(rows.cached_bytes() <= CACHE_BYTES);
    }

    #[test]
    fn temp_disk_segment_deletes_file_on_drop() {
        let seg = TempDiskSegment::create(4, 4).unwrap();
        let path = PathBuf::from(seg.path.as_path());
        assert!(path.exists());
        drop(seg);
        assert!(!path.exists());
    }
}
