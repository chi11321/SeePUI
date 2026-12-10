//! Pure-Rust cross-platform visual sub-region / webpage block smart selector.
//!
//! Works identically on **macOS, Windows, and Linux** with **zero OS permissions** by analyzing
//! crisp orthogonal contrast boundaries directly in the frozen screenshot pixels inside the
//! hovered window rectangle. Detects webpage cards, images, buttons, inputs, code blocks,
//! sidebars, navbars, and nested UI panels in `< 1ms` and returns an `[innermost .. outer]`
//! hierarchy chain ready for `Tab`-key level stepping.

use seepui_core::{Point, Rect, RgbaImage};

use crate::backend::ElementTarget;

/// Minimum RGB L1 pixel contrast (`|dR| + |dG| + |dB|`, range `0..=765`) to trigger a boundary ray.
/// Tuned to catch subtle modern UI borders (e.g. `#e5e7eb` on `#ffffff` has L1 diff = 78; `#f1f5f9` = 42).
const EDGE_TRIGGER_L1: i32 = 24;
/// Minimum RGB L1 contrast while tracing along a continuous boundary edge.
const EDGE_TRACE_L1: i32 = 16;
/// Maximum candidate edges kept per cardinal direction.
const MAX_EDGES_PER_DIR: usize = 8;

#[derive(Debug, Clone, Copy)]
struct EdgeSeg {
    pos: i32,
    span_start: i32,
    span_end: i32,
}

#[derive(Debug, Clone, Copy)]
struct ScoredBox {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    score: f32,
}

impl ScoredBox {
    fn width(self) -> i32 {
        (self.x1 - self.x0).max(0)
    }

    fn height(self) -> i32 {
        (self.y1 - self.y0).max(0)
    }

    fn area(self) -> f64 {
        f64::from(self.width()) * f64::from(self.height())
    }

    fn to_rect(self) -> Rect {
        Rect::new(
            self.x0 as f32,
            self.y0 as f32,
            self.width() as f32,
            self.height() as f32,
        )
    }
}

