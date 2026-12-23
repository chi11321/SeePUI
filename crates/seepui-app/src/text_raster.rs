use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use cpui::{App, Color, Context, Offscreen, Style, Theme, Ui};
use seepui_core::{Rect as CoreRect, RgbaColor, RgbaImage};
use seepui_editor::{Annotation, AnnotationShape};

const TEXT_LINE_HEIGHT_FACTOR: f32 = 1.32;

/// Tight alpha coverage mask rasterized from native system fonts via `cpui::Offscreen`.
#[derive(Clone)]
struct AlphaMask {
    width: u32,
    height: u32,
    alpha: Vec<u8>,
}

#[derive(Hash, PartialEq, Eq)]
struct WatermarkCacheKey {
    text: String,
    font_size_tenths: i32,
    angle_tenths: i32,
}

fn watermark_mask_cache() -> &'static Mutex<HashMap<WatermarkCacheKey, Arc<AlphaMask>>> {
    static CACHE: OnceLock<Mutex<HashMap<WatermarkCacheKey, Arc<AlphaMask>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Releases all cached rotated watermark glyph masks (called when a capture session ends so
/// large offscreen masks never stay resident in the background tray process).
pub fn clear_watermark_mask_cache() {
    if let Ok(mut guard) = watermark_mask_cache().lock() {
        guard.clear();
        guard.shrink_to_fit();
    }
}

struct TextRasterApp {
    lines: Vec<String>,
    font_size: f32,
}

impl App for TextRasterApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let line_h = (self.font_size * TEXT_LINE_HEIGHT_FACTOR).ceil();
        ui.container(Style::column().w_fill().h_fill().p(4))
            .text_color(Color::hex(0xffffff))
            .text_size(self.font_size)
            .children(|ui| {
                for line in &self.lines {
                    ui.container(Style::row().h(line_h).items_center())
                        .children(|ui| {
                            if line.is_empty() {
                                ui.text(" ");
                            } else {
                                ui.text(line.as_str());
                            }
                        });
                }
            });
    }
}

