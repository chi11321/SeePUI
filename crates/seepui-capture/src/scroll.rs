//! Real-time bidirectional vertical screenshot stitcher.
//!
//! Architecture inspired by `snapit`:
//! - **Disk-backed [`PagedRows`]**: keeps hot RAM bounded at 32 MiB by spilling cold segments to
//!   temporary files in `std::env::temp_dir()`; both downward appends and upward prepends are
//!   `O(new_rows)` with zero full-canvas copies.
//! - **Bidirectional coarse-to-fine matching (`[-max_shift..=+max_shift]`)**: gradient-weighted
//!   4x coarse search + 8-band fine MAD verification with static-column trimming, inlier ratios,
//!   and scroll-momentum disambiguation so BOTH upward and downward scrolling work symmetrically.
//! - **Dual-anchor commit model (`committed` + `prev`)**: prevents micro-scroll drift while
//!   handling fast jumps and direction reversals cleanly.
//! - **Consensus sticky header/footer detection**: ignores uniform whitespace and pure vertical
//!   rails; re-slices already-captured rows cleanly when sticky bars lock in.
//! - **Optimal seam placement**: splices at the minimum-difference row in the middle 30%..70%
//!   of the overlap band.
//! - **Rubber-band & revisit absorption**: scrolling back over already-captured content updates
//!   virtual `viewport_y` without duplicating rows, and seamlessly prepends or appends as soon as
//!   the viewport moves past the top or bottom extent.

use std::ops::Range;
use std::sync::Arc;

use seepui_core::RgbaImage;

use crate::backend::{CaptureError, Result};
use crate::paged_rows::PagedRows;

const FINE_MAX_WIDTH: usize = 384;
const COARSE_STRIDE: usize = 4;
const MAX_FINE_ROWS: usize = 64;
const MAX_COARSE_CANDIDATES: usize = 10;
const MAX_MATCH_MAD: f32 = 7.5;
const MIN_INLIER_RATIO: f32 = 0.88;
const INLIER_THRESHOLD: u8 = 12;
const INITIAL_MARGIN_VOTES: u32 = 3;
const MARGIN_CHANGE_VOTES: u32 = 8;

/// Direction of scrolling screenshot stitching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollDirection {
    Down,
    Up,
    Right,
}

impl ScrollDirection {
    pub fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::Right => Self::Right,
        }
    }
}

/// Result of feeding a live captured frame into [`ScrollStitcher`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollStitchOutcome {
    /// First frame initialized the stitched canvas.
    Initialized(u32),
    /// Frame was visually identical to the previous frame; skipped.
    Unchanged,
    /// Viewport moved by `dy` pixels (`dy > 0` down, `dy < 0` up) either within already-stitched
    /// bounds (rubber-band / revisit) or below the commit hysteresis threshold.
    Moved(i32),
    /// Appended `rows` new pixels to the bottom (downward scroll).
    AppendedDown(u32),
    /// Prepended `rows` new pixels to the top (upward scroll).
    PrependedUp(u32),
    /// Frame changed too rapidly or had insufficient texture to align reliably.
    LowMatch,
}

/// Tuning parameters for overlap-based bidirectional scrolling screenshot stitching.
#[derive(Debug, Clone, Copy)]
pub struct ScrollStitchConfig {
    /// Minimum overlapping pixel strip required to accept a stitch match.
    pub min_overlap_px: u32,
    /// Height (in px) of the comparison template band (kept for API compatibility).
    pub band_height_px: u32,
    /// Maximum average per-channel absolute difference `[0.0, 255.0]` considered a valid match.
    pub max_mean_diff: f32,
    /// Horizontal margin on the right edge ignored to avoid scrollbar thumb mismatch.
    pub ignore_right_margin_px: u32,
    /// Physical pixels per logical point (e.g. `2.0` on Retina displays).
    pub scale: f32,
}

impl Default for ScrollStitchConfig {
    fn default() -> Self {
        Self {
            min_overlap_px: 20,
            band_height_px: 36,
            max_mean_diff: 8.5,
            ignore_right_margin_px: 20,
            scale: 1.0,
        }
    }
}

impl ScrollStitchConfig {
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MatchWarning {
    TooFast,
    LowTexture,
}

#[derive(Debug, Clone)]
struct FrameProfile {
    width: u32,
    height: u32,
    grid: [u32; 64],
    fine_w: usize,
    fine_luma: Vec<u8>,
    row_grad: Vec<f32>,
    row_vert_grad: Vec<f32>,
    row_edge_columns: Vec<u32>,
    coarse_w: usize,
    coarse_h: usize,
    coarse_luma: Vec<u8>,
    coarse_vert_grad: Vec<f32>,
}

impl FrameProfile {
    fn from_image(image: &RgbaImage, config: &ScrollStitchConfig) -> Self {
        let width = image.width();
        let height = image.height();
        let w = width as usize;
        let h = height as usize;
        let raw = image.as_bytes();
        let grid = sample_grid(raw, w, h);

        let interior = interior_columns(w, config);
        let interior_w = interior.end - interior.start;

        let fine_step = (interior_w / FINE_MAX_WIDTH).max(1);
        let fine_w = interior_w.div_ceil(fine_step).max(1);
        let mut fine_luma = vec![0u8; fine_w * h];
        let mut row_grad = vec![0.0_f32; h];
        let mut row_vert_grad = vec![0.0_f32; h];
        let mut row_edge_columns = vec![0u32; h];

        for y in 0..h {
            let row_off = y * w * 4;
            let dst_start = y * fine_w;
            let mut prev_l = 0i32;
            let mut grad_sum = 0u32;
            let mut vert_sum = 0u32;
            let mut edge_columns = 0u32;
            for (ix, x) in interior.clone().step_by(fine_step).enumerate() {
                let p = row_off + x * 4;
                let l = luma(raw[p], raw[p + 1], raw[p + 2]);
                fine_luma[dst_start + ix] = l;
                if y > 0 {
                    vert_sum += u32::from(l.abs_diff(fine_luma[dst_start - fine_w + ix]));
                }
                if ix > 0 {
                    let delta = (i32::from(l) - prev_l).unsigned_abs();
                    grad_sum += delta;
                    if delta >= 12 {
                        edge_columns += 1;
                    }
                }
                prev_l = i32::from(l);
            }
            row_edge_columns[y] = edge_columns;
            if y > 0 {
                row_vert_grad[y] = vert_sum as f32 / fine_w as f32;
            }
            if fine_w > 1 {
                row_grad[y] = grad_sum as f32 / (fine_w - 1) as f32;
            }
        }

        let coarse_w = fine_w.div_ceil(COARSE_STRIDE).max(1);
        let coarse_h = h.div_ceil(COARSE_STRIDE).max(1);
        let mut coarse_luma = vec![0u8; coarse_w * coarse_h];
        let mut coarse_vert_grad = vec![0.0_f32; coarse_h];
        for cy in 0..coarse_h {
            let y0 = cy * COARSE_STRIDE;
            let y1 = (y0 + COARSE_STRIDE).min(h);
            let mut vert_max = 0.0_f32;
            for y in y0..y1 {
                let vg = row_vert_grad[y].max(if y + 1 < h {
                    row_vert_grad[y + 1]
                } else {
                    0.0
                });
                vert_max = vert_max.max(row_grad[y].min(vg));
            }
            coarse_vert_grad[cy] = vert_max;
            let full_y = y1 - y0 == COARSE_STRIDE;
            for cx in 0..coarse_w {
                let x0 = cx * COARSE_STRIDE;
                let x1 = (x0 + COARSE_STRIDE).min(fine_w);
                if full_y && x1 - x0 == 4 {
                    let mut sum = 0u32;
                    for y in y0..y1 {
                        let r = y * fine_w + x0;
                        sum += u32::from(fine_luma[r])
                            + u32::from(fine_luma[r + 1])
                            + u32::from(fine_luma[r + 2])
                            + u32::from(fine_luma[r + 3]);
                    }
                    coarse_luma[cy * coarse_w + cx] = (sum >> 4) as u8;
                } else {
                    let mut sum = 0u32;
                    let mut count = 0u32;
                    for y in y0..y1 {
                        let row = &fine_luma[y * fine_w..];
                        for &v in &row[x0..x1] {
                            sum += u32::from(v);
                            count += 1;
                        }
                    }
                    coarse_luma[cy * coarse_w + cx] = (sum / count.max(1)) as u8;
                }
            }
        }

        Self {
            width,
            height,
            grid,
            fine_w,
            fine_luma,
            row_grad,
            row_vert_grad,
            row_edge_columns,
            coarse_w,
            coarse_h,
            coarse_luma,
            coarse_vert_grad,
        }
    }

    fn has_broad_texture(&self, y: usize) -> bool {
        self.row_grad[y] >= 1.0 && self.row_edge_columns[y] * 12 >= self.fine_w as u32
    }

    fn has_sticky_row_texture(&self, y: usize) -> bool {
        if !self.has_broad_texture(y) {
            return false;
        }
        self.row_vert_grad[y] >= 1.0
            || (y + 1 < self.height as usize && self.row_vert_grad[y + 1] >= 1.0)
    }

    fn band_has_vertical_texture(&self, y0: usize, y1: usize) -> bool {
        let start = y0.max(1);
        let end = y1.min(self.height as usize);
        if end <= start {
            return false;
        }
        let span = end - start;
        let textured = (start..end)
            .filter(|&y| self.row_vert_grad[y] >= 1.5)
            .count();
        if span < 12 {
            textured >= 2
        } else {
            textured >= 3 && textured * 6 >= span
        }
    }