/// Detects nested rectangular visual UI / webpage blocks enclosing `cursor_img` strictly inside
/// `window_bounds_img` (both in monitor image pixel coordinates).
///
/// Returns `[innermost .. outer]` candidate containers sorted by ascending area, excluding
/// microscopic noise and boxes nearly identical to `window_bounds_img`.
pub fn detect_visual_element_chain(
    image: &RgbaImage,
    window_bounds_img: Rect,
    cursor_img: Point,
) -> Vec<ElementTarget> {
    let img_w = image.width() as i32;
    let img_h = image.height() as i32;
    if img_w < 32 || img_h < 32 {
        return Vec::new();
    }

    let win_x0 = (window_bounds_img.x.floor() as i32).clamp(0, img_w - 1);
    let win_y0 = (window_bounds_img.y.floor() as i32).clamp(0, img_h - 1);
    let win_x1 = (window_bounds_img.right().ceil() as i32).clamp(win_x0 + 1, img_w - 1);
    let win_y1 = (window_bounds_img.bottom().ceil() as i32).clamp(win_y0 + 1, img_h - 1);

    let win_w = win_x1 - win_x0;
    let win_h = win_y1 - win_y0;
    if win_w < 48 || win_h < 48 {
        return Vec::new();
    }

    let cx = (cursor_img.x.round() as i32).clamp(win_x0 + 2, win_x1 - 2);
    let cy = (cursor_img.y.round() as i32).clamp(win_y0 + 2, win_y1 - 2);

    // Use stride 2 on high-DPI / Retina images so ray scanning stays < 0.5ms.
    let step: i32 = if img_w >= 1800 || img_h >= 1200 { 2 } else { 1 };
    let min_w = 80 * step;
    let min_h = 44 * step;
    let min_area = 6400.0 * f64::from(step * step);
    let max_gap = 4 * step;

    let bytes = image.as_bytes();
    let stride = (img_w as usize) * 4;

    let top_edges = scan_horizontal_edges(
        bytes, stride, img_w, img_h, win_x0, win_x1, cx, cy, win_y0, -step, min_w, max_gap,
    );
    let bot_edges = scan_horizontal_edges(
        bytes, stride, img_w, img_h, win_x0, win_x1, cx, cy, win_y1, step, min_w, max_gap,
    );
    let left_edges = scan_vertical_edges(
        bytes, stride, img_w, img_h, win_y0, win_y1, cx, cy, win_x0, -step, min_h, max_gap,
    );
    let right_edges = scan_vertical_edges(
        bytes, stride, img_w, img_h, win_y0, win_y1, cx, cy, win_x1, step, min_h, max_gap,
    );

    if top_edges.is_empty()
        && bot_edges.is_empty()
        && left_edges.is_empty()
        && right_edges.is_empty()
    {
        return Vec::new();
    }

    // Build deduplicated candidate raw boxes from:
    // 1. Matched horizontal edge pairs (top + bottom) using their own endpoints or snapped left/right edges.
    // 2. Matched vertical edge pairs (left + right) using their own endpoints or snapped top/bottom edges.
    // 3. Window-anchored edge regions (full-width navbars/footers/headers or full-height sidebars).
    let mut raw_boxes: Vec<(i32, i32, i32, i32)> = Vec::with_capacity(96);

    for t in &top_edges {
        for b in &bot_edges {
            if b.pos - t.pos < min_h {
                continue;
            }
            let x0 = t.span_start.max(b.span_start);
            let x1 = t.span_end.min(b.span_end);
            if x1 - x0 >= min_w && cx > x0 && cx < x1 {
                let snapped_x0 = snap_to_edges(x0, &left_edges, 10 * step).unwrap_or(x0);
                let snapped_x1 = snap_to_edges(x1, &right_edges, 10 * step).unwrap_or(x1);
                raw_boxes.push((snapped_x0, t.pos, snapped_x1, b.pos));
            }
            for l in left_edges.iter().take(4) {
                for r in right_edges.iter().take(4) {
                    if r.pos - l.pos >= min_w
                        && l.pos >= t.span_start - 12 * step
                        && r.pos <= t.span_end + 12 * step
                        && l.pos >= b.span_start - 12 * step
                        && r.pos <= b.span_end + 12 * step
                    {
                        raw_boxes.push((l.pos, t.pos, r.pos, b.pos));
                    }
                }
            }
        }
    }

    for l in &left_edges {
        for r in &right_edges {
            if r.pos - l.pos < min_w {
                continue;
            }
            let y0 = l.span_start.max(r.span_start);
            let y1 = l.span_end.min(r.span_end);
            if y1 - y0 >= min_h && cy > y0 && cy < y1 {
                let snapped_y0 = snap_to_edges(y0, &top_edges, 10 * step).unwrap_or(y0);
                let snapped_y1 = snap_to_edges(y1, &bot_edges, 10 * step).unwrap_or(y1);
                raw_boxes.push((l.pos, snapped_y0, r.pos, snapped_y1));
            }
        }
    }

    // Window-anchored layout sections (top header/navbar, bottom footer, left/right sidebars).
    for b in bot_edges.iter().take(3) {
        if b.pos - win_y0 >= min_h && b.span_end - b.span_start >= (win_w * 3) / 5 {
            raw_boxes.push((win_x0, win_y0, win_x1, b.pos));
        }
    }
    for t in top_edges.iter().take(3) {
        if win_y1 - t.pos >= min_h && t.span_end - t.span_start >= (win_w * 3) / 5 {
            raw_boxes.push((win_x0, t.pos, win_x1, win_y1));
        }
    }
    for r in right_edges.iter().take(3) {
        if r.pos - win_x0 >= min_w && r.span_end - r.span_start >= (win_h * 3) / 5 {
            raw_boxes.push((win_x0, win_y0, r.pos, win_y1));
        }
    }
    for l in left_edges.iter().take(3) {
        if win_x1 - l.pos >= min_w && l.span_end - l.span_start >= (win_h * 3) / 5 {
            raw_boxes.push((l.pos, win_y0, win_x1, win_y1));
        }
    }

    // Score every unique candidate box by 4-side edge coherence + corner-reach validation.
    let win_area = f64::from(win_w) * f64::from(win_h);
    let mut scored: Vec<ScoredBox> = Vec::with_capacity(raw_boxes.len());

    for (raw_x0, raw_y0, raw_x1, raw_y1) in raw_boxes {
        let x0 = raw_x0.clamp(win_x0, win_x1);
        let y0 = raw_y0.clamp(win_y0, win_y1);
        let x1 = raw_x1.clamp(x0, win_x1);
        let y1 = raw_y1.clamp(y0, win_y1);

        let bw = x1 - x0;
        let bh = y1 - y0;
        if bw < min_w || bh < min_h {
            continue;
        }
        if cx < x0 || cx > x1 || cy < y0 || cy > y1 {
            continue;
        }
        // Skip tiny icons/badges and boxes nearly identical to the whole window.
        let area = f64::from(bw) * f64::from(bh);
        if area < min_area {
            continue;
        }
        if area >= win_area * 0.94 {
            continue;
        }
        if (x0 - win_x0).abs() <= 6 * step
            && (y0 - win_y0).abs() <= 6 * step
            && (win_x1 - x1).abs() <= 6 * step
            && (win_y1 - y1).abs() <= 6 * step
        {
            continue;
        }
        // Deduplicate near-identical candidates before scoring.
        let dup_tol = 12 * step;
        if scored.iter().any(|s| {
            (s.x0 - x0).abs() <= dup_tol
                && (s.y0 - y0).abs() <= dup_tol
                && (s.x1 - x1).abs() <= dup_tol
                && (s.y1 - y1).abs() <= dup_tol
        }) {
            continue;
        }

        let Some(score) = score_box_coherence(
            bytes, stride, img_w, img_h, win_x0, win_y0, win_x1, win_y1, x0, y0, x1, y1, step,
        ) else {
            continue;
        };
        scored.push(ScoredBox {
            x0,
            y0,
            x1,
            y1,
            score,
        });
    }

    if scored.is_empty() {
        return Vec::new();
    }

    // Sort innermost (smallest area) to outermost, preferring higher coherence on ties.
    scored.sort_by(|a, b| {
        a.area()
            .total_cmp(&b.area())
            .then_with(|| b.score.total_cmp(&a.score))
    });

    // Build a clean distinct hierarchy chain (each parent level >= 1.22x larger in area) for Tab cycling.
    let mut chain: Vec<ElementTarget> = Vec::with_capacity(5);
    let mut last_area = 0.0_f64;

    for cand in scored {
        let a = cand.area();
        if last_area > 0.0 && a < last_area * 1.22 {
            continue;
        }
        let rect = cand.to_rect();
        let label = classify_visual_block(rect, window_bounds_img);
        chain.push(ElementTarget {
            bounds: rect,
            label,
        });
        last_area = a;
        if chain.len() >= 5 {
            break;
        }
    }

    chain
}

