use seepui_core::{Point, Rect, RgbaColor, RgbaImage};

use crate::annotation::MosaicMode;

/// Applies a mosaic (block pixelation or box blur) filter in-place inside `region`.
pub fn apply_mosaic(image: &mut RgbaImage, region: Rect, block_size: u32, mode: MosaicMode) {
    let block = block_size.max(2);
    let bounds = Rect::new(0.0, 0.0, image.width() as f32, image.height() as f32);
    let rect = region.clamp_to(bounds);
    if rect.is_empty() {
        return;
    }

    let x0 = rect.x.floor() as u32;
    let y0 = rect.y.floor() as u32;
    let x1 = (rect.right().ceil() as u32).min(image.width());
    let y1 = (rect.bottom().ceil() as u32).min(image.height());
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    match mode {
        MosaicMode::Pixelate => {
            let mut by = y0;
            while by < y1 {
                let by_end = (by + block).min(y1);
                let mut bx = x0;
                while bx < x1 {
                    let bx_end = (bx + block).min(x1);
                    let avg = average_block(image, bx, by, bx_end, by_end);
                    for y in by..by_end {
                        for x in bx..bx_end {
                            image.set_pixel(x, y, avg);
                        }
                    }
                    bx = bx_end;
                }
                by = by_end;
            }
        }
        MosaicMode::Blur => {
            let radius = (block / 2).max(1) as i32;
            // Clone only the affected region rather than the entire full-screen screenshot.
            let sub_rect = Rect::new(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32);
            let Ok(snapshot) = image.crop(sub_rect) else {
                return;
            };
            let sw = snapshot.width() as i32;
            let sh = snapshot.height() as i32;
            for y in y0..y1 {
                let ly = (y - y0) as i32;
                let min_y = (ly - radius).max(0) as u32;
                let max_y = (ly + radius + 1).min(sh) as u32;
                for x in x0..x1 {
                    let lx = (x - x0) as i32;
                    let min_x = (lx - radius).max(0) as u32;
                    let max_x = (lx + radius + 1).min(sw) as u32;
                    let avg = average_block(&snapshot, min_x, min_y, max_x, max_y);
                    image.set_pixel(x, y, avg);
                }
            }
        }
    }
}

/// Applies a freehand grid-aligned mosaic brush along `points` in-place onto `image`.
///
/// Using a global `(block × block)` pixel grid guarantees overlapping strokes never shimmer or
/// misalign, and sampling from a single cell-aligned sub-region snapshot preserves clean mosaic
/// colors across intersections without cloning the full-screen image.
pub fn apply_mosaic_brush(
    image: &mut RgbaImage,
    points: &[Point],
    stroke_width: f32,
    block_size: u32,
    mode: MosaicMode,
) {
    let w = image.width();
    let h = image.height();
    if points.is_empty() || w == 0 || h == 0 {
        return;
    }

    let block = block_size.max(4);
    let radius = (stroke_width * 1.2).max(block as f32 * 0.65);

    let mut min_px = f32::INFINITY;
    let mut min_py = f32::INFINITY;
    let mut max_px = f32::NEG_INFINITY;
    let mut max_py = f32::NEG_INFINITY;
    for p in points {
        min_px = min_px.min(p.x);
        min_py = min_py.min(p.y);
        max_px = max_px.max(p.x);
        max_py = max_py.max(p.y);
    }

    let min_x = (min_px - radius).floor().max(0.0) as u32;
    let max_x = ((max_px + radius).ceil().max(0.0) as u32).min(w);
    let min_y = (min_py - radius).floor().max(0.0) as u32;
    let max_y = ((max_py + radius).ceil().max(0.0) as u32).min(h);
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    // Align the snapshot strictly to global `(block × block)` cell boundaries so every cell
    // average is 100% pixel-identical to sampling the full image while using only a tiny crop.
    let snap_x0 = (min_x / block) * block;
    let snap_y0 = (min_y / block) * block;
    let snap_x1 = (((max_x - 1) / block + 1) * block).min(w);
    let snap_y1 = (((max_y - 1) / block + 1) * block).min(h);
    let sub_rect = Rect::new(
        snap_x0 as f32,
        snap_y0 as f32,
        (snap_x1 - snap_x0) as f32,
        (snap_y1 - snap_y0) as f32,
    );
    let Ok(snapshot) = image.crop(sub_rect) else {
        return;
    };

    if points.len() == 1 {
        apply_mosaic_brush_segment_offset(
            image,
            &snapshot,
            snap_x0,
            snap_y0,
            points[0],
            points[0],
            stroke_width,
            block_size,
            mode,
        );
    } else {
        for seg in points.windows(2) {
            apply_mosaic_brush_segment_offset(
                image,
                &snapshot,
                snap_x0,
                snap_y0,
                seg[0],
                seg[1],
                stroke_width,
                block_size,
                mode,
            );
        }
    }
}