    fn row_bytes(&self) -> usize {
        self.width as usize * 4
    }
}

#[derive(Debug, Clone)]
struct BandWeights {
    fine_x: Range<usize>,
    row_grad: Vec<f32>,
    row_match_weight: Vec<f32>,
    coarse_weight: Vec<f32>,
}

impl BandWeights {
    fn new(profile: &FrameProfile) -> Self {
        let h = profile.height as usize;
        let row_match_weight: Vec<f32> = (0..h)
            .map(|y| {
                let vg = profile.row_vert_grad[y].max(if y + 1 < h {
                    profile.row_vert_grad[y + 1]
                } else {
                    0.0
                });
                profile.row_grad[y].min(vg)
            })
            .collect();
        Self {
            fine_x: 0..profile.fine_w,
            row_grad: profile.row_grad.clone(),
            row_match_weight,
            coarse_weight: profile.coarse_vert_grad.clone(),
        }
    }
}

#[derive(Debug, Clone)]
struct CommittedAnchor {
    profile: Arc<FrameProfile>,
    /// Virtual y coordinate (in canvas active-band space) where `profile`'s `active_top` lands.
    y: i32,
    weights: Arc<BandWeights>,
}

impl CommittedAnchor {
    fn new(profile: Arc<FrameProfile>, y: i32) -> Self {
        let weights = Arc::new(BandWeights::new(&profile));
        Self {
            profile,
            y,
            weights,
        }
    }
}

#[derive(Debug, Clone)]
struct PendingAnchor {
    profile: Arc<FrameProfile>,
    image: Arc<RgbaImage>,
    /// Virtual y coordinate (in canvas active-band space) where `profile`'s `active_top` lands.
    y: i32,
    weights: Arc<BandWeights>,
}

impl PendingAnchor {
    fn new(profile: Arc<FrameProfile>, image: Arc<RgbaImage>, y: i32) -> Self {
        let weights = Arc::new(BandWeights::new(&profile));
        Self {
            profile,
            image,
            y,
            weights,
        }
    }
}

/// Real-time stateful bidirectional scrolling screenshot stitcher backed by disk-spilling
/// [`PagedRows`].
#[derive(Debug, Clone)]
pub struct ScrollStitcher {
    config: ScrollStitchConfig,
    width: u32,
    frame_height: u32,
    fixed_top: u32,
    fixed_bottom: u32,
    cand_top_votes: Option<(u32, u32)>,
    cand_bottom_votes: Option<(u32, u32)>,
    margin_recheck_skip: u8,
    header_rows: Vec<u8>,
    footer_rows: Vec<u8>,
    rows: PagedRows,
    below_rows: u32,
    above_rows: u32,
    committed: Option<CommittedAnchor>,
    prev: Option<PendingAnchor>,
    viewport_y: i32,
    last_dy: Option<i32>,
    last_direction: Option<ScrollDirection>,
    upward_established: bool,
    frame_count: usize,
    preview_row_scratch: Vec<u8>,
}

impl ScrollStitcher {
    pub fn new(config: ScrollStitchConfig) -> Self {
        Self {
            config,
            width: 0,
            frame_height: 0,
            fixed_top: 0,
            fixed_bottom: 0,
            cand_top_votes: None,
            cand_bottom_votes: None,
            margin_recheck_skip: 0,
            header_rows: Vec::new(),
            footer_rows: Vec::new(),
            rows: PagedRows::new(0),
            below_rows: 0,
            above_rows: 0,
            committed: None,
            prev: None,
            viewport_y: 0,
            last_dy: None,
            last_direction: None,
            upward_established: false,
            frame_count: 0,
            preview_row_scratch: Vec::new(),
        }
    }

    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.total_height())
    }

    pub fn total_height(&self) -> u32 {
        self.fixed_top + self.above_rows + self.below_rows + self.fixed_bottom
    }

    pub fn active_height(&self) -> u32 {
        self.frame_height
            .saturating_sub(self.fixed_top + self.fixed_bottom)
    }

    pub fn fixed_margins(&self) -> (u32, u32) {
        (self.fixed_top, self.fixed_bottom)
    }

    pub fn last_direction(&self) -> Option<ScrollDirection> {
        self.last_direction
    }

    pub fn viewport_origin_y(&self) -> i64 {
        self.above_rows as i64 + self.viewport_y as i64
    }

    /// Commits any un-spliced trailing/leading scroll delta (called after ~120ms idle or
    /// right before assembling the final image).
    pub fn flush_pending(&mut self) -> Result<bool> {
        let Some(prev) = self.prev.as_ref() else {
            return Ok(false);
        };
        let committed_y = self.committed.as_ref().map_or(prev.y, |a| a.y);
        if prev.y == committed_y {
            return Ok(false);
        }
        let before = self.total_height();
        let profile = prev.profile.clone();
        let image = prev.image.clone();
        let y = prev.y;
        self.commit_frame(profile, &image, y)?;
        Ok(self.total_height() != before)
    }

    /// Resets the stitcher with a fresh initial frame and drops all previous segment/temp files.
    pub fn reset_with_frame(&mut self, frame: &RgbaImage) {
        self.reset_with_frame_owned(frame.clone_sdr());
    }

    /// Zero-clone variant of [`Self::reset_with_frame`] taking ownership of an already-captured frame.
    pub fn reset_with_frame_owned(&mut self, mut frame: RgbaImage) {
        frame.set_hdr(None);
        self.clear_and_shrink();
        let _ = self.initialize(Arc::new(frame));
    }

    /// Immediately drops all pixel buffers, disk segments, and scratch caches.
    pub fn clear_and_shrink(&mut self) {
        self.width = 0;
        self.frame_height = 0;
        self.fixed_top = 0;
        self.fixed_bottom = 0;
        self.cand_top_votes = None;
        self.cand_bottom_votes = None;
        self.margin_recheck_skip = 0;
        self.header_rows = Vec::new();
        self.footer_rows = Vec::new();
        self.rows.clear_and_shrink();
        self.below_rows = 0;
        self.above_rows = 0;
        self.committed = None;
        self.prev = None;
        self.viewport_y = 0;
        self.last_dy = None;
        self.last_direction = None;
        self.upward_established = false;
        self.frame_count = 0;
        self.preview_row_scratch = Vec::new();
    }

    /// Assembles the full-resolution stitched image (flushing any pending delta first).
    pub fn to_image(&mut self) -> Option<RgbaImage> {
        let _ = self.flush_pending();
        let total_h = self.total_height();
        if self.width == 0 || total_h == 0 {
            return None;
        }
        let stride = self.width as usize * 4;
        let total_bytes = (total_h as usize).checked_mul(stride)?;
        let mut out = vec![0u8; total_bytes];
        let mut offset = 0usize;

        if !self.header_rows.is_empty() {
            let len = self.header_rows.len().min(out.len().saturating_sub(offset));
            out[offset..offset + len].copy_from_slice(&self.header_rows[..len]);
            offset += len;
        }
        let active_rows = self.above_rows + self.below_rows;
        if active_rows > 0 {
            let len = (active_rows as usize) * stride;
            if offset + len <= out.len() {
                self.rows
                    .copy_to(-(self.above_rows as i32), active_rows, &mut out[offset..offset + len])
                    .ok()?;
                offset += len;
            }
        }
        if !self.footer_rows.is_empty() {
            let len = self.footer_rows.len().min(out.len().saturating_sub(offset));
            out[offset..offset + len].copy_from_slice(&self.footer_rows[..len]);
        }
        RgbaImage::from_raw(self.width, total_h, out).ok()
    }

    /// Streams the stitched image directly from `header_rows` + [`PagedRows`] + `footer_rows` into
    /// a PNG byte vector in 64-row strips (~0.5 MB scratch), NEVER allocating a full contiguous
    /// uncompressed RGBA buffer (saves 150-300+ MB on long scrolling screenshots).
    pub fn encode_png_streaming(&mut self) -> Result<Option<((u32, u32), Vec<u8>)>> {
        use std::io::Write as _;

        let _ = self.flush_pending();
        let total_h = self.total_height();
        if self.width == 0 || total_h == 0 {
            return Ok(None);
        }
        self.rows.clear_cache();

        let stride = (self.width as usize)
            .checked_mul(4)
            .ok_or_else(|| CaptureError::Stitch("PNG stride overflow".into()))?;
        let mut buf = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buf, self.width, total_h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            let mut writer = encoder
                .write_header()
                .map_err(|e| CaptureError::Stitch(format!("PNG header error: {e}")))?;
            let mut stream = writer
                .stream_writer()
                .map_err(|e| CaptureError::Stitch(format!("PNG stream error: {e}")))?;

            if !self.header_rows.is_empty() {
                let header_bytes = (self.fixed_top as usize * stride).min(self.header_rows.len());
                stream
                    .write_all(&self.header_rows[..header_bytes])
                    .map_err(|e| CaptureError::Stitch(format!("PNG write header error: {e}")))?;
            }

            let active_rows = self.above_rows + self.below_rows;
            if active_rows > 0 {
                const STRIP_ROWS: u32 = 64;
                let mut scratch = vec![0u8; STRIP_ROWS as usize * stride];
                let mut done = 0u32;
                let start_y = -(self.above_rows as i32);
                while done < active_rows {
                    let take = (active_rows - done).min(STRIP_ROWS);
                    let chunk_bytes = take as usize * stride;
                    self.rows.copy_to_uncached(
                        start_y + done as i32,
                        take,
                        &mut scratch[..chunk_bytes],
                    )?;
                    stream
                        .write_all(&scratch[..chunk_bytes])
                        .map_err(|e| CaptureError::Stitch(format!("PNG write body error: {e}")))?;
                    done += take;
                }
            }

            if !self.footer_rows.is_empty() {
                let footer_bytes = (self.fixed_bottom as usize * stride).min(self.footer_rows.len());
                stream
                    .write_all(&self.footer_rows[..footer_bytes])
                    .map_err(|e| CaptureError::Stitch(format!("PNG write footer error: {e}")))?;
            }

            stream
                .finish()
                .map_err(|e| CaptureError::Stitch(format!("PNG finish error: {e}")))?;
        }
        Ok(Some(((self.width, total_h), buf)))
    }

    /// Streams the stitched image directly to PNG bytes and immediately releases all paged segments
    /// and temporary spill files.
    pub fn take_png_streaming(&mut self) -> Result<Option<((u32, u32), Vec<u8>)>> {
        let res = self.encode_png_streaming();
        self.clear_and_shrink();
        res
    }

    /// Flushes any pending delta, assembles the final stitched image while incrementally draining
    /// [`PagedRows`] segments, and immediately releases all remaining caches and temp files.
    pub fn take_image(&mut self) -> Option<RgbaImage> {
        let _ = self.flush_pending();
        let width = self.width;
        let total_h = self.total_height();
        if width == 0 || total_h == 0 {
            self.clear_and_shrink();
            return None;
        }
        let stride = width as usize * 4;
        let total_bytes = (total_h as usize).checked_mul(stride)?;
        // Drop anchors & LRU cache before allocating the final contiguous buffer.
        self.committed = None;
        self.prev = None;
        self.preview_row_scratch = Vec::new();
        self.rows.clear_cache();

        let mut out = vec![0u8; total_bytes];
        let mut offset = 0usize;

        let header = std::mem::take(&mut self.header_rows);
        if !header.is_empty() {
            let len = header.len().min(out.len().saturating_sub(offset));
            out[offset..offset + len].copy_from_slice(&header[..len]);
            offset += len;
        }
        drop(header);

        let active_rows = self.above_rows + self.below_rows;
        if active_rows > 0 {
            let len = (active_rows as usize) * stride;
            if offset + len <= out.len() {
                if self.rows.drain_into(&mut out[offset..offset + len]).is_err() {
                    self.clear_and_shrink();
                    return None;
                }
                offset += len;
            }
        }

        let footer = std::mem::take(&mut self.footer_rows);
        if !footer.is_empty() {
            let len = footer.len().min(out.len().saturating_sub(offset));
            out[offset..offset + len].copy_from_slice(&footer[..len]);
        }
        drop(footer);

        self.clear_and_shrink();
        RgbaImage::from_raw(width, total_h, out).ok()
    }

    /// Consumes the stitcher and returns the final stitched image.
    pub fn finish(mut self) -> Option<RgbaImage> {
        self.take_image()
    }

    /// Builds a compact downscaled preview thumbnail directly from [`PagedRows`] without allocating
    /// a full-resolution copy of the stitched canvas.
    pub fn build_preview_thumbnail(&mut self, max_width: u32) -> Option<RgbaImage> {
        let total_h = self.total_height();
        if self.width == 0 || total_h == 0 {
            return None;
        }
        let target_w = self.width.min(max_width.max(32));
        let raw_h = ((u64::from(total_h) * u64::from(target_w)) / u64::from(self.width)).max(1) as u32;
        let target_h = raw_h.min(2048);
        let final_w = if raw_h > target_h {
            ((u64::from(self.width) * u64::from(target_h)) / u64::from(total_h)).max(16) as u32
        } else {
            target_w
        };

        let src_stride = (self.width as usize) * 4;
        let dst_stride = (final_w as usize) * 4;
        let mut out = vec![0u8; (final_w as usize) * (target_h as usize) * 4];

        let mut x_map = Vec::with_capacity(final_w as usize);
        for dx in 0..final_w {
            let sx = ((u64::from(dx) * u64::from(self.width)) / u64::from(final_w))
                .min(u64::from(self.width - 1)) as usize;
            x_map.push(sx * 4);
        }

        let mut row_buf = std::mem::take(&mut self.preview_row_scratch);
        row_buf.resize(src_stride, 0);
        let mut cached_sy: Option<u32> = None;

        for dy in 0..target_h {
            let sy = ((u64::from(dy) * u64::from(total_h)) / u64::from(target_h))
                .min(u64::from(total_h - 1)) as u32;
            if cached_sy != Some(sy) {
                if self.canvas_row_into(sy, &mut row_buf).is_err() {
                    self.preview_row_scratch = row_buf;
                    return None;
                }
                cached_sy = Some(sy);
            }
            let d_row = (dy as usize) * dst_stride;
            for (dx, &sx_off) in x_map.iter().enumerate() {
                let d_off = d_row + dx * 4;
                out[d_off..d_off + 4].copy_from_slice(&row_buf[sx_off..sx_off + 4]);
            }
        }

        self.preview_row_scratch = row_buf;
        RgbaImage::from_raw(final_w, target_h, out).ok()
    }

    /// Feeds one live captured frame into the bidirectional stitcher.
    pub fn push_frame(&mut self, next: &RgbaImage) -> Result<ScrollStitchOutcome> {
        let w = next.width();
        let h = next.height();
        if w == 0 || h == 0 {
            return Ok(ScrollStitchOutcome::Unchanged);
        }
        if self.committed.is_some() && w == self.width && h == self.frame_height {
            let grid = sample_grid(next.as_bytes(), w as usize, h as usize);
            if let Some(prev) = self.prev.as_ref() {
                if prev.profile.grid == grid && prev.image.as_bytes() == next.as_bytes() {
                    return Ok(ScrollStitchOutcome::Unchanged);
                }
            }
        }
        self.push_frame_owned(next.clone_sdr())
    }

    /// Zero-clone variant of [`Self::push_frame`] that takes ownership of a freshly captured frame,
    /// eliminating a redundant full-region RGBA copy on every 33 FPS live scroll tick.
    pub fn push_frame_owned(&mut self, mut next: RgbaImage) -> Result<ScrollStitchOutcome> {
        next.set_hdr(None);
        let w = next.width();
        let h = next.height();
        if w == 0 || h == 0 {
            return Ok(ScrollStitchOutcome::Unchanged);
        }
        if self.committed.is_none() {
            let first = Arc::new(next);
            self.initialize(first)?;
            return Ok(ScrollStitchOutcome::Initialized(h));
        }

        if w != self.width || h != self.frame_height {
            return Err(CaptureError::Stitch(format!(
                "frame dimension mismatch: {}x{} vs {w}x{h}",
                self.width, self.frame_height
            )));
        }

        // Fast exact-duplicate check using 8x8 sample grid + raw byte equality.
        let grid = sample_grid(next.as_bytes(), w as usize, h as usize);
        if let Some(prev) = self.prev.as_ref() {
            if prev.profile.grid == grid && prev.image.as_bytes() == next.as_bytes() {
                return Ok(ScrollStitchOutcome::Unchanged);
            }
        }

        let image = Arc::new(next);
        let curr = Arc::new(FrameProfile::from_image(&image, &self.config));

        self.frame_count += 1;
        let (eff_top, eff_bottom) =
            if let Some(prev_profile) = self.prev.as_ref().map(|p| p.profile.clone()) {
                self.update_fixed_margins(&prev_profile, &curr, &image)?
            } else {
                (self.fixed_top, self.fixed_bottom)
            };

        let active_top = self.fixed_top;
        let active_bottom = self.frame_height - self.fixed_bottom;
        let active_h = active_bottom.saturating_sub(active_top);
        let search_top = eff_top.max(active_top);
        let search_bottom = (self.frame_height - eff_bottom).min(active_bottom);

        let committed_expected_dy = self
            .last_dy
            .zip(self.prev.as_ref())
            .zip(self.committed.as_ref())
            .map(|((dy, prev), comm)| (prev.y - comm.y).saturating_add(dy));
        let prev_offset = self
            .prev
            .as_ref()
            .zip(self.committed.as_ref())
            .map_or(0, |(prev, comm)| (prev.y - comm.y).abs());
        let prefer_prev = prev_offset > active_h as i32 / 2
            || committed_expected_dy.is_some_and(|dy| dy.abs() > active_h as i32 * 75 / 100);

        let (base_y, shift) = if prefer_prev {
            let prev_match = self.prev.as_ref().map(|prev| {
                (
                    prev.y,
                    estimate_shift(
                        &prev.profile,
                        &curr,
                        search_top,
                        search_bottom,
                        self.last_dy,
                        &prev.weights,
                        &self.config,
                    ),
                )
            });
            match prev_match {
                Some((prev_y, Ok(dy))) => {
                    if let Some((prev_profile, prev_image)) =
                        self.prev.as_ref().map(|p| (p.profile.clone(), p.image.clone()))
                    {
                        self.commit_frame(prev_profile, &prev_image, prev_y)?;
                    }
                    (prev_y, dy)
                }
                Some((_, Err(_prev_warn))) => {
                    let committed_match = self.committed.as_ref().map(|anchor| {
                        (
                            anchor.y,
                            estimate_shift(
                                &anchor.profile,
                                &curr,
                                search_top,
                                search_bottom,
                                committed_expected_dy,
                                &anchor.weights,
                                &self.config,
                            ),
                        )
                    });
                    match committed_match {
                        Some((anchor_y, Ok(dy))) => (anchor_y, dy),
                        _ => return Ok(ScrollStitchOutcome::LowMatch),
                    }
                }
                None => return Ok(ScrollStitchOutcome::LowMatch),
            }
        } else {
            // Try matching against committed anchor first (zero drift); if out of overlap range
            // or direction reversed abruptly, match against previous frame and commit previous first.
            let committed_match = self.committed.as_ref().map(|anchor| {
                (
                    anchor.y,
                    estimate_shift(
                        &anchor.profile,
                        &curr,
                        search_top,
                        search_bottom,
                        committed_expected_dy,
                        &anchor.weights,
                        &self.config,
                    ),
                )
            });
            match committed_match {
                Some((anchor_y, Ok(dy))) => {
                    let reverses_direction = self.last_dy.is_some_and(|prev_dy| {
                        prev_dy != 0
                            && self.prev.as_ref().is_some_and(|prev| {
                                let step = (anchor_y + dy) - prev.y;
                                step != 0 && step.signum() != prev_dy.signum()
                            })
                    });
                    if reverses_direction {
                        if let Some((prev_y, Ok(p_dy))) = self.prev.as_ref().map(|prev| {
                            (
                                prev.y,
                                estimate_shift(
                                    &prev.profile,
                                    &curr,
                                    search_top,
                                    search_bottom,
                                    self.last_dy,
                                    &prev.weights,
                                    &self.config,
                                ),
                            )
                        }) {
                            if self
                                .last_dy
                                .is_some_and(|prev_dy| p_dy != 0 && p_dy.signum() == prev_dy.signum())
                            {
                                if let Some((prev_profile, prev_image)) = self
                                    .prev
                                    .as_ref()
                                    .map(|p| (p.profile.clone(), p.image.clone()))
                                {
                                    self.commit_frame(prev_profile, &prev_image, prev_y)?;
                                }
                                (prev_y, p_dy)
                            } else {
                                (anchor_y, dy)
                            }
                        } else {
                            (anchor_y, dy)
                        }
                    } else {
                        (anchor_y, dy)
                    }
                }
                Some((_, Err(_committed_warn))) => {
                    let prev_match = self.prev.as_ref().map(|prev| {
                        (
                            prev.y,
                            estimate_shift(
                                &prev.profile,
                                &curr,
                                search_top,
                                search_bottom,
                                self.last_dy,
                                &prev.weights,
                                &self.config,
                            ),
                        )
                    });
                    match prev_match {
                        Some((prev_y, Ok(dy))) => {
                            if let Some((prev_profile, prev_image)) =
                                self.prev.as_ref().map(|p| (p.profile.clone(), p.image.clone()))
                            {
                                self.commit_frame(prev_profile, &prev_image, prev_y)?;
                            }
                            (prev_y, dy)
                        }
                        _ => return Ok(ScrollStitchOutcome::LowMatch),
                    }
                }
                None => return Ok(ScrollStitchOutcome::LowMatch),
            }
        };

        if shift == 0 {
            self.prev = Some(PendingAnchor::new(curr, image, base_y));
            return Ok(ScrollStitchOutcome::Unchanged);
        }

        let next_y = base_y + shift;
        let step_from_prev = next_y - self.viewport_y;
        let before_below = self.below_rows;
        let before_above = self.above_rows;

        // If scroll direction reversed while we had an uncommitted pending frame at the far apex,
        // commit that apex frame first so we never drop the furthest reached pixels!
        let pending_direction = self
            .prev
            .as_ref()
            .zip(self.committed.as_ref())
            .map(|(prev, committed)| (prev.y - committed.y).signum())
            .filter(|dir| *dir != 0);
        if pending_direction
            .is_some_and(|dir| step_from_prev != 0 && dir != step_from_prev.signum())
        {
            if let Some((prev_profile, prev_image, prev_y)) = self
                .prev
                .as_ref()
                .map(|p| (p.profile.clone(), p.image.clone(), p.y))
            {
                self.commit_frame(prev_profile, &prev_image, prev_y)?;
            }
        }

        if step_from_prev > 0 {
            self.last_direction = Some(ScrollDirection::Down);
            self.last_dy = Some(step_from_prev);
        } else if step_from_prev < 0 {
            self.last_direction = Some(ScrollDirection::Up);
            self.last_dy = Some(step_from_prev);
        }
        self.viewport_y = next_y;

        // Hysteresis: wait until enough scroll accumulates relative to the committed anchor
        // before splicing pixels into PagedRows (trailing delta is spliced on idle or finish).
        let commit_threshold = (active_h as i32 / 4).clamp(24, 360);
        let anchor_y = self.committed.as_ref().map_or(0, |a| a.y);
        let delta_from_anchor = next_y - anchor_y;

        if delta_from_anchor.abs() >= commit_threshold {
            self.commit_frame(curr.clone(), &image, next_y)?;
        } else {
            if next_y + active_h as i32 >= self.below_rows as i32 {
                self.update_footer(&image);
            }
            if next_y <= -(self.above_rows as i32) {
                self.update_header(&image);
            }
        }

        self.prev = Some(PendingAnchor::new(curr, image, next_y));

        if self.below_rows > before_below {
            Ok(ScrollStitchOutcome::AppendedDown(
                self.below_rows - before_below,
            ))
        } else if self.above_rows > before_above {
            Ok(ScrollStitchOutcome::PrependedUp(
                self.above_rows - before_above,
            ))
        } else {
            Ok(ScrollStitchOutcome::Moved(step_from_prev))
        }
    }

    /// Convenience wrapper for strictly downward stitching (returns newly appended rows).
    pub fn push_down_frame(&mut self, next: &RgbaImage) -> Result<u32> {
        match self.push_frame(next)? {
            ScrollStitchOutcome::Initialized(h) => Ok(h),
            ScrollStitchOutcome::AppendedDown(rows) => Ok(rows),
            ScrollStitchOutcome::Moved(dy) if dy > 0 => {
                let before = self.below_rows;
                let _ = self.flush_pending()?;
                Ok(self.below_rows.saturating_sub(before))
            }
            ScrollStitchOutcome::Unchanged
            | ScrollStitchOutcome::Moved(_)
            | ScrollStitchOutcome::PrependedUp(_) => Ok(0),
            ScrollStitchOutcome::LowMatch => {
                Err(CaptureError::Stitch("could not align scroll frame".into()))
            }
        }
    }

    fn initialize(&mut self, first_image: Arc<RgbaImage>) -> Result<()> {
        let first = Arc::new(FrameProfile::from_image(&first_image, &self.config));
        self.width = first.width;
        self.frame_height = first.height;
        self.frame_count = 1;
        self.rows = PagedRows::new(first.width);
        self.rows.append_down(0, first_image.as_bytes())?;
        self.below_rows = first.height;
        self.above_rows = 0;
        self.header_rows.clear();
        self.footer_rows.clear();
        self.fixed_top = 0;
        self.fixed_bottom = 0;
        self.cand_top_votes = None;
        self.cand_bottom_votes = None;
        self.margin_recheck_skip = 0;
        self.viewport_y = 0;
        self.last_dy = None;
        self.last_direction = None;
        self.upward_established = false;
        self.committed = Some(CommittedAnchor::new(first.clone(), 0));
        self.prev = Some(PendingAnchor::new(first, first_image, 0));
        Ok(())
    }

    fn votes_settled(votes: Option<(u32, u32)>, current: u32, tolerance: u32) -> bool {
        let Some((v, n)) = votes else {
            return false;
        };
        if n < MARGIN_CHANGE_VOTES {
            return false;
        }
        if v == 0 || current == 0 {
            v == current
        } else {
            v.abs_diff(current) <= tolerance
        }
    }

    fn next_margin_vote(votes: Option<(u32, u32)>, candidate: u32) -> Option<(u32, u32)> {
        if let Some((v, n)) = votes {
            let compatible = if v == 0 || candidate == 0 {
                v == candidate
            } else {
                v.abs_diff(candidate) <= 8
            };
            if compatible {
                return Some((v.min(candidate), (n + 1).min(MARGIN_CHANGE_VOTES)));
            }
        }
        Some((candidate, 1))
    }

    /// Multi-frame consensus sticky header/footer detector (ignores uniform whitespace and pure
    /// vertical stripes). Returns temporary `(search_top, search_bottom)` to shield shift
    /// estimation immediately even before the consensus vote locks in.
    fn update_fixed_margins(
        &mut self,
        prev: &FrameProfile,
        curr: &FrameProfile,
        curr_image: &RgbaImage,
    ) -> Result<(u32, u32)> {
        if self.frame_count > 24
            && Self::votes_settled(self.cand_top_votes, self.fixed_top, 4)
            && Self::votes_settled(self.cand_bottom_votes, self.fixed_bottom, 4)
            && self.margin_recheck_skip < 3
        {
            self.margin_recheck_skip += 1;
            return Ok((self.fixed_top, self.fixed_bottom));
        }
        self.margin_recheck_skip = 0;

        let h = self.frame_height as usize;
        if h < 96 || prev.fine_w == 0 {
            return Ok((self.fixed_top, self.fixed_bottom));
        }
        let max_band = (h * 35 / 100).min(h / 2 - 24);
        if max_band < 8 {
            return Ok((self.fixed_top, self.fixed_bottom));
        }
        let fine_w = prev.fine_w;

        let mut sampled_moving = 0usize;
        let mut sampled_total = 0usize;
        for y in (0..h).step_by(4) {
            let p_row = &prev.fine_luma[y * fine_w..(y + 1) * fine_w];
            let c_row = &curr.fine_luma[y * fine_w..(y + 1) * fine_w];
            let sum: u32 = p_row
                .iter()
                .zip(c_row)
                .map(|(a, b)| u32::from(a.abs_diff(*b)))
                .sum();
            if sum as f32 / fine_w as f32 > 5.0 {
                sampled_moving += 1;
            }
            sampled_total += 1;
        }
        if sampled_moving * 6 < sampled_total {
            return Ok((self.fixed_top, self.fixed_bottom));
        }

        let row_diff_at = |y: usize| -> f32 {
            let p_row = &prev.fine_luma[y * fine_w..(y + 1) * fine_w];
            let c_row = &curr.fine_luma[y * fine_w..(y + 1) * fine_w];
            let sum: u32 = p_row
                .iter()
                .zip(c_row)
                .map(|(a, b)| u32::from(a.abs_diff(*b)))
                .sum();
            sum as f32 / fine_w as f32
        };

        // Top sticky scan.
        let mut cand_top = 0usize;
        let mut seen_texture = false;
        let mut last_textured = 0usize;
        let mut consecutive_moving = 0usize;
        for y in 0..max_band {
            let diff = row_diff_at(y);
            if diff > 5.0 {
                consecutive_moving += 1;
                if consecutive_moving >= 4 {
                    break;
                }
            } else {
                consecutive_moving = 0;
                if diff <= 2.5 {
                    if curr.has_sticky_row_texture(y) {
                        seen_texture = true;
                        last_textured = y + 1;
                        cand_top = y + 1;
                    } else if seen_texture && y + 1 - last_textured <= 8 {
                        cand_top = y + 1;
                    }
                }
            }
        }
        if cand_top > 0 && !curr.band_has_vertical_texture(0, cand_top) {
            cand_top = 0;
        }

        // Bottom sticky scan.
        let mut cand_bottom = 0usize;
        seen_texture = false;
        last_textured = 0;
        consecutive_moving = 0;
        for offset in 0..max_band {
            let y = h - 1 - offset;
            let diff = row_diff_at(y);
            if diff > 5.0 {
                consecutive_moving += 1;
                if consecutive_moving >= 4 {
                    break;
                }
            } else {
                consecutive_moving = 0;
                if diff <= 2.5 {
                    if curr.has_sticky_row_texture(y) {
                        seen_texture = true;
                        last_textured = offset + 1;
                        cand_bottom = offset + 1;
                    } else if seen_texture && offset + 1 - last_textured <= 8 {
                        cand_bottom = offset + 1;
                    }
                }
            }
        }
        if cand_bottom > 0 && !curr.band_has_vertical_texture(h - cand_bottom, h) {
            cand_bottom = 0;
        }

        let cand_top = cand_top as u32;
        let cand_bottom = cand_bottom as u32;

        self.cand_top_votes = Self::next_margin_vote(self.cand_top_votes, cand_top);
        self.cand_bottom_votes = Self::next_margin_vote(self.cand_bottom_votes, cand_bottom);

        let top_votes = if self.fixed_top == 0 {
            INITIAL_MARGIN_VOTES
        } else {
            MARGIN_CHANGE_VOTES
        };
        let bottom_votes = if self.fixed_bottom == 0 {
            INITIAL_MARGIN_VOTES
        } else {
            MARGIN_CHANGE_VOTES
        };
        let next_top = match self.cand_top_votes {
            Some((v, n)) if n >= top_votes => v,
            _ => self.fixed_top,
        };
        let next_bottom = match self.cand_bottom_votes {
            Some((v, n)) if n >= bottom_votes => v,
            _ => self.fixed_bottom,
        };

        let min_active = (self.frame_height / 3).max(64);
        if (next_top != self.fixed_top || next_bottom != self.fixed_bottom)
            && next_top + next_bottom + min_active <= self.frame_height
        {
            self.flush_pending()?;
            self.apply_fixed_margins(next_top, next_bottom, curr_image)?;
        }

        let eff_top = self.fixed_top.max(cand_top);
        let eff_bottom = self.fixed_bottom.max(cand_bottom);
        if eff_top + eff_bottom + min_active <= self.frame_height {
            Ok((eff_top, eff_bottom))
        } else {
            Ok((self.fixed_top, self.fixed_bottom))
        }
    }

    fn apply_fixed_margins(
        &mut self,
        new_top: u32,
        new_bottom: u32,
        curr: &RgbaImage,
    ) -> Result<()> {
        let old_top = self.fixed_top;
        let old_bottom = self.fixed_bottom;
        let old_active_h = self.frame_height.saturating_sub(old_top + old_bottom);
        let at_canvas_top =
            self.committed.is_none() || self.viewport_y <= -(self.above_rows as i32);
        let at_canvas_bottom = self.committed.is_none()
            || self.viewport_y + old_active_h as i32 >= self.below_rows as i32;
        let stride = curr.width() as usize * 4;

        if new_top > old_top {
            let take = (new_top - old_top).min(self.above_rows + self.below_rows);
            if take > 0 {
                let from_above = take.min(self.above_rows);
                if at_canvas_top {
                    self.rows.trim_top_with_origin_shift(take, from_above)?;
                    self.above_rows -= from_above;
                    self.below_rows -= take - from_above;
                    self.fixed_top += take;
                    if from_above > 0 {
                        self.rebase_anchors(from_above as i32);
                    }
                    self.update_header(curr);
                } else {
                    let preserved = self.rows.read_rows_raw(-(self.above_rows as i32), take)?;
                    self.rows.trim_top_with_origin_shift(take, from_above)?;
                    self.above_rows -= from_above;
                    self.below_rows -= take - from_above;
                    self.fixed_top += take;
                    if from_above > 0 {
                        self.rebase_anchors(from_above as i32);
                    }
                    self.header_rows.extend_from_slice(&preserved);
                }
            }
        } else if new_top < old_top {
            let restored = old_top - new_top;
            let exposed =
                self.header_rows[new_top as usize * stride..old_top as usize * stride].to_vec();
            self.rows.prepend_up(-(self.above_rows as i32), &exposed)?;
            self.above_rows += restored;
            self.fixed_top = new_top;
            self.rebase_anchors(-(restored as i32));
            if at_canvas_top {
                self.update_header(curr);
            } else {
                self.header_rows.truncate(new_top as usize * stride);
            }
        }

        if new_bottom > old_bottom {
            let take = (new_bottom - old_bottom).min(self.below_rows);
            if take > 0 {
                if at_canvas_bottom {
                    self.rows.trim_bottom(take)?;
                    self.below_rows -= take;
                    self.fixed_bottom += take;
                    self.update_footer(curr);
                } else {
                    let preserved = self
                        .rows
                        .read_rows_raw((self.below_rows - take) as i32, take)?;
                    self.rows.trim_bottom(take)?;
                    self.below_rows -= take;
                    self.fixed_bottom += take;
                    let mut next_footer = preserved;
                    next_footer.extend_from_slice(&self.footer_rows);
                    self.footer_rows = next_footer;
                }
            }
        } else if new_bottom < old_bottom {
            let restored = old_bottom - new_bottom;
            let exposed = self.footer_rows[..restored as usize * stride].to_vec();
            self.rows.append_down(self.below_rows as i32, &exposed)?;
            self.below_rows += restored;
            self.fixed_bottom = new_bottom;
            if at_canvas_bottom {
                self.update_footer(curr);
            } else {
                self.footer_rows.drain(..restored as usize * stride);
            }
        }

        self.margin_recheck_skip = 0;
        Ok(())
    }

    fn rebase_anchors(&mut self, delta_y: i32) {
        if let Some(anchor) = &mut self.committed {
            anchor.y += delta_y;
        }
        if let Some(anchor) = &mut self.prev {
            anchor.y += delta_y;
        }
        self.viewport_y += delta_y;
    }

    fn update_header(&mut self, curr: &RgbaImage) {
        if self.fixed_top == 0 {
            self.header_rows.clear();
            return;
        }
        let rows = raw_rows(curr, 0, self.fixed_top);
        self.header_rows.clear();
        self.header_rows.extend_from_slice(rows);
    }

    fn update_footer(&mut self, curr: &RgbaImage) {
        if self.fixed_bottom == 0 {
            self.footer_rows.clear();
            return;
        }
        let start = self.frame_height - self.fixed_bottom;
        let rows = raw_rows(curr, start, self.frame_height);
        self.footer_rows.clear();
        self.footer_rows.extend_from_slice(rows);
    }

    /// Splice `frame` whose active top lands at virtual `y` into `PagedRows`.
    fn commit_frame(
        &mut self,
        frame: Arc<FrameProfile>,
        image: &RgbaImage,
        y: i32,
    ) -> Result<()> {
        let active_top = self.fixed_top;
        let active_bottom = self.frame_height - self.fixed_bottom;
        let active_h = active_bottom.saturating_sub(active_top);
        if active_h == 0 {
            return Ok(());
        }
        let stride = frame.row_bytes();
        let top_extent = -(self.above_rows as i32);
        let bottom_extent = self.below_rows as i32;
        let y_end = y + active_h as i32;

        // Rubber-band / in-bounds protection: if entirely inside already-stitched span, move the
        // anchor cleanly without duplicating rows.
        if y >= top_extent && y_end <= bottom_extent {
            self.committed = Some(CommittedAnchor::new(frame, y));
            return Ok(());
        }

        let mut did_splice = false;

        // Downward growth: y_end > bottom_extent
        if y_end > bottom_extent {
            if y > bottom_extent {
                return Err(CaptureError::Stitch(format!(
                    "scroll frame has no downward overlap: y={y} canvas_bottom={bottom_extent}"
                )));
            }
            let overlap_start = y.max(top_extent);
            let overlap_end = bottom_extent;
            let seam_y = if overlap_end > overlap_start + 8 {
                self.best_seam(image, y, active_top, overlap_start, overlap_end)?
            } else {
                bottom_extent
            };
            let overwrite_start = seam_y.max(0);
            if overwrite_start < bottom_extent {
                let src_start = (overwrite_start - y) as u32 + active_top;
                let src_end = (bottom_extent - y) as u32 + active_top;
                let raw = raw_rows(image, src_start, src_end);
                self.rows.write_rows(
                    overwrite_start,
                    (bottom_extent - overwrite_start) as u32,
                    raw,
                )?;
            }
            let src_start = (bottom_extent - y) as u32 + active_top;
            let src_end = (y_end - y) as u32 + active_top;
            let raw = raw_rows(image, src_start, src_end);
            self.rows.append_down(bottom_extent, raw)?;
            self.below_rows += (y_end - bottom_extent) as u32;
            self.update_footer(image);
            did_splice = true;
        }

        // Upward growth: y < top_extent
        if y < top_extent {
            let allow_new = (top_extent - y) as u32;
            if y_end < top_extent {
                return Err(CaptureError::Stitch(format!(
                    "scroll frame has no upward overlap: frame_bottom={y_end} canvas_top={top_extent}"
                )));
            }
            // Guard against macOS top rubber-band solid blank overscroll: require >= 24 px or
            // non-trivial texture in the newly exposed top band.
            let allow_y = top_extent - allow_new as i32;
            let newly_exposed_has_texture = {
                let start_r = (allow_y.max(y) - y) as u32 + active_top;
                let end_r = (top_extent.min(y_end) - y) as u32 + active_top;
                frame.row_grad[start_r as usize..end_r as usize]
                    .iter()
                    .any(|&g| g >= 1.5)
            };
            if self.upward_established || allow_new >= 24 || newly_exposed_has_texture {
                self.upward_established = true;
                let overlap_start = top_extent;
                let overlap_end = y_end.min(bottom_extent);
                let seam_y = if overlap_end > overlap_start + 8 {
                    self.best_seam(image, y, active_top, overlap_start, overlap_end)?
                } else {
                    top_extent
                };

                if top_extent < seam_y {
                    let src_start = (top_extent - y) as u32 + active_top;
                    let src_end = (seam_y - y) as u32 + active_top;
                    self.rows.write_rows(
                        top_extent,
                        (seam_y - top_extent) as u32,
                        raw_rows(image, src_start, src_end),
                    )?;
                }

                let mut pixels = Vec::with_capacity(allow_new as usize * stride);
                for cy in allow_y..top_extent {
                    let src_row = (cy - y) as u32 + active_top;
                    pixels.extend_from_slice(raw_rows(image, src_row, src_row + 1));
                }
                self.rows.prepend_up(top_extent, &pixels)?;
                self.above_rows += allow_new;
                self.update_header(image);
                did_splice = true;
            }
        }

        if did_splice {
            self.committed = Some(CommittedAnchor::new(frame, y));
        }
        Ok(())
    }

    fn best_seam(
        &mut self,
        frame: &RgbaImage,
        frame_y: i32,
        active_top: u32,
        overlap_start: i32,
        overlap_end: i32,
    ) -> Result<i32> {
        let span = overlap_end - overlap_start;
        let lo = overlap_start + span * 3 / 10;
        let hi = (overlap_start + span * 7 / 10).max(lo + 1);
        let mut best_y = (lo + hi) / 2;
        let mut best_diff = u64::MAX;
        let step_x = (self.width as usize / 64).max(1);
        let interior = interior_columns(self.width as usize, &self.config);
        let mut existing = vec![0u8; self.width as usize * 4];

        if hi - lo > 64 {
            let step_y = ((hi - lo) / 64).max(1);
            for cy in (lo..hi).step_by(step_y as usize) {
                let src_row = (cy - frame_y) as u32 + active_top;
                let src = raw_rows(frame, src_row, src_row + 1);
                self.rows.copy_to(cy, 1, &mut existing)?;
                let diff = sampled_row_diff(&existing, src, step_x, interior.clone());
                if diff < best_diff {
                    best_diff = diff;
                    best_y = cy;
                }
            }
            let refine_lo = (best_y - step_y).max(lo);
            let refine_hi = (best_y + step_y + 1).min(hi);
            for cy in refine_lo..refine_hi {
                let src_row = (cy - frame_y) as u32 + active_top;
                let src = raw_rows(frame, src_row, src_row + 1);
                self.rows.copy_to(cy, 1, &mut existing)?;
                let diff = sampled_row_diff(&existing, src, step_x, interior.clone());
                if diff < best_diff {
                    best_diff = diff;
                    best_y = cy;
                }
            }
        } else {
            for cy in lo..hi {
                let src_row = (cy - frame_y) as u32 + active_top;
                let src = raw_rows(frame, src_row, src_row + 1);
                self.rows.copy_to(cy, 1, &mut existing)?;
                let diff = sampled_row_diff(&existing, src, step_x, interior.clone());
                if diff < best_diff {
                    best_diff = diff;
                    best_y = cy;
                }
            }
        }
        Ok(best_y)
    }

    fn canvas_row_into(&mut self, y: u32, dst: &mut [u8]) -> Result<()> {
        let stride = self.width as usize * 4;
        let y = y as usize;
        let h_top = self.fixed_top as usize;
        if y < h_top {
            let off = y * stride;
            dst.copy_from_slice(&self.header_rows[off..off + stride]);
            return Ok(());
        }
        let y = y - h_top;
        let above_len = self.above_rows as usize;
        if y < above_len {
            let row = -(above_len as i64) + y as i64;
            self.rows.copy_to(row as i32, 1, dst)?;
            return Ok(());
        }
        let y = y - above_len;
        let below_len = self.below_rows as usize;
        if y < below_len {
            self.rows.copy_to(y as i32, 1, dst)?;
            return Ok(());
        }
        let y = y - below_len;
        let off = y * stride;
        dst.copy_from_slice(&self.footer_rows[off..off + stride]);
        Ok(())
    }
}