fn classify_visual_block(rect: Rect, win: Rect) -> String {
    let w_ratio = rect.width / win.width.max(1.0);
    let h_ratio = rect.height / win.height.max(1.0);
    if w_ratio >= 0.72 && h_ratio <= 0.22 {
        "栏块".into()
    } else if h_ratio >= 0.65 && w_ratio <= 0.38 {
        "侧栏".into()
    } else if rect.width <= 320.0 && rect.height <= 120.0 {
        "控件".into()
    } else {
        "区块".into()
    }
}

fn snap_to_edges(coord: i32, edges: &[EdgeSeg], tol: i32) -> Option<i32> {
    edges
        .iter()
        .min_by_key(|e| (e.pos - coord).abs())
        .and_then(|e| ((e.pos - coord).abs() <= tol).then_some(e.pos))
}

#[inline]
fn rgb_l1(bytes: &[u8], stride: usize, x1: i32, y1: i32, x2: i32, y2: i32) -> i32 {
    let i1 = (y1 as usize) * stride + (x1 as usize) * 4;
    let i2 = (y2 as usize) * stride + (x2 as usize) * 4;
    let dr = (bytes[i1] as i32 - bytes[i2] as i32).abs();
    let dg = (bytes[i1 + 1] as i32 - bytes[i2 + 1] as i32).abs();
    let db = (bytes[i1 + 2] as i32 - bytes[i2 + 2] as i32).abs();
    dr + dg + db
}