/// Rasterizes `text` using CPUI's native font engine into a tight alpha coverage mask.
fn rasterize_text_mask(text: &str, font_size: f32, trim_bounds: bool) -> Option<AlphaMask> {
    let trimmed_check = text.trim();
    if trimmed_check.is_empty() {
        return None;
    }
    let font_size = font_size.clamp(8.0, 240.0);
    let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let max_units: f32 = lines
        .iter()
        .map(|l| {
            l.chars()
                .map(|c| if c.is_ascii() { 0.72 } else { 1.15 })
                .sum::<f32>()
        })
        .fold(1.0_f32, f32::max);

    let w = (max_units * font_size + 36.0).ceil().clamp(32.0, 2048.0);
    let line_h = (font_size * TEXT_LINE_HEIGHT_FACTOR).ceil();
    let h = (lines.len().max(1) as f32 * line_h + 24.0)
        .ceil()
        .clamp(24.0, 1024.0);

    let mut target = Offscreen::new_transparent(w, h, 1.0).ok()?;
    let mut ctx = Context::new(Theme::dark());
    let mut app = TextRasterApp { lines, font_size };
    ctx.frame(&mut target, &mut app);
    let snap = target.snapshot();
    if snap.width == 0 || snap.height == 0 || snap.pixels.is_empty() {
        return None;
    }

    let sw = snap.width;
    let sh = snap.height;

    if !trim_bounds {
        let mut alpha = Vec::with_capacity((sw * sh) as usize);
        for &px in &snap.pixels {
            alpha.push(((px >> 24) & 0xff) as u8);
        }
        return Some(AlphaMask {
            width: sw,
            height: sh,
            alpha,
        });
    }

    let mut min_x = sw;
    let mut min_y = sh;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..sh {
        let row = (y * sw) as usize;
        for x in 0..sw {
            let a = ((snap.pixels[row + x as usize] >> 24) & 0xff) as u8;
            if a > 2 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return None;
    }

    let pad = 2u32;
    let cx0 = min_x.saturating_sub(pad);
    let cy0 = min_y.saturating_sub(pad);
    let cx1 = (max_x + 1 + pad).min(sw);
    let cy1 = (max_y + 1 + pad).min(sh);
    let cw = cx1 - cx0;
    let ch = cy1 - cy0;
    let mut alpha = Vec::with_capacity((cw * ch) as usize);
    for y in cy0..cy1 {
        let row = (y * sw) as usize;
        for x in cx0..cx1 {
            alpha.push(((snap.pixels[row + x as usize] >> 24) & 0xff) as u8);
        }
    }
    Some(AlphaMask {
        width: cw,
        height: ch,
        alpha,
    })
}

/// Bilinearly rotates an [`AlphaMask`] by `angle_deg` degrees clockwise.
fn rotate_mask(src: &AlphaMask, angle_deg: f32) -> AlphaMask {
    if angle_deg.abs() < 0.1 {
        return src.clone();
    }
    let rad = angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let sw = src.width as f32;
    let sh = src.height as f32;
    let dst_w = (sw * cos_a.abs() + sh * sin_a.abs()).ceil().max(1.0) as u32;
    let dst_h = (sw * sin_a.abs() + sh * cos_a.abs()).ceil().max(1.0) as u32;

    let scx = sw * 0.5;
    let scy = sh * 0.5;
    let dcx = dst_w as f32 * 0.5;
    let dcy = dst_h as f32 * 0.5;

    let sample = |ix: i32, iy: i32| -> f32 {
        if ix < 0 || iy < 0 || ix >= src.width as i32 || iy >= src.height as i32 {
            0.0
        } else {
            f32::from(src.alpha[iy as usize * src.width as usize + ix as usize])
        }
    };

    let mut out = vec![0u8; (dst_w * dst_h) as usize];
    for y in 0..dst_h {
        let dy = y as f32 + 0.5 - dcy;
        let row = (y * dst_w) as usize;
        for x in 0..dst_w {
            let dx = x as f32 + 0.5 - dcx;
            // Inverse rotation from destination back into source mask.
            let sx = dx * cos_a + dy * sin_a + scx - 0.5;
            let sy = -dx * sin_a + dy * cos_a + scy - 0.5;
            let ix = sx.floor() as i32;
            let iy = sy.floor() as i32;
            if ix < -1 || iy < -1 || ix > src.width as i32 || iy > src.height as i32 {
                continue;
            }
            let fx = sx - ix as f32;
            let fy = sy - iy as f32;
            let a00 = sample(ix, iy);
            let a10 = sample(ix + 1, iy);
            let a01 = sample(ix, iy + 1);
            let a11 = sample(ix + 1, iy + 1);
            let top = a00 + (a10 - a00) * fx;
            let bot = a01 + (a11 - a01) * fx;
            let val = top + (bot - top) * fy;
            if val > 0.5 {
                out[row + x as usize] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    AlphaMask {
        width: dst_w,
        height: dst_h,
        alpha: out,
    }
}

fn cached_watermark_mask(text: &str, font_size: f32, angle_deg: f32) -> Option<Arc<AlphaMask>> {
    let key = WatermarkCacheKey {
        text: text.to_owned(),
        font_size_tenths: (font_size * 10.0).round() as i32,
        angle_tenths: (angle_deg * 10.0).round() as i32,
    };
    if let Ok(guard) = watermark_mask_cache().lock()
        && let Some(hit) = guard.get(&key) {
            return Some(Arc::clone(hit));
        }
    let raw = rasterize_text_mask(text, font_size, true)?;
    let rotated = Arc::new(rotate_mask(&raw, angle_deg));
    if let Ok(mut guard) = watermark_mask_cache().lock() {
        if guard.len() > 24 {
            guard.clear();
        }
        guard.insert(key, Arc::clone(&rotated));
    }
    Some(rotated)
}

fn stamp_mask_clipped(
    canvas: &mut RgbaImage,
    mask: &AlphaMask,
    dst_x: i32,
    dst_y: i32,
    clip: CoreRect,
    color: RgbaColor,
    opacity: f32,
) {
    let opacity = opacity.clamp(0.0, 1.0) * (f32::from(color.a) / 255.0);
    if opacity <= 0.001 || canvas.width() == 0 || canvas.height() == 0 {
        return;
    }
    let clip_x0 = clip.x.floor().max(0.0) as i32;
    let clip_y0 = clip.y.floor().max(0.0) as i32;
    let clip_x1 = (clip.right().ceil().max(0.0) as i32).min(canvas.width() as i32);
    let clip_y1 = (clip.bottom().ceil().max(0.0) as i32).min(canvas.height() as i32);
    if clip_x0 >= clip_x1 || clip_y0 >= clip_y1 {
        return;
    }

    let x0 = dst_x.max(clip_x0);
    let y0 = dst_y.max(clip_y0);
    let x1 = (dst_x + mask.width as i32).min(clip_x1);
    let y1 = (dst_y + mask.height as i32).min(clip_y1);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for py in y0..y1 {
        let my = (py - dst_y) as usize;
        let row = my * mask.width as usize;
        for px in x0..x1 {
            let mx = (px - dst_x) as usize;
            let cov = mask.alpha[row + mx];
            if cov == 0 {
                continue;
            }
            let a = (f32::from(cov) * opacity).round().clamp(0.0, 255.0) as u8;
            if a > 0 {
                canvas.blend_pixel(
                    px as u32,
                    py as u32,
                    RgbaColor::new(color.r, color.g, color.b, a),
                );
            }
        }
    }
}

/// Composites a single [`AnnotationShape::Watermark`] onto `canvas` clipped strictly to `bounds`.
#[expect(clippy::too_many_arguments)]
pub fn composite_watermark(
    canvas: &mut RgbaImage,
    bounds: CoreRect,
    text: &str,
    font_size: f32,
    color: RgbaColor,
    opacity: f32,
    angle_deg: f32,
    tiled: bool,
) {
    if bounds.width < 4.0 || bounds.height < 4.0 || text.trim().is_empty() {
        return;
    }
    let Some(mask) = cached_watermark_mask(text, font_size, angle_deg) else {
        return;
    };
    let opacity = opacity.clamp(0.05, 0.95);

    if tiled {
        // Staggered diagonal tiling grid across `bounds` with comfortable breathing room.
        let gap_x = (font_size * 2.4).max(48.0);
        let gap_y = (font_size * 2.1).max(42.0);
        let step_x = (mask.width as f32 + gap_x).round().max(48.0) as i32;
        let step_y = (mask.height as f32 + gap_y).round().max(40.0) as i32;

        let start_x = bounds.x.floor() as i32 - mask.width as i32;
        let start_y = bounds.y.floor() as i32 - mask.height as i32;
        let end_x = bounds.right().ceil() as i32 + mask.width as i32;
        let end_y = bounds.bottom().ceil() as i32 + mask.height as i32;

        let mut row_idx = 0i32;
        let mut y = start_y;
        while y < end_y {
            let x_offset = if row_idx % 2 == 1 { step_x / 2 } else { 0 };
            let mut x = start_x - x_offset;
            while x < end_x {
                stamp_mask_clipped(canvas, &mask, x, y, bounds, color, opacity);
                x += step_x;
            }
            y += step_y;
            row_idx += 1;
        }
    } else {
        let cx = bounds.x + (bounds.width - mask.width as f32) * 0.5;
        let cy = bounds.y + (bounds.height - mask.height as f32) * 0.5;
        let full = CoreRect::new(0.0, 0.0, canvas.width() as f32, canvas.height() as f32);
        stamp_mask_clipped(
            canvas,
            &mask,
            cx.round() as i32,
            cy.round() as i32,
            full,
            color,
            opacity,
        );
    }
}

/// Composites only watermark annotations onto `canvas` (used by live canvas underlay baking so
/// live preview and exported PNGs are 100% pixel-identical at zero per-frame cost).
pub fn composite_watermarks_only(canvas: &mut RgbaImage, annotations: &[Annotation]) {
    for ann in annotations {
        if let AnnotationShape::Watermark {
            bounds,
            text,
            font_size,
            opacity,
            angle_deg,
            tiled,
        } = &ann.shape
        {
            composite_watermark(
                canvas, *bounds, text, *font_size, ann.color, *opacity, *angle_deg, *tiled,
            );
        }
    }
}

/// Composites all `Text` and `Watermark` annotations onto `canvas` using native system fonts
/// (called when exporting/copying/saving/pinning a screenshot).
#[cfg(test)]
pub fn composite_text_and_watermarks(canvas: &mut RgbaImage, annotations: &[Annotation]) {
    for ann in annotations {
        composite_single_text_or_watermark(canvas, ann);
    }
}

/// Composites a single `Text` or `Watermark` annotation onto `canvas` using native system fonts.
pub fn composite_single_text_or_watermark(canvas: &mut RgbaImage, ann: &Annotation) {
    let full = CoreRect::new(0.0, 0.0, canvas.width() as f32, canvas.height() as f32);
    match &ann.shape {
        AnnotationShape::Watermark {
            bounds,
            text,
            font_size,
            opacity,
            angle_deg,
            tiled,
        } => {
            composite_watermark(
                canvas, *bounds, text, *font_size, ann.color, *opacity, *angle_deg, *tiled,
            );
        }
        AnnotationShape::Text {
            origin,
            content,
            font_size,
            background,
        } => {
            if content.is_empty() {
                return;
            }
            if let Some(bg) = background {
                let b = ann.bounding_rect();
                let x0 = b.x.floor().max(0.0) as u32;
                let y0 = b.y.floor().max(0.0) as u32;
                let x1 = (b.right().ceil().max(0.0) as u32).min(canvas.width());
                let y1 = (b.bottom().ceil().max(0.0) as u32).min(canvas.height());
                for py in y0..y1 {
                    for px in x0..x1 {
                        canvas.blend_pixel(px, py, *bg);
                    }
                }
            }
            if let Some(mask) = rasterize_text_mask(content, *font_size, false) {
                // Offset by -4px to match `TextRasterApp`'s 4px outer padding.
                stamp_mask_clipped(
                    canvas,
                    &mask,
                    (origin.x - 4.0).round() as i32,
                    (origin.y - 4.0).round() as i32,
                    full,
                    ann.color,
                    1.0,
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seepui_core::Point;
    use seepui_editor::AnnotationId;

    #[test]
    fn rasterizes_tiled_watermark_and_text_onto_rgba_image() {
        let mut canvas = RgbaImage::filled(240, 140, RgbaColor::BLACK);
        let anns = vec![
            Annotation {
                id: AnnotationId(1),
                color: RgbaColor::WHITE,
                stroke_width: 2.0,
                shape: AnnotationShape::Watermark {
                    bounds: CoreRect::new(0.0, 0.0, 240.0, 140.0),
                    text: "SeePUI".into(),
                    font_size: 24.0,
                    opacity: 0.45,
                    angle_deg: -28.0,
                    tiled: true,
                },
            },
            Annotation {
                id: AnnotationId(2),
                color: RgbaColor::RED,
                stroke_width: 2.0,
                shape: AnnotationShape::Text {
                    origin: Point::new(16.0, 16.0),
                    content: "Hello".into(),
                    font_size: 20.0,
                    background: None,
                },
            },
        ];
        composite_text_and_watermarks(&mut canvas, &anns);
        let non_black = canvas
            .as_bytes()
            .as_chunks::<4>().0.iter()
            .filter(|px| px[0] > 0 || px[1] > 0 || px[2] > 0)
            .count();
        assert!(
            non_black > 50,
            "expected visible rasterized watermark/text pixels, got {non_black}"
        );
    }
}