fn raw_rows(image: &RgbaImage, y0: u32, y1: u32) -> &[u8] {
    let stride = image.width() as usize * 4;
    let start = y0 as usize * stride;
    let end = (y1 as usize * stride).min(image.as_bytes().len());
    &image.as_bytes()[start..end]
}

fn interior_columns(width: usize, config: &ScrollStitchConfig) -> Range<usize> {
    let scale = if config.scale.is_finite() && config.scale > 0.0 {
        config.scale
    } else {
        1.0
    };
    let margin_l = ((4.0 * scale).round() as usize).min(width / 16);
    let margin_r = if config.ignore_right_margin_px == 0 {
        0
    } else {
        ((config.ignore_right_margin_px as f32 * scale).round() as usize).min(width / 6)
    };
    let start = margin_l;
    let end = width.saturating_sub(margin_r).max(start + 1).min(width);
    start..end
}

#[inline]
fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((u16::from(r) * 77 + u16::from(g) * 150 + u16::from(b) * 29) >> 8) as u8
}

fn sample_grid(raw: &[u8], w: usize, h: usize) -> [u32; 64] {
    let mut grid = [0u32; 64];
    if w == 0 || h == 0 {
        return grid;
    }
    for gy in 0..8 {
        let y = ((gy * 2 + 1) * h / 16).min(h - 1);
        for gx in 0..8 {
            let x = ((gx * 2 + 1) * w / 16).min(w - 1);
            let p = (y * w + x) * 4;
            grid[gy * 8 + gx] =
                (u32::from(raw[p]) << 16) | (u32::from(raw[p + 1]) << 8) | u32::from(raw[p + 2]);
        }
    }
    grid
}