#[inline]
fn v_edge_strength(bytes: &[u8], stride: usize, img_h: i32, x: i32, y: i32) -> i32 {
    let ym1 = (y - 1).max(0);
    let yp1 = (y + 1).min(img_h - 1);
    let d1 = rgb_l1(bytes, stride, x, y, x, ym1);
    let d2 = rgb_l1(bytes, stride, x, yp1, x, ym1);
    d1.max(d2)
}

#[inline]
fn h_edge_strength(bytes: &[u8], stride: usize, img_w: i32, x: i32, y: i32) -> i32 {
    let xm1 = (x - 1).max(0);
    let xp1 = (x + 1).min(img_w - 1);
    let d1 = rgb_l1(bytes, stride, x, y, xm1, y);
    let d2 = rgb_l1(bytes, stride, xp1, y, xm1, y);
    d1.max(d2)
}

#[allow(clippy::too_many_arguments)]
fn scan_horizontal_edges(
    bytes: &[u8],
    stride: usize,
    img_w: i32,
    img_h: i32,
    win_x0: i32,
    win_x1: i32,
    cx: i32,
    cy: i32,
    limit_y: i32,
    dy: i32,
    min_w: i32,
    max_gap: i32,
) -> Vec<EdgeSeg> {
    let mut out = Vec::with_capacity(MAX_EDGES_PER_DIR);
    let step = dy.abs().max(1);
    let mut y = cy + dy * 2;
    let probe_offsets = [0, -6 * step, 6 * step];

    while (dy < 0 && y > limit_y + 1) || (dy > 0 && y < limit_y - 1) {
        let mut seed_x: Option<i32> = None;
        for off in probe_offsets {
            let px = (cx + off).clamp(win_x0 + 1, win_x1 - 1);
            if v_edge_strength(bytes, stride, img_h, px, y) >= EDGE_TRIGGER_L1 {
                seed_x = Some(px);
                break;
            }
        }

        if let Some(sx) = seed_x {
            let mut left = sx;
            let mut gap = 0;
            let mut x = sx - step;
            while x >= win_x0 {
                if v_edge_strength(bytes, stride, img_h, x, y) >= EDGE_TRACE_L1
                    || (y > 1 && v_edge_strength(bytes, stride, img_h, x, y - 1) >= EDGE_TRACE_L1)
                    || (y + 1 < img_h
                        && v_edge_strength(bytes, stride, img_h, x, y + 1) >= EDGE_TRACE_L1)
                {
                    left = x;
                    gap = 0;
                } else {
                    gap += step;
                    if gap > max_gap {
                        break;
                    }
                }
                x -= step;
            }

            let mut right = sx;
            gap = 0;
            x = sx + step;
            while x <= win_x1.min(img_w - 1) {
                if v_edge_strength(bytes, stride, img_h, x, y) >= EDGE_TRACE_L1
                    || (y > 1 && v_edge_strength(bytes, stride, img_h, x, y - 1) >= EDGE_TRACE_L1)
                    || (y + 1 < img_h
                        && v_edge_strength(bytes, stride, img_h, x, y + 1) >= EDGE_TRACE_L1)
                {
                    right = x;
                    gap = 0;
                } else {
                    gap += step;
                    if gap > max_gap {
                        break;
                    }
                }
                x += step;
            }

            if right - left >= min_w && cx >= left - max_gap && cx <= right + max_gap {
                out.push(EdgeSeg {
                    pos: y,
                    span_start: left,
                    span_end: right,
                });
                if out.len() >= MAX_EDGES_PER_DIR {
                    break;
                }
                // Skip past thick borders/shadows so the same edge isn't recorded twice.
                y += dy * 4;
                continue;
            }
        }
        y += dy;
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn scan_vertical_edges(
    bytes: &[u8],
    stride: usize,
    img_w: i32,
    img_h: i32,
    win_y0: i32,
    win_y1: i32,
    cx: i32,
    cy: i32,
    limit_x: i32,
    dx: i32,
    min_h: i32,
    max_gap: i32,
) -> Vec<EdgeSeg> {
    let mut out = Vec::with_capacity(MAX_EDGES_PER_DIR);
    let step = dx.abs().max(1);
    let mut x = cx + dx * 2;
    let probe_offsets = [0, -6 * step, 6 * step];

    while (dx < 0 && x > limit_x + 1) || (dx > 0 && x < limit_x - 1) {
        let mut seed_y: Option<i32> = None;
        for off in probe_offsets {
            let py = (cy + off).clamp(win_y0 + 1, win_y1 - 1);
            if h_edge_strength(bytes, stride, img_w, x, py) >= EDGE_TRIGGER_L1 {
                seed_y = Some(py);
                break;
            }
        }

        if let Some(sy) = seed_y {
            let mut top = sy;
            let mut gap = 0;
            let mut y = sy - step;
            while y >= win_y0 {
                if h_edge_strength(bytes, stride, img_w, x, y) >= EDGE_TRACE_L1
                    || (x > 1 && h_edge_strength(bytes, stride, img_w, x - 1, y) >= EDGE_TRACE_L1)
                    || (x + 1 < img_w
                        && h_edge_strength(bytes, stride, img_w, x + 1, y) >= EDGE_TRACE_L1)
                {
                    top = y;
                    gap = 0;
                } else {
                    gap += step;
                    if gap > max_gap {
                        break;
                    }
                }
                y -= step;
            }

            let mut bot = sy;
            gap = 0;
            y = sy + step;
            while y <= win_y1.min(img_h - 1) {
                if h_edge_strength(bytes, stride, img_w, x, y) >= EDGE_TRACE_L1
                    || (x > 1 && h_edge_strength(bytes, stride, img_w, x - 1, y) >= EDGE_TRACE_L1)
                    || (x + 1 < img_w
                        && h_edge_strength(bytes, stride, img_w, x + 1, y) >= EDGE_TRACE_L1)
                {
                    bot = y;
                    gap = 0;
                } else {
                    gap += step;
                    if gap > max_gap {
                        break;
                    }
                }
                y += step;
            }

            if bot - top >= min_h && cy >= top - max_gap && cy <= bot + max_gap {
                out.push(EdgeSeg {
                    pos: x,
                    span_start: top,
                    span_end: bot,
                });
                if out.len() >= MAX_EDGES_PER_DIR {
                    break;
                }
                x += dx * 4;
                continue;
            }
        }
        x += dx;
    }

    out
}

/// Evaluates 4-side boundary edge coherence AND corner-reach continuity for `(x0, y0)..(x1, y1)`
/// (with corner inset to tolerate CSS `border-radius`). Returns `Some(avg_score)` when all 4 sides
/// clearly delineate a complete rectangular container without phantom overhang.
#[allow(clippy::too_many_arguments)]
fn score_box_coherence(
    bytes: &[u8],
    stride: usize,
    img_w: i32,
    img_h: i32,
    win_x0: i32,
    win_y0: i32,
    win_x1: i32,
    win_y1: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    step: i32,
) -> Option<f32> {
    const SAMPLES: i32 = 18;
    let bw = x1 - x0;
    let bh = y1 - y0;
    let inset_x = (bw / 8).clamp(2, 12 * step);
    let inset_y = (bh / 8).clamp(2, 12 * step);
    let win_tol = 3 * step;

    let top_score = if (y0 - win_y0).abs() <= win_tol {
        0.90
    } else {
        sample_horizontal_coherence(
            bytes,
            stride,
            img_h,
            y0,
            x0 + inset_x,
            x1 - inset_x,
            SAMPLES,
            step,
        )?
    };

    let bot_score = if (win_y1 - y1).abs() <= win_tol {
        0.90
    } else {
        sample_horizontal_coherence(
            bytes,
            stride,
            img_h,
            y1,
            x0 + inset_x,
            x1 - inset_x,
            SAMPLES,
            step,
        )?
    };

    let left_score = if (x0 - win_x0).abs() <= win_tol {
        0.90
    } else {
        sample_vertical_coherence(
            bytes,
            stride,
            img_w,
            x0,
            y0 + inset_y,
            y1 - inset_y,
            SAMPLES,
            step,
        )?
    };

    let right_score = if (win_x1 - x1).abs() <= win_tol {
        0.90
    } else {
        sample_vertical_coherence(
            bytes,
            stride,
            img_w,
            x1,
            y0 + inset_y,
            y1 - inset_y,
            SAMPLES,
            step,
        )?
    };

    let avg = (top_score + bot_score + left_score + right_score) * 0.25;
    (avg >= 0.78).then_some(avg)
}

#[allow(clippy::too_many_arguments)]
fn sample_horizontal_coherence(
    bytes: &[u8],
    stride: usize,
    img_h: i32,
    y: i32,
    x_start: i32,
    x_end: i32,
    samples: i32,
    step: i32,
) -> Option<f32> {
    if x_end <= x_start || samples < 6 {
        return None;
    }
    let span = x_end - x_start;
    let mut hits = 0i32;
    let mut start_hits = 0i32;
    let mut end_hits = 0i32;
    for i in 0..samples {
        let x = x_start + (span * i) / (samples - 1).max(1);
        let strong = (-step..=step).any(|dy| {
            let yy = (y + dy).clamp(1, img_h - 2);
            v_edge_strength(bytes, stride, img_h, x, yy) >= EDGE_TRACE_L1
        });
        if strong {
            hits += 1;
            if i < 3 {
                start_hits += 1;
            }
            if i >= samples - 3 {
                end_hits += 1;
            }
        }
    }
    // Both ends of the side (just past corner insets) must actually reach the corners.
    if start_hits < 2 || end_hits < 2 {
        return None;
    }
    let ratio = hits as f32 / samples as f32;
    (ratio >= 0.68).then_some(ratio)
}

#[allow(clippy::too_many_arguments)]
fn sample_vertical_coherence(
    bytes: &[u8],
    stride: usize,
    img_w: i32,
    x: i32,
    y_start: i32,
    y_end: i32,
    samples: i32,
    step: i32,
) -> Option<f32> {
    if y_end <= y_start || samples < 6 {
        return None;
    }
    let span = y_end - y_start;
    let mut hits = 0i32;
    let mut start_hits = 0i32;
    let mut end_hits = 0i32;
    for i in 0..samples {
        let y = y_start + (span * i) / (samples - 1).max(1);
        let strong = (-step..=step).any(|dx| {
            let xx = (x + dx).clamp(1, img_w - 2);
            h_edge_strength(bytes, stride, img_w, xx, y) >= EDGE_TRACE_L1
        });
        if strong {
            hits += 1;
            if i < 3 {
                start_hits += 1;
            }
            if i >= samples - 3 {
                end_hits += 1;
            }
        }
    }
    if start_hits < 2 || end_hits < 2 {
        return None;
    }
    let ratio = hits as f32 / samples as f32;
    (ratio >= 0.68).then_some(ratio)
}

#[cfg(test)]
mod tests {
    use seepui_core::RgbaColor;

    use super::*;

    fn fill_rect(img: &mut RgbaImage, r: Rect, color: RgbaColor) {
        let x0 = (r.x.max(0.0) as u32).min(img.width());
        let y0 = (r.y.max(0.0) as u32).min(img.height());
        let x1 = (r.right().max(0.0) as u32).min(img.width());
        let y1 = (r.bottom().max(0.0) as u32).min(img.height());
        for y in y0..y1 {
            for x in x0..x1 {
                img.set_pixel(x, y, color);
            }
        }
    }

    fn stroke_rect(img: &mut RgbaImage, r: Rect, color: RgbaColor) {
        let x0 = (r.x.max(0.0) as u32).min(img.width() - 1);
        let y0 = (r.y.max(0.0) as u32).min(img.height() - 1);
        let x1 = (r.right().max(0.0) as u32).min(img.width() - 1);
        let y1 = (r.bottom().max(0.0) as u32).min(img.height() - 1);
        for x in x0..=x1 {
            img.set_pixel(x, y0, color);
            img.set_pixel(x, y1, color);
        }
        for y in y0..=y1 {
            img.set_pixel(x0, y, color);
            img.set_pixel(x1, y, color);
        }
    }

    #[test]
    fn detects_nested_webpage_card_and_button_cross_platform() {
        // Simulate a 1200x800 browser webpage with a card (100,100,420,260) containing a button (140,260,140,48).
        let mut img = RgbaImage::filled(1200, 800, RgbaColor::rgb(248, 250, 252));
        let card = Rect::new(100.0, 100.0, 420.0, 260.0);
        let button = Rect::new(140.0, 260.0, 140.0, 48.0);
        fill_rect(&mut img, card, RgbaColor::rgb(255, 255, 255));
        stroke_rect(&mut img, card, RgbaColor::rgb(226, 232, 240));
        fill_rect(&mut img, button, RgbaColor::rgb(59, 130, 246));

        let win = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let chain = detect_visual_element_chain(&img, win, Point::new(200.0, 284.0));

        assert!(
            chain.len() >= 2,
            "expected [button, card] hierarchy, got {chain:?}"
        );
        // Innermost should match the blue button within 3px.
        let inner = chain[0].bounds;
        assert!((inner.x - 140.0).abs() <= 3.0 && (inner.y - 260.0).abs() <= 3.0);
        assert!((inner.width - 140.0).abs() <= 4.0 && (inner.height - 48.0).abs() <= 4.0);
        // Outer should match the white card within 3px.
        let outer = chain[1].bounds;
        assert!((outer.x - 100.0).abs() <= 3.0 && (outer.y - 100.0).abs() <= 3.0);
        assert!((outer.width - 420.0).abs() <= 4.0 && (outer.height - 260.0).abs() <= 4.0);
    }

    #[test]
    fn ignores_tiny_icon_and_snaps_to_parent_card() {
        let mut img = RgbaImage::filled(1200, 800, RgbaColor::rgb(248, 250, 252));
        let card = Rect::new(100.0, 100.0, 420.0, 260.0);
        let tiny_icon = Rect::new(140.0, 140.0, 28.0, 28.0);
        fill_rect(&mut img, card, RgbaColor::rgb(255, 255, 255));
        stroke_rect(&mut img, card, RgbaColor::rgb(226, 232, 240));
        fill_rect(&mut img, tiny_icon, RgbaColor::rgb(239, 68, 68));

        let win = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let chain = detect_visual_element_chain(&img, win, Point::new(154.0, 154.0));

        assert!(!chain.is_empty(), "expected enclosing card to be detected");
        let inner = chain[0].bounds;
        assert!(
            inner.width >= 300.0 && inner.height >= 200.0,
            "tiny 28x28 icon must be ignored in favor of parent card, got {inner:?}"
        );
    }

    #[test]
    fn blank_region_returns_empty_chain() {
        let img = RgbaImage::filled(800, 600, RgbaColor::rgb(255, 255, 255));
        let chain = detect_visual_element_chain(
            &img,
            Rect::new(0.0, 0.0, 800.0, 600.0),
            Point::new(400.0, 300.0),
        );
        assert!(chain.is_empty());
    }
}