/// Incrementally paints one freehand mosaic brush segment `(a -> b)` onto `target`, sampling cell
/// averages from `source` so live interactive dragging renders real mosaic at 120Hz with zero lag.
pub fn apply_mosaic_brush_segment(
    target: &mut RgbaImage,
    source: &RgbaImage,
    a: Point,
    b: Point,
    stroke_width: f32,
    block_size: u32,
    mode: MosaicMode,
) {
    apply_mosaic_brush_segment_offset(target, source, 0, 0, a, b, stroke_width, block_size, mode);
}

#[allow(clippy::too_many_arguments)]
fn apply_mosaic_brush_segment_offset(
    target: &mut RgbaImage,
    source: &RgbaImage,
    src_origin_x: u32,
    src_origin_y: u32,
    a: Point,
    b: Point,
    stroke_width: f32,
    block_size: u32,
    _mode: MosaicMode,
) {
    let w = target
        .width()
        .min(src_origin_x.saturating_add(source.width()));
    let h = target
        .height()
        .min(src_origin_y.saturating_add(source.height()));
    if w == 0 || h == 0 {
        return;
    }
    let block = block_size.max(4);
    let radius = (stroke_width * 1.2).max(block as f32 * 0.65);

    let min_x = (a.x.min(b.x) - radius).floor().max(src_origin_x as f32) as u32;
    let max_x = ((a.x.max(b.x) + radius).ceil().max(0.0) as u32).min(w);
    let min_y = (a.y.min(b.y) - radius).floor().max(src_origin_y as f32) as u32;
    let max_y = ((a.y.max(b.y) + radius).ceil().max(0.0) as u32).min(h);
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let cell_x0 = min_x / block;
    let cell_x1 = (max_x - 1) / block;
    let cell_y0 = min_y / block;
    let cell_y1 = (max_y - 1) / block;

    for cy in cell_y0..=cell_y1 {
        let by = cy * block;
        let by_end = (by + block).min(h);
        if by < src_origin_y {
            continue;
        }
        let center_y = (by + by_end) as f32 * 0.5;
        for cx in cell_x0..=cell_x1 {
            let bx = cx * block;
            let bx_end = (bx + block).min(w);
            if bx < src_origin_x {
                continue;
            }
            let center_x = (bx + bx_end) as f32 * 0.5;
            if point_to_segment_dist(Point::new(center_x, center_y), a, b) <= radius {
                let avg = average_block(
                    source,
                    bx - src_origin_x,
                    by - src_origin_y,
                    bx_end - src_origin_x,
                    by_end - src_origin_y,
                );
                for y in by..by_end {
                    for x in bx..bx_end {
                        target.set_pixel(x, y, avg);
                    }
                }
            }
        }
    }
}

fn point_to_segment_dist(p: Point, a: Point, b: Point) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-6 {
        return p.distance_to(a);
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len2).clamp(0.0, 1.0);
    p.distance_to(Point::new(a.x + abx * t, a.y + aby * t))
}

fn average_block(image: &RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> RgbaColor {
    let mut r = 0u64;
    let mut g = 0u64;
    let mut b = 0u64;
    let mut a = 0u64;
    let mut count = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            if let Some(c) = image.get_pixel(x, y) {
                r += u64::from(c.r);
                g += u64::from(c.g);
                b += u64::from(c.b);
                a += u64::from(c.a);
                count += 1;
            }
        }
    }
    if count == 0 {
        return RgbaColor::TRANSPARENT;
    }
    RgbaColor::new(
        (r / count) as u8,
        (g / count) as u8,
        (b / count) as u8,
        (a / count) as u8,
    )
}