fn sampled_row_diff(a: &[u8], b: &[u8], step_x: usize, interior: Range<usize>) -> u64 {
    let mut sum = 0u64;
    let pixels = a.len().min(b.len()) / 4;
    let start = interior.start.min(pixels);
    let end = interior.end.min(pixels).max(start);
    for x in (start..end).step_by(step_x.max(1)) {
        let p = x * 4;
        sum += u64::from(a[p].abs_diff(b[p]))
            + u64::from(a[p + 1].abs_diff(b[p + 1]))
            + u64::from(a[p + 2].abs_diff(b[p + 2]));
    }
    sum
}

#[derive(Clone, Copy, Debug)]
struct FineScore {
    mad: f32,
    inlier: f32,
    textured_mad: f32,
    textured_inlier: f32,
    trimmed_mad: f32,
    trimmed_inlier: f32,
    trimmed_grad_share: f32,
    textured_rows: usize,
    vert_textured_rows: usize,
    worst_scrolling_band_mad: f32,
    worst_scrolling_band_inlier: f32,
}

impl FineScore {
    fn qualifies_trimmed(&self) -> bool {
        self.textured_rows >= 6
            && self.vert_textured_rows >= 2
            && self.trimmed_grad_share >= 0.60
            && self.trimmed_mad <= 4.5
            && self.trimmed_inlier >= 0.93
    }

    fn effective_mad(&self) -> f32 {
        if self.qualifies_trimmed() {
            self.mad.min(self.trimmed_mad + 0.75)
        } else {
            self.mad
        }
    }

    fn standard_ok(&self, max_mad: f32) -> bool {
        self.vert_textured_rows >= 2
            && self.mad <= max_mad
            && self.inlier >= MIN_INLIER_RATIO
            && self.textured_mad <= 15.0
            && self.textured_inlier >= 0.78
            && self.worst_scrolling_band_mad <= 18.0
            && self.worst_scrolling_band_inlier >= 0.72
    }
}

fn eval_coarse_shift(
    prev: &FrameProfile,
    curr: &FrameProfile,
    c_top: i32,
    c_bot: i32,
    c_dy: i32,
    weights: &BandWeights,
) -> Option<(i32, f32)> {
    let ov_start = c_top.max(c_top + c_dy);
    let ov_end = c_bot.min(c_bot + c_dy);
    let ov_len = ov_end - ov_start;
    if ov_len < 4 {
        return None;
    }
    let coarse_w = prev.coarse_w.max(1);
    let mut weighted_err = 0.0_f32;
    let mut weight_sum = 0.0_f32;
    let row_step = (ov_len / 64).max(1) as usize;
    for y in (ov_start..ov_end).step_by(row_step) {
        let py = y as usize;
        let cy = (y - c_dy) as usize;
        let w = weights.coarse_weight[py].max(0.25);
        let p_row = &prev.coarse_luma[py * coarse_w..(py + 1) * coarse_w];
        let c_row = &curr.coarse_luma[cy * coarse_w..(cy + 1) * coarse_w];
        let err: u32 = p_row
            .iter()
            .zip(c_row)
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .sum();
        weighted_err += (err as f32 / coarse_w as f32) * w;
        weight_sum += w;
    }
    (weight_sum > 0.0).then(|| (c_dy, weighted_err / weight_sum))
}

fn coarse_band_scores(
    prev: &FrameProfile,
    curr: &FrameProfile,
    c_top: i32,
    c_bot: i32,
    c_lo: i32,
    c_hi: i32,
    weights: &BandWeights,
) -> Vec<(i32, f32)> {
    let mut scores = Vec::with_capacity((c_hi - c_lo + 1).max(0) as usize);
    for c_dy in c_lo..=c_hi {
        if let Some(entry) = eval_coarse_shift(prev, curr, c_top, c_bot, c_dy, weights) {
            scores.push(entry);
        }
    }
    scores
}

fn coarse_band_scores_two_step(
    prev: &FrameProfile,
    curr: &FrameProfile,
    c_top: i32,
    c_bot: i32,
    c_lo: i32,
    c_hi: i32,
    weights: &BandWeights,
) -> (Vec<(i32, f32)>, f32) {
    let mut scores = Vec::with_capacity(((c_hi - c_lo).max(0) as usize) / 2 + 2);
    let mut c_dy = c_lo;
    while c_dy <= c_hi {
        if let Some(entry) = eval_coarse_shift(prev, curr, c_top, c_bot, c_dy, weights) {
            scores.push(entry);
        }
        c_dy += 2;
    }
    if (c_hi - c_lo) % 2 != 0 {
        if let Some(entry) = eval_coarse_shift(prev, curr, c_top, c_bot, c_hi, weights) {
            scores.push(entry);
        }
    }
    if scores.is_empty() {
        return (Vec::new(), 0.0);
    }

    let mut raw: Vec<f32> = scores.iter().map(|&(_, s)| s).collect();
    let mid = raw.len() / 2;
    let (_, median_ref, _) = raw.select_nth_unstable_by(mid, f32::total_cmp);
    let median_score = *median_ref;

    let mut ranked: Vec<(usize, f32)> = scores
        .iter()
        .enumerate()
        .map(|(i, &(_, s))| (i, s))
        .collect();
    ranked.sort_by(|a, b| a.1.total_cmp(&b.1));

    let mut neighbors = Vec::new();
    for (idx, _) in ranked.into_iter().take(32) {
        let base_dy = scores[idx].0;
        for delta in [-1, 1] {
            let n_dy = base_dy + delta;
            if (c_lo..=c_hi).contains(&n_dy) {
                neighbors.push(n_dy);
            }
        }
    }
    for i in 0..scores.len() {
        let (base_dy, s) = scores[i];
        let left_ok = i == 0 || s <= scores[i - 1].1;
        let right_ok = i + 1 == scores.len() || s <= scores[i + 1].1;
        if left_ok && right_ok {
            for delta in [-1, 1] {
                let n_dy = base_dy + delta;
                if (c_lo..=c_hi).contains(&n_dy) {
                    neighbors.push(n_dy);
                }
            }
        }
    }
    neighbors.sort_unstable();
    neighbors.dedup();

    let mut pass2 = Vec::new();
    for n_dy in neighbors {
        if scores.binary_search_by_key(&n_dy, |&(d, _)| d).is_err() {
            if let Some(entry) = eval_coarse_shift(prev, curr, c_top, c_bot, n_dy, weights) {
                pass2.push(entry);
            }
        }
    }
    if !pass2.is_empty() {
        scores.extend(pass2);
        scores.sort_unstable_by_key(|&(d, _)| d);
    }
    (scores, median_score)
}

fn coarse_minima(scores: &[(i32, f32)], limit: usize) -> Vec<(i32, f32)> {
    let mut candidates = Vec::new();
    for i in 0..scores.len() {
        let (dy, score) = scores[i];
        let left_ok = i == 0 || score <= scores[i - 1].1;
        let right_ok = i + 1 == scores.len() || score <= scores[i + 1].1;
        if left_ok && right_ok {
            candidates.push((dy, score));
        }
    }
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
    candidates.truncate(limit);
    candidates
}

fn select_coarse_candidates(scores: &[(i32, f32)], c_normal_max: i32) -> Vec<(i32, f32)> {
    let mut normal = Vec::new();
    let mut extreme = Vec::new();
    for i in 0..scores.len() {
        let (dy, score) = scores[i];
        let left_ok = i == 0 || score <= scores[i - 1].1;
        let right_ok = i + 1 == scores.len() || score <= scores[i + 1].1;
        if left_ok && right_ok {
            if dy.abs() <= c_normal_max {
                normal.push((dy, score));
            } else {
                extreme.push((dy, score));
            }
        }
    }
    normal.sort_by(|a, b| a.1.total_cmp(&b.1));
    normal.truncate(MAX_COARSE_CANDIDATES);
    extreme.sort_by(|a, b| a.1.total_cmp(&b.1));
    extreme.truncate(4);
    normal.extend(extreme);
    normal
}

struct FineSearch<'a> {
    prev: &'a FrameProfile,
    curr: &'a FrameProfile,
    active_top: i32,
    active_bottom: i32,
    max_shift: i32,
    weights: &'a BandWeights,
    cache: Vec<(i32, Option<FineScore>)>,
}

impl<'a> FineSearch<'a> {
    fn new(
        prev: &'a FrameProfile,
        curr: &'a FrameProfile,
        active_top: i32,
        active_bottom: i32,
        max_shift: i32,
        weights: &'a BandWeights,
    ) -> Self {
        Self {
            prev,
            curr,
            active_top,
            active_bottom,
            max_shift,
            weights,
            cache: Vec::with_capacity(64),
        }
    }

    fn score_at(&mut self, dy: i32) -> Option<FineScore> {
        if let Some(&(_, cached)) = self.cache.iter().find(|&&(d, _)| d == dy) {
            return cached;
        }
        let score = score_fine_shift(
            self.prev,
            self.curr,
            self.active_top,
            self.active_bottom,
            dy,
            self.weights,
        );
        self.cache.push((dy, score));
        score
    }

    fn refine_one(&mut self, c_dy: i32) -> Option<(i32, FineScore)> {
        let center = c_dy * COARSE_STRIDE as i32;
        let lo = (center - COARSE_STRIDE as i32).max(-self.max_shift);
        let hi = (center + COARSE_STRIDE as i32).min(self.max_shift);
        let mut best_local: Option<(i32, FineScore)> = None;
        for dy in lo..=hi {
            if let Some(score) = self.score_at(dy) {
                if best_local.is_none_or(|(_, b)| score.effective_mad() < b.effective_mad()) {
                    best_local = Some((dy, score));
                }
            }
        }
        best_local
    }

    fn refine_all(&mut self, candidates: &[(i32, f32)]) -> Vec<(i32, FineScore)> {
        let mut fine_results = Vec::with_capacity(candidates.len());
        for &(c_dy, _) in candidates {
            if let Some(best) = self.refine_one(c_dy) {
                fine_results.push(best);
            }
        }
        fine_results
    }
}

fn narrow_strict_ok(score: FineScore) -> bool {
    score.mad <= 3.5
        && score.inlier >= 0.94
        && score.textured_rows >= 8
        && score.vert_textured_rows >= 4
        && score.textured_mad <= 5.0
        && score.textured_inlier >= 0.92
        && score.worst_scrolling_band_mad <= 6.5
        && score.worst_scrolling_band_inlier >= 0.88
}

/// Estimates signed vertical displacement `dy` of `curr` relative to `prev` over BOTH directions
/// (`[-max_shift ..= +max_shift]`).
///
/// Convention: `dy > 0` means the user scrolled **down** (content moved up on screen);
/// `dy < 0` means the user scrolled **up** (content moved down on screen).
fn estimate_shift(
    prev: &FrameProfile,
    curr: &FrameProfile,
    active_top: u32,
    active_bottom: u32,
    last_dy: Option<i32>,
    prev_weights: &BandWeights,
    config: &ScrollStitchConfig,
) -> std::result::Result<i32, MatchWarning> {
    let active_h = active_bottom.saturating_sub(active_top) as i32;
    if active_h < 32 || prev.fine_w < 8 {
        return Err(MatchWarning::LowTexture);
    }

    let textured_rows = (active_top as usize..active_bottom as usize)
        .filter(|&y| curr.row_vert_grad[y] >= 1.0)
        .take(6)
        .count();
    if textured_rows < 6 {
        return Err(MatchWarning::LowTexture);
    }

    let min_overlap = (active_h / 10).clamp(config.min_overlap_px.max(16) as i32, 120);
    let max_shift = (active_h * 90 / 100).min(active_h - min_overlap);
    if max_shift < 4 {
        return Err(MatchWarning::LowTexture);
    }

    let c_top = (active_top as usize / COARSE_STRIDE) as i32;
    let c_bot = (active_bottom as usize / COARSE_STRIDE).min(prev.coarse_h) as i32;
    if c_bot - c_top < 6 {
        return Err(MatchWarning::LowTexture);
    }
    let c_max = (max_shift / COARSE_STRIDE as i32).max(1);
    let max_mad = config.max_mean_diff.max(MAX_MATCH_MAD);

    let mut fine_search = FineSearch::new(
        prev,
        curr,
        active_top as i32,
        active_bottom as i32,
        max_shift,
        prev_weights,
    );

    // Momentum-guided narrow-window fast path for steady scrolling.
    if let Some(pred) = last_dy {
        if pred != 0 && pred.abs() <= active_h * 80 / 100 {
            let c_pred = (pred as f32 / COARSE_STRIDE as f32).round() as i32;
            let half_win = (c_pred.abs() / 3).clamp(16, 48);
            let win_lo = (c_pred - half_win).max(-c_max);
            let win_hi = (c_pred + half_win).min(c_max);
            let narrow_coarse =
                coarse_band_scores(prev, curr, c_top, c_bot, win_lo, win_hi, prev_weights);
            let narrow_cands = coarse_minima(&narrow_coarse, 5);
            if let Some(&(cand0_c, cand0_coarse_score)) = narrow_cands.first() {
                let cand0_fine = fine_search.refine_one(cand0_c);
                let cand0_sharp = cand0_fine.is_some_and(|(best_dy, best_score)| {
                    narrow_strict_ok(best_score)
                        && [-2, 2].into_iter().any(|delta| {
                            let probe = best_dy + delta;
                            (-max_shift..=max_shift).contains(&probe)
                                && fine_search
                                    .score_at(probe)
                                    .is_some_and(|s| s.mad >= best_score.mad + 1.5)
                        })
                });
                if cand0_sharp {
                    let (best_dy, best_score) = cand0_fine.unwrap();
                    let best_eff = best_score.effective_mad();
                    let mut conflict = false;
                    for &(other_c, other_coarse) in &narrow_cands[1..] {
                        if (other_c * COARSE_STRIDE as i32 - best_dy).abs() <= 7
                            || other_coarse > cand0_coarse_score * 3.0 + 15.0
                        {
                            continue;
                        }
                        if let Some((other_dy, other_score)) = fine_search.refine_one(other_c) {
                            if (other_dy - best_dy).abs() >= 12
                                && (other_score.effective_mad() <= best_eff + 2.0
                                    || other_score.textured_mad <= best_score.textured_mad + 3.0)
                            {
                                conflict = true;
                                break;
                            }
                        }
                    }
                    if !conflict {
                        return Ok(best_dy);
                    }
                }
            }
        }
    }

    // Full symmetric coarse search over BOTH signs: [-c_max ..= +c_max].
    let (coarse_scores, median_coarse_score) = if c_max >= 32 {
        coarse_band_scores_two_step(prev, curr, c_top, c_bot, -c_max, c_max, prev_weights)
    } else {
        let scores = coarse_band_scores(prev, curr, c_top, c_bot, -c_max, c_max, prev_weights);
        if scores.is_empty() {
            return Err(MatchWarning::TooFast);
        }
        let mut raw_coarse: Vec<f32> = scores.iter().map(|&(_, s)| s).collect();
        let mid = raw_coarse.len() / 2;
        let (_, median_ref, _) = raw_coarse.select_nth_unstable_by(mid, f32::total_cmp);
        let median = *median_ref;
        (scores, median)
    };
    if coarse_scores.is_empty() {
        return Err(MatchWarning::TooFast);
    }

    let normal_limit = active_h * 80 / 100;
    let c_normal_max = normal_limit / COARSE_STRIDE as i32;
    let candidates = select_coarse_candidates(&coarse_scores, c_normal_max);
    let mut fine_results = fine_search.refine_all(&candidates);
    if fine_results.is_empty() {
        return Err(MatchWarning::TooFast);
    }

    fine_results.sort_by(|a, b| a.1.effective_mad().total_cmp(&b.1.effective_mad()));

    let normal_ok = |s: &FineScore| {
        let standard_ok = s.standard_ok(max_mad);
        let trimmed_ok = s.qualifies_trimmed();
        let sharp_aa_ok = s.textured_rows >= 6
            && s.vert_textured_rows >= 2
            && s.mad <= 10.5
            && s.inlier >= 0.84
            && s.textured_mad <= 18.0
            && s.textured_inlier >= 0.75
            && s.worst_scrolling_band_mad <= 22.0
            && s.worst_scrolling_band_inlier >= 0.68
            && median_coarse_score >= 12.0
            && median_coarse_score >= s.mad * 2.5;
        standard_ok || trimmed_ok || sharp_aa_ok
    };

    if let Some(&(best_dy, best_score)) = fine_results
        .iter()
        .find(|&&(dy, ref s)| dy.abs() <= normal_limit && normal_ok(s))
    {
        let best_eff = best_score.effective_mad();
        let near_ties: Vec<(i32, FineScore)> = fine_results
            .iter()
            .copied()
            .filter(|(dy, score)| {
                dy.abs() <= normal_limit
                    && (*dy == best_dy
                        || ((score.standard_ok(max_mad) || score.qualifies_trimmed())
                            && score.effective_mad() <= best_eff + 1.5
                            && score.textured_mad <= best_score.textured_mad + 2.0
                            && score.worst_scrolling_band_mad
                                <= best_score.worst_scrolling_band_mad + 3.0))
            })
            .collect();

        if near_ties.len() > 1 && near_ties.iter().any(|(dy, _)| (dy - best_dy).abs() >= 12) {
            if let Some(prev_dy) = last_dy {
                let chosen = near_ties
                    .iter()
                    .copied()
                    .min_by(|(dy_a, s_a), (dy_b, s_b)| {
                        let cost_a =
                            s_a.effective_mad() + ((*dy_a - prev_dy).abs() as f32) * 0.004;
                        let cost_b =
                            s_b.effective_mad() + ((*dy_b - prev_dy).abs() as f32) * 0.004;
                        cost_a.total_cmp(&cost_b)
                    })
                    .unwrap();
                return Ok(chosen.0);
            }
        }
        return Ok(best_dy);
    }

    let (best_dy, best_score) = fine_results[0];
    let best_eff = best_score.effective_mad();
    let accepted = if best_dy.abs() > normal_limit {
        let strong_match = (best_score.mad <= 5.0
            && best_score.inlier >= 0.92
            && best_score.textured_mad <= 6.0
            && best_score.worst_scrolling_band_mad <= 12.0
            && best_score.worst_scrolling_band_inlier >= 0.80)
            || (best_score.trimmed_grad_share >= 0.65
                && best_score.trimmed_mad <= 3.5
                && best_score.trimmed_inlier >= 0.95);
        let unique = !fine_results.iter().any(|&(dy, s)| {
            (dy - best_dy).abs() >= 12
                && (s.standard_ok(max_mad) || s.qualifies_trimmed())
                && s.effective_mad() < best_eff + 3.0
        });
        best_score.textured_rows >= 6
            && best_score.vert_textured_rows >= 2
            && strong_match
            && unique
    } else {
        false
    };

    if !accepted {
        return Err(MatchWarning::TooFast);
    }

    Ok(best_dy)
}

fn score_fine_shift(
    prev: &FrameProfile,
    curr: &FrameProfile,
    active_top: i32,
    active_bottom: i32,
    dy: i32,
    weights: &BandWeights,
) -> Option<FineScore> {
    let ov_start = active_top.max(active_top + dy);
    let ov_end = active_bottom.min(active_bottom + dy);
    let ov_len = ov_end - ov_start;
    let fx0 = weights.fine_x.start;
    let fx1 = weights.fine_x.end;
    let span_w = fx1.saturating_sub(fx0);
    if ov_len < 16 || span_w < 8 {
        return None;
    }

    let buckets = MAX_FINE_ROWS.min(ov_len as usize);
    let mut weighted_err = 0.0_f32;
    let mut weight_sum = 0.0_f32;
    let mut inliers = 0usize;
    let mut samples = 0usize;
    let mut textured_rows = 0usize;
    let mut vert_textured_rows = 0usize;

    let use_bands = span_w >= 64;
    let mut band_weighted_err = [0.0_f32; 8];
    let mut band_weight_sum = [0.0_f32; 8];
    let mut band_inliers = [0usize; 8];
    let mut band_samples = [0usize; 8];
    let mut band_grad = [0u64; 8];
    let mut band_edge_total = [0usize; 8];
    let mut band_edge_static = [0usize; 8];
    let mut band_same_inliers = [0usize; 8];

    for b in 0..buckets {
        let r0 = ov_start + (b as i32 * ov_len) / buckets as i32;
        let r1 = (ov_start + ((b + 1) as i32 * ov_len) / buckets as i32).max(r0 + 1);
        let mut pick_y = r0;
        let mut best_w = -1.0_f32;
        let mut best_hg = -1.0_f32;
        for y in r0..r1 {
            let mw = weights.row_match_weight[y as usize];
            let hg = weights.row_grad[y as usize];
            if mw > best_w || (mw == best_w && hg > best_hg) {
                best_w = mw;
                best_hg = hg;
                pick_y = y;
            }
        }
        let py = pick_y as usize;
        let cy = (pick_y - dy) as usize;
        let row_mw = weights.row_match_weight[py];
        let row_hg = weights.row_grad[py];
        if row_hg >= 1.5 {
            textured_rows += 1;
        }
        if row_mw >= 1.0 {
            vert_textured_rows += 1;
        }
        let p_row = &prev.fine_luma[py * prev.fine_w..(py + 1) * prev.fine_w];
        let prev_y = py.saturating_sub(1);
        let p_above = &prev.fine_luma[prev_y * prev.fine_w..(prev_y + 1) * prev.fine_w];
        let next_y = (py + 1).min(prev.height as usize - 1);
        let p_below = &prev.fine_luma[next_y * prev.fine_w..(next_y + 1) * prev.fine_w];
        let c_row = &curr.fine_luma[cy * curr.fine_w..(cy + 1) * curr.fine_w];
        let c_same_row = &curr.fine_luma[py * curr.fine_w..(py + 1) * curr.fine_w];
        let w = row_mw.max(row_hg * 0.25).max(0.5);

        if use_bands {
            let mut row_err = 0u32;
            for band in 0..8 {
                let bx0 = fx0 + band * span_w / 8;
                let bx1 = fx0 + (band + 1) * span_w / 8;
                let band_len = bx1 - bx0;
                let mut b_err = 0u32;
                let mut b_inl = 0usize;
                let mut b_grad = 0u64;
                for x in bx0..bx1 {
                    let pa = p_row[x];
                    let d = pa.abs_diff(c_row[x]);
                    b_err += u32::from(d);
                    if d <= INLIER_THRESHOLD {
                        b_inl += 1;
                    }
                    let same_static = pa.abs_diff(c_same_row[x]) <= INLIER_THRESHOLD;
                    if same_static {
                        band_same_inliers[band] += 1;
                    }
                    let v_edge = pa.abs_diff(p_above[x]).max(pa.abs_diff(p_below[x]));
                    b_grad += u64::from(v_edge);
                    if v_edge >= 12 || (x > fx0 && pa.abs_diff(p_row[x - 1]) >= 12) {
                        band_edge_total[band] += 1;
                        if same_static {
                            band_edge_static[band] += 1;
                        }
                    }
                }
                row_err += b_err;
                inliers += b_inl;
                samples += band_len;
                band_weighted_err[band] += (b_err as f32 / band_len as f32) * w;
                band_weight_sum[band] += w;
                band_inliers[band] += b_inl;
                band_samples[band] += band_len;
                band_grad[band] += b_grad;
            }
            weighted_err += (row_err as f32 / span_w as f32) * w;
            weight_sum += w;
        } else {
            let mut row_err = 0u32;
            for (&pa, &ca) in p_row[fx0..fx1].iter().zip(&c_row[fx0..fx1]) {
                let d = pa.abs_diff(ca);
                row_err += u32::from(d);
                if d <= INLIER_THRESHOLD {
                    inliers += 1;
                }
                samples += 1;
            }
            weighted_err += (row_err as f32 / span_w as f32) * w;
            weight_sum += w;
        }
    }

    if samples == 0 || weight_sum <= 0.0 {
        return None;
    }
    let mad = weighted_err / weight_sum;
    let inlier = inliers as f32 / samples as f32;
    let (
        textured_mad,
        textured_inlier,
        trimmed_mad,
        trimmed_inlier,
        trimmed_grad_share,
        worst_scrolling_band_mad,
        worst_scrolling_band_inlier,
    ) = if use_bands {
        let mut order: [usize; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
        order.sort_by(|&a, &b| {
            let mad_a = band_weighted_err[a] / band_weight_sum[a].max(1.0);
            let mad_b = band_weighted_err[b] / band_weight_sum[b].max(1.0);
            mad_a.total_cmp(&mad_b)
        });
        let total_grad: u64 = band_grad.iter().sum();
        let min_band_grad = (total_grad / 24).max(1);
        let mut tex_err = 0.0_f32;
        let mut tex_w = 0.0_f32;
        let mut tex_inl = 0usize;
        let mut tex_samples = 0usize;
        if total_grad > 0 {
            for band in 0..8 {
                if band_grad[band] >= min_band_grad {
                    tex_err += band_weighted_err[band];
                    tex_w += band_weight_sum[band];
                    tex_inl += band_inliers[band];
                    tex_samples += band_samples[band];
                }
            }
        }
        let tx_mad = if tex_w > 0.0 { tex_err / tex_w } else { mad };
        let tx_inlier = if tex_samples > 0 {
            tex_inl as f32 / tex_samples as f32
        } else {
            inlier
        };

        let trimmable = |band: usize| {
            band_edge_total[band] > 0
                && band_samples[band] > 0
                && band_edge_static[band] * 100 >= band_edge_total[band] * 75
                && band_same_inliers[band] * 100 >= band_samples[band] * 85
        };
        let mut worst_scroll_mad = 0.0_f32;
        let mut worst_scroll_inlier = 1.0_f32;
        let mut any_scroll_band = false;
        if total_grad > 0 {
            for band in 0..8 {
                if band_grad[band] >= min_band_grad && !trimmable(band) && band_samples[band] > 0 {
                    let b_mad = band_weighted_err[band] / band_weight_sum[band].max(1.0);
                    let b_inl = band_inliers[band] as f32 / band_samples[band] as f32;
                    worst_scroll_mad = worst_scroll_mad.max(b_mad);
                    worst_scroll_inlier = worst_scroll_inlier.min(b_inl);
                    any_scroll_band = true;
                }
            }
        }
        let worst_scroll_mad = if any_scroll_band {
            worst_scroll_mad
        } else {
            mad
        };
        let worst_scroll_inlier = if any_scroll_band {
            worst_scroll_inlier
        } else {
            inlier
        };

        let mut kept_err = 0.0_f32;
        let mut kept_w = 0.0_f32;
        let mut kept_inl = 0usize;
        let mut kept_samples = 0usize;
        let mut kept_grad = 0u64;
        for (idx, &band) in order.iter().enumerate() {
            if idx >= 6 && trimmable(band) {
                continue;
            }
            kept_err += band_weighted_err[band];
            kept_w += band_weight_sum[band];
            kept_inl += band_inliers[band];
            kept_samples += band_samples[band];
            kept_grad += band_grad[band];
        }
        let t_mad = if kept_w > 0.0 { kept_err / kept_w } else { mad };
        let t_inlier = if kept_samples > 0 {
            kept_inl as f32 / kept_samples as f32
        } else {
            inlier
        };
        let t_grad = if total_grad > 0 {
            kept_grad as f32 / total_grad as f32
        } else {
            0.0
        };
        (
            tx_mad,
            tx_inlier,
            t_mad,
            t_inlier,
            t_grad,
            worst_scroll_mad,
            worst_scroll_inlier,
        )
    } else {
        (mad, inlier, mad, inlier, 1.0, mad, inlier)
    };

    Some(FineScore {
        mad,
        inlier,
        textured_mad,
        textured_inlier,
        trimmed_mad,
        trimmed_inlier,
        trimmed_grad_share,
        textured_rows,
        vert_textured_rows,
        worst_scrolling_band_mad,
        worst_scrolling_band_inlier,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use seepui_core::Rect;

    /// Generates a rich non-repeating document image simulating crisp text lines & cards.
    fn make_document(width: u32, height: u32) -> RgbaImage {
        let mut pixels = vec![245u8; (width * height * 4) as usize];
        for y in 0..height {
            let line_idx = y / 18;
            let in_line = y % 18;
            for x in 0..width {
                let off = ((y * width + x) * 4) as usize;
                let mut r = 248u8;
                let mut g = 249u8;
                let mut b = 252u8;
                // Distinct per-line horizontal glyph dashes & colored badges so every row band is unique.
                if (3..12).contains(&in_line) && x >= 16 && x + 24 < width {
                    let hash = (line_idx.wrapping_mul(2654435761) ^ (x / 7).wrapping_mul(2246822519))
                        .rotate_left((in_line % 13) as u32);
                    if (hash & 3) == 0 {
                        r = ((line_idx * 37 + x * 5) % 180) as u8;
                        g = ((line_idx * 71 + 40) % 180) as u8;
                        b = ((line_idx * 113 + 80) % 200) as u8;
                    }
                }
                // Alternating subtle divider lines.
                if in_line == 17 {
                    r = 210;
                    g = 215;
                    b = 225;
                }
                pixels[off] = r;
                pixels[off + 1] = g;
                pixels[off + 2] = b;
                pixels[off + 3] = 255;
            }
        }
        RgbaImage::from_raw(width, height, pixels).unwrap()
    }

    fn slice_viewport(doc: &RgbaImage, y: u32, h: u32) -> RgbaImage {
        doc.crop(Rect::new(0.0, y as f32, doc.width() as f32, h as f32))
            .unwrap()
    }

    fn with_sticky_bars(frame: &RgbaImage, top_h: u32, bot_h: u32) -> RgbaImage {
        let mut out = frame.clone_sdr();
        let w = out.width();
        let h = out.height();
        let bytes = out.as_bytes_mut();
        for y in 0..top_h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                let stripe = if (x / 8 + y / 4) % 2 == 0 { 42 } else { 96 };
                bytes[off] = stripe;
                bytes[off + 1] = stripe + 20;
                bytes[off + 2] = 150;
                bytes[off + 3] = 255;
            }
        }
        for y in h.saturating_sub(bot_h)..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                let stripe = if (x / 10 + y / 4) % 2 == 0 { 60 } else { 120 };
                bytes[off] = 140;
                bytes[off + 1] = stripe;
                bytes[off + 2] = stripe + 10;
                bytes[off + 3] = 255;
            }
        }
        out
    }

    #[test]
    fn stitches_downward_scroll_accurately() {
        let doc = make_document(320, 900);
        let mut stitcher = ScrollStitcher::new(ScrollStitchConfig::default());
        for y in [0u32, 90, 180, 270, 360, 450, 540, 600] {
            let frame = slice_viewport(&doc, y, 300);
            let outcome = stitcher.push_frame(&frame).unwrap();
            assert_ne!(outcome, ScrollStitchOutcome::LowMatch, "failed at y={y}");
        }
        let stitched = stitcher.finish().unwrap();
        assert_eq!(stitched.width(), 320);
        assert_eq!(stitched.height(), 900);
        assert_eq!(stitched.as_bytes(), doc.as_bytes());
    }

    #[test]
    fn stitches_upward_scroll_accurately() {
        let doc = make_document(320, 900);
        let mut stitcher = ScrollStitcher::new(ScrollStitchConfig::default());
        // Start at the bottom (y=600) and scroll purely UPWARD to y=0!
        for y in [600u32, 510, 420, 330, 240, 150, 60, 0] {
            let frame = slice_viewport(&doc, y, 300);
            let outcome = stitcher.push_frame(&frame).unwrap();
            assert_ne!(outcome, ScrollStitchOutcome::LowMatch, "failed at y={y}");
        }
        let stitched = stitcher.finish().unwrap();
        assert_eq!(stitched.width(), 320);
        assert_eq!(stitched.height(), 900);
        assert_eq!(stitched.as_bytes(), doc.as_bytes());
    }

    #[test]
    fn stitches_bidirectional_down_then_up_past_origin_without_duplication() {
        let doc = make_document(320, 1000);
        let mut stitcher = ScrollStitcher::new(ScrollStitchConfig::default());
        // Start in the middle (y=300), scroll down to 600, then scroll all the way UP past 300 to 0!
        let path = [
            300u32, 400, 500, 600, // down
            520, 440, 360, 300, // revisit already-stitched span (must NOT duplicate!)
            210, 120, 30, 0, // prepend above starting point!
        ];
        for y in path {
            let frame = slice_viewport(&doc, y, 300);
            let outcome = stitcher.push_frame(&frame).unwrap();
            assert_ne!(outcome, ScrollStitchOutcome::LowMatch, "failed at y={y}");
        }
        let stitched = stitcher.finish().unwrap();
        assert_eq!(stitched.width(), 320);
        assert_eq!(stitched.height(), 900);
        let expected = slice_viewport(&doc, 0, 900);
        assert_eq!(stitched.as_bytes(), expected.as_bytes());
    }

    #[test]
    fn stitches_bidirectional_up_then_down_with_rubber_band_bounce() {
        let doc = make_document(320, 960);
        let mut stitcher = ScrollStitcher::new(ScrollStitchConfig::default());
        // Start at 300, scroll UP to 0, bounce slightly down/up, then scroll DOWN to 660.
        let path = [
            300u32, 200, 100, 0, // up
            20, 0, // rubber-band bounce
            120, 240, 360, 480, 600, 660, // down past start
        ];
        for y in path {
            let frame = slice_viewport(&doc, y, 300);
            let outcome = stitcher.push_frame(&frame).unwrap();
            assert_ne!(outcome, ScrollStitchOutcome::LowMatch, "failed at y={y}");
        }
        let stitched = stitcher.finish().unwrap();
        assert_eq!(stitched.width(), 320);
        assert_eq!(stitched.height(), 960);
        assert_eq!(stitched.as_bytes(), doc.as_bytes());
    }

    #[test]
    fn detects_sticky_header_and_footer_and_preserves_single_copy() {
        let doc = make_document(360, 1200);
        let mut stitcher = ScrollStitcher::new(ScrollStitchConfig::default());
        for y in [0u32, 60, 120, 180, 240, 300, 360, 420, 480, 540, 600] {
            let raw = slice_viewport(&doc, y, 320);
            let frame = with_sticky_bars(&raw, 40, 36);
            let outcome = stitcher.push_frame(&frame).unwrap();
            assert_ne!(outcome, ScrollStitchOutcome::LowMatch, "failed at y={y}");
        }
        let (fixed_top, fixed_bottom) = stitcher.fixed_margins();
        assert!(fixed_top >= 36 && fixed_top <= 48, "fixed_top={fixed_top}");
        assert!(
            fixed_bottom >= 32 && fixed_bottom <= 44,
            "fixed_bottom={fixed_bottom}"
        );
        let stitched = stitcher.finish().unwrap();
        assert_eq!(stitched.width(), 360);
        // Total height should be ~ 600 + 320 = 920 (sticky bars included once, not repeated per frame).
        assert!(
            (910..=930).contains(&stitched.height()),
            "unexpected height {}",
            stitched.height()
        );
    }

    #[test]
    fn build_preview_thumbnail_is_bounded_and_non_empty() {
        let doc = make_document(400, 1200);
        let mut stitcher = ScrollStitcher::new(ScrollStitchConfig::default());
        for y in [0u32, 120, 240, 360, 480, 600] {
            let frame = slice_viewport(&doc, y, 300);
            stitcher.push_frame(&frame).unwrap();
        }
        let thumb = stitcher.build_preview_thumbnail(200).unwrap();
        assert_eq!(thumb.width(), 200);
        assert!(thumb.height() > 200 && thumb.height() <= 2048);
    }

    #[test]
    fn encode_png_streaming_matches_to_image_pixel_for_pixel() {
        let doc = make_document(360, 1200);
        let mut stitcher = ScrollStitcher::new(ScrollStitchConfig::default());
        for y in [0u32, 60, 120, 180, 240, 300, 360, 420, 480, 540, 600] {
            let raw = slice_viewport(&doc, y, 320);
            let frame = with_sticky_bars(&raw, 40, 36);
            stitcher.push_frame_owned(frame).unwrap();
        }
        let ((sw, sh), streamed_png) = stitcher.encode_png_streaming().unwrap().unwrap();
        let assembled = stitcher.take_image().unwrap();
        assert_eq!((sw, sh), (assembled.width(), assembled.height()));
        let decoded = RgbaImage::decode_png(&streamed_png).unwrap();
        assert_eq!(decoded, assembled);
    }
}
