use cpui::{Color, Frame, Rect};
use cpui_render::{Font, Stroke, StrokeStyle};
use seepui_core::{Point, Rect as CoreRect, RgbaColor};
use seepui_editor::{
    Annotation, AnnotationId, AnnotationShape, HIGHLIGHTER_ALPHA, ToolKind,
    arrow_head_length_for_stroke,
};

use crate::app::SeePuiApp;
use crate::state::{
    AnnotationHandle, CanvasInteraction, CaptureStage, DrawingDraft, ResizeHandle, TextDraft,
};
use crate::windows::capture_overlay::CAPTURE_CANVAS_TAG_BASE;

pub const HANDLE_SIZE: f32 = 8.0;
pub const ANNOTATION_HANDLE_SIZE: f32 = 8.0;
const TEXT_LINE_HEIGHT_FACTOR: f32 = 1.32;
const STITCHED_VIEW_PAD: f32 = 28.0;

pub fn to_cpui_color(c: RgbaColor) -> Color {
    Color {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: f32::from(c.a) / 255.0,
    }
}

/// Computes `(fit_scale, fit_w, fit_h)` for a stitched long image aspect-fitted inside `canvas`.
pub fn stitched_fit_metrics(canvas: Rect, img_w: f32, img_h: f32) -> (f32, f32, f32) {
    let avail_w = (canvas.w - STITCHED_VIEW_PAD * 2.0).max(64.0);
    let avail_h = (canvas.h - STITCHED_VIEW_PAD * 2.0).max(64.0);
    let scale = (avail_w / img_w.max(1.0))
        .min(avail_h / img_h.max(1.0))
        .min(1.0);
    (scale, img_w * scale, img_h * scale)
}

/// Returns the maximum zoom multiplier (`1.0` = fit-to-canvas) for a stitched image so even very
/// tall scroll captures can zoom smoothly past 100% physical pixels (up to 400% logical-per-pixel).
pub fn stitched_max_zoom(canvas: Rect, img_w: f32, img_h: f32) -> f32 {
    let (fit_scale, _, _) = stitched_fit_metrics(canvas, img_w, img_h);
    (4.0 / fit_scale.max(0.001)).clamp(8.0, 128.0)
}

/// Clamps a stitched image's pan offset `(dx, dy)` so the image remains comfortably within `canvas`.
pub fn clamp_stitched_pan(
    canvas: Rect,
    img_w: f32,
    img_h: f32,
    zoom: f32,
    pan: (f32, f32),
) -> (f32, f32) {
    if zoom <= 1.0001 || canvas.w <= 1.0 || canvas.h <= 1.0 || img_w <= 1.0 || img_h <= 1.0 {
        return (0.0, 0.0);
    }
    let (_, fit_w, fit_h) = stitched_fit_metrics(canvas, img_w, img_h);
    let z = zoom.clamp(1.0, stitched_max_zoom(canvas, img_w, img_h));
    let draw_w = fit_w * z;
    let draw_h = fit_h * z;
    let avail_w = (canvas.w - STITCHED_VIEW_PAD * 2.0).max(64.0);
    let avail_h = (canvas.h - STITCHED_VIEW_PAD * 2.0).max(64.0);
    let max_px = ((draw_w - avail_w) * 0.5).max(0.0);
    let max_py = ((draw_h - avail_h) * 0.5).max(0.0);
    (pan.0.clamp(-max_px, max_px), pan.1.clamp(-max_py, max_py))
}

/// Computes the logical rectangle where the active image is displayed inside `canvas`, applying
/// optional stitched zoom and pan. Normal display captures fill `canvas` 1:1.
pub fn image_display_rect_with_view(
    canvas: Rect,
    img_w: f32,
    img_h: f32,
    is_stitched: bool,
    zoom: f32,
    pan: (f32, f32),
) -> Rect {
    if !is_stitched || canvas.w <= 1.0 || canvas.h <= 1.0 || img_w <= 1.0 || img_h <= 1.0 {
        return canvas;
    }
    let (_, fit_w, fit_h) = stitched_fit_metrics(canvas, img_w, img_h);
    let z = zoom.clamp(1.0, stitched_max_zoom(canvas, img_w, img_h));
    let (px, py) = clamp_stitched_pan(canvas, img_w, img_h, z, pan);
    let draw_w = fit_w * z;
    let draw_h = fit_h * z;
    Rect::new(
        canvas.x + (canvas.w - draw_w) * 0.5 + px,
        canvas.y + (canvas.h - draw_h) * 0.5 + py,
        draw_w,
        draw_h,
    )
}

/// Zooms a stitched image by `factor` while keeping the image point beneath `anchor` stationary.
pub fn zoom_stitched_at(
    canvas: Rect,
    img_w: f32,
    img_h: f32,
    cur_zoom: f32,
    cur_pan: (f32, f32),
    factor: f32,
    anchor: (f32, f32),
) -> (f32, (f32, f32)) {
    if canvas.w <= 1.0 || canvas.h <= 1.0 || img_w <= 1.0 || img_h <= 1.0 {
        return (1.0, (0.0, 0.0));
    }
    let max_z = stitched_max_zoom(canvas, img_w, img_h);
    let old_z = cur_zoom.clamp(1.0, max_z);
    let new_z = (old_z * factor).clamp(1.0, max_z);
    if new_z <= 1.0001 {
        return (1.0, (0.0, 0.0));
    }
    let old_rect = image_display_rect_with_view(canvas, img_w, img_h, true, old_z, cur_pan);
    let (_, fit_w, fit_h) = stitched_fit_metrics(canvas, img_w, img_h);
    let new_w = fit_w * new_z;
    let new_h = fit_h * new_z;
    let u = ((anchor.0 - old_rect.x) / old_rect.w.max(1.0)).clamp(0.0, 1.0);
    let v = ((anchor.1 - old_rect.y) / old_rect.h.max(1.0)).clamp(0.0, 1.0);
    let target_x = anchor.0 - u * new_w;
    let target_y = anchor.1 - v * new_h;
    let base_x = canvas.x + (canvas.w - new_w) * 0.5;
    let base_y = canvas.y + (canvas.h - new_h) * 0.5;
    let raw_pan = (target_x - base_x, target_y - base_y);
    (new_z, clamp_stitched_pan(canvas, img_w, img_h, new_z, raw_pan))
}

/// Returns the 8 resize handles and their center positions in canvas logical coordinates.
pub fn handle_centers(sel: Rect) -> [(ResizeHandle, (f32, f32)); 8] {
    let mid_x = sel.x + sel.w * 0.5;
    let mid_y = sel.y + sel.h * 0.5;
    let right = sel.x + sel.w;
    let bottom = sel.y + sel.h;
    [
        (ResizeHandle::TopLeft, (sel.x, sel.y)),
        (ResizeHandle::Top, (mid_x, sel.y)),
        (ResizeHandle::TopRight, (right, sel.y)),
        (ResizeHandle::Right, (right, mid_y)),
        (ResizeHandle::BottomRight, (right, bottom)),
        (ResizeHandle::Bottom, (mid_x, bottom)),
        (ResizeHandle::BottomLeft, (sel.x, bottom)),
        (ResizeHandle::Left, (sel.x, mid_y)),
    ]
}

/// Returns draggable control handle centers in canvas logical coordinates for secondary editing of `ann`.
pub fn annotation_handle_centers(
    ann: &Annotation,
    img_rect: Rect,
    scale_x: f32,
    scale_y: f32,
) -> Vec<(AnnotationHandle, (f32, f32))> {
    if let Some((start, end)) = ann.endpoint_handles() {
        return vec![
            (
                AnnotationHandle::LineStart,
                (
                    img_rect.x + start.x * scale_x,
                    img_rect.y + start.y * scale_y,
                ),
            ),
            (
                AnnotationHandle::LineEnd,
                (img_rect.x + end.x * scale_x, img_rect.y + end.y * scale_y),
            ),
        ];
    }
    if let Some(bounds) = ann.box_bounds() {
        let r = map_rect(bounds, img_rect, scale_x, scale_y);
        return vec![
            (
                AnnotationHandle::BoxCorner(ResizeHandle::TopLeft),
                (r.x, r.y),
            ),
            (
                AnnotationHandle::BoxCorner(ResizeHandle::TopRight),
                (r.x + r.w, r.y),
            ),
            (
                AnnotationHandle::BoxCorner(ResizeHandle::BottomRight),
                (r.x + r.w, r.y + r.h),
            ),
            (
                AnnotationHandle::BoxCorner(ResizeHandle::BottomLeft),
                (r.x, r.y + r.h),
            ),
        ];
    }
    Vec::new()
}

/// Estimates the logical caret rectangle of `draft` in canvas coordinates for OS IME candidate placement.
pub fn text_draft_caret_rect(
    draft: &TextDraft,
    img_rect: Rect,
    scale_x: f32,
    scale_y: f32,
) -> Rect {
    let avg_scale = (scale_x + scale_y) * 0.5;
    let px_size = (draft.font_size * avg_scale).max(3.0);
    let line_h = px_size * TEXT_LINE_HEIGHT_FACTOR;
    let byte_idx = draft.cursor_byte_index();
    let before = &draft.content[..byte_idx];
    let mut line_idx = 0usize;
    let mut current_line = "";
    for (idx, part) in before.split('\n').enumerate() {
        line_idx = idx;
        current_line = part;
    }
    let approx_units: f32 = current_line
        .chars()
        .chain(draft.preedit.chars())
        .map(|c| if c.is_ascii() { 0.58 } else { 1.02 })
        .sum();
    let caret_x = img_rect.x + draft.origin_img.x * scale_x + approx_units * px_size;
    let caret_y = img_rect.y + draft.origin_img.y * scale_y + line_idx as f32 * line_h;
    Rect::new(caret_x, caret_y, 2.0, px_size * 1.15)
}

/// Custom CPU painting for each display's frozen screenshot, live vector/text annotations,
/// direct on-image text editing, secondary-edit handles, and on-image OCR highlights.
pub fn paint_custom(app: &mut SeePuiApp, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
    if tag < CAPTURE_CANVAS_TAG_BASE {
        return;
    }
    let mon_idx = (tag - CAPTURE_CANVAS_TAG_BASE) as usize;
    let Some(session) = app.state.active_capture.as_ref() else {
        return;
    };
    let Some(mon) = session.monitors.get(mon_idx) else {
        return;
    };

    let is_active_editing =
        session.stage == CaptureStage::Editing && session.active_monitor_id == mon.monitor_id;
    let is_stitched = is_active_editing && session.is_stitched_image;
    // The editing document's unannotated image; the baked Mosaic/Highlighter/Watermark layer is
    // drawn over it below, clipped to the selection.
    let img: &seepui_core::RgbaImage = if is_active_editing {
        session.document.base_image()
    } else {
        &mon.image
    };

    let img_w = img.width().max(1) as f32;
    let img_h = img.height().max(1) as f32;
    let img_rect = image_display_rect_with_view(
        rect,
        img_w,
        img_h,
        is_stitched,
        session.stitched_zoom,
        session.stitched_pan,
    );
    let scale_x = img_rect.w / img_w;
    let scale_y = img_rect.h / img_h;

    if is_stitched {
        frame.rect(rect, Color::hex(0x141416));
    }

    // 1. Base screenshot (fast 1:1 physical blit when dimensions match).
    blit_image(frame, img, img_rect, rect);

    // Non-active monitors only render their frozen desktop screenshot underneath the scrim.
    if !is_active_editing {
        return;
    }

    // Annotations only show inside the selection, matching what Copy / Save / Pin export.
    let sel_clip = session
        .selection_rect
        .map(|sel| intersect_rect(map_rect(sel, img_rect, scale_x, scale_y), rect))
        .unwrap_or(rect);

    // 1b. Baked Mosaic/Highlighter/Watermark layer over the base image, inside the selection only.
    if let Some(baked) = session.mosaic_baked_image.as_ref() {
        blit_image(frame, baked, img_rect, sel_clip);
    }

    let editing_text_id = session.text_draft.as_ref().and_then(|d| d.editing_id);
    let dragging_ann_id: Option<AnnotationId> = match &session.interaction {
        CanvasInteraction::MovingAnnotation { id, .. }
        | CanvasInteraction::ResizingAnnotation { id, .. } => Some(*id),
        _ => None,
    };

    let baked_through_count = if matches!(
        &session.interaction,
        CanvasInteraction::Drawing(draft) if draft.tool == ToolKind::Eraser
    ) {
        session.document.annotations().len()
    } else if let Some(last_eraser) = session.document.last_eraser_index() {
        let tail_has_highlighter = session.document.annotations()[last_eraser + 1..]
            .iter()
            .any(|a| matches!(a.shape, AnnotationShape::Highlighter { .. }));
        if tail_has_highlighter {
            session.document.annotations().len()
        } else {
            last_eraser + 1
        }
    } else {
        0
    };

    // 2-5. Committed vector & text annotations, live drafts, and selection handles strictly
    // clipped to `sel_clip` (which is already intersected with `rect`), so zoomed stitched
    // annotations stay crisp and never spill outside the selection or viewport bounds.
    frame.within(sel_clip, |frame| {
        for (idx, ann) in session.document.annotations().iter().enumerate() {
            if editing_text_id == Some(ann.id) {
                continue;
            }
            let is_dragging_this = dragging_ann_id == Some(ann.id);
            if idx < baked_through_count && !is_dragging_this {
                continue;
            }
            paint_annotation(
                frame,
                ann,
                is_dragging_this,
                img_rect,
                scale_x,
                scale_y,
                sel_clip,
            );
        }

        // 3. Live annotation preview while dragging a new shape.
        if let CanvasInteraction::Drawing(draft) = &session.interaction {
            paint_drawing_draft(frame, draft, img_rect, scale_x, scale_y, sel_clip);
        }

        // 4. Direct on-image text editing (zero popup box — rendered straight on the screenshot with live IME & caret).
        if let Some(draft) = &session.text_draft {
            paint_text_draft(frame, draft, img_rect, scale_x, scale_y, sel_clip);
        }

        // 5. Secondary-editing selection outline & draggable handles for the selected annotation.
        if session.text_draft.is_none() && !session.is_scroll_active() && !session.ocr_mode
            && let Some(sel_id) = session.selected_annotation
            && let Some(ann) = session.document.annotation(sel_id)
        {
            paint_selected_annotation_chrome(frame, ann, img_rect, scale_x, scale_y, sel_clip);
        }
    });

    // 6. On-image OCR bounding boxes (neutral monochrome contrast outline matching Settings theme) & active selection highlights.
    if session.ocr_mode
        && let Some(ocr) = session.ocr_result.as_ref()
    {
        frame.within(rect, |frame| {
            let box_tint = Color::hex(0xffffff).alpha(0.12);
            let box_outer = Color::hex(0x18181b).alpha(0.62);
            let box_inner = Color::hex(0xf4f4f5).alpha(0.82);
            for line in &ocr.lines {
                let r = map_rect(line.bounds, img_rect, scale_x, scale_y);
                let pad_r = Rect::new(r.x - 1.5, r.y - 1.0, r.w + 3.0, r.h + 2.0);
                frame.rounded(pad_r, 3.0, box_tint);
                frame.stroke_rounded(pad_r, 3.0, StrokeStyle::new(2.0), box_outer, rect);
                frame.stroke_rounded(pad_r, 3.0, StrokeStyle::new(1.0), box_inner, rect);
            }
            let sel_tint = Color::hex(0x18181b).alpha(0.32);
            let sel_border = Color::hex(0xfafafa).alpha(0.88);
            for sel_rect in session.ocr_selection.highlight_rects(ocr) {
                let r = map_rect(sel_rect, img_rect, scale_x, scale_y);
                frame.rounded(r, 2.0, sel_tint);
                frame.stroke_rounded(r, 2.0, StrokeStyle::new(1.2), sel_border, rect);
            }
        });
    }
}

/// Blits `img` into `img_rect`, clipped to `clip`: a 1:1 physical copy when the sizes match the
/// display's pixel density, otherwise a scaled draw.
fn blit_image(frame: &mut Frame<'_>, img: &seepui_core::RgbaImage, img_rect: Rect, clip: Rect) {
    let dpr = frame.scale().max(1.0);
    let target_w = (img_rect.w * dpr).round().max(1.0) as u32;
    let target_h = (img_rect.h * dpr).round().max(1.0) as u32;
    if target_w.abs_diff(img.width()) <= 2 && target_h.abs_diff(img.height()) <= 2 {
        frame.pixels(
            (img_rect.x, img_rect.y),
            img.width(),
            img.height(),
            img.as_bytes(),
            clip,
        );
    } else {
        frame.pixels_scaled(img_rect, img.width(), img.height(), img.as_bytes(), clip);
    }
}

/// Overlap of `a` and `b`; zero-sized when they do not overlap.
fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y1 = (a.y + a.h).min(b.y + b.h);
    Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

#[expect(clippy::too_many_arguments)]
fn paint_arrow(
    frame: &mut Frame<'_>,
    start: Point,
    end: Point,
    head_length: f32,
    stroke_w: f32,
    color: Color,
    map_pt: impl Fn(Point) -> (f32, f32),
    clip: Rect,
) {
    let (x0, y0) = map_pt(start);
    let (x1, y1) = map_pt(end);
    if start.distance_to(end) < 1.0 {
        frame.stroke(&[Stroke::Line(x0, y0, x1, y1)], stroke_w, color, clip);
        return;
    }
    let (left_img, notch_img, right_img) = Annotation::arrow_head_polygon(start, end, head_length);
    let (lx, ly) = map_pt(left_img);
    let (nx, ny) = map_pt(notch_img);
    let (rx, ry) = map_pt(right_img);

    if start.distance_to(end) > head_length * 0.72 {
        frame.stroke(&[Stroke::Line(x0, y0, nx, ny)], stroke_w, color, clip);
    }
    frame.polygon(&[(x1, y1), (lx, ly), (nx, ny), (rx, ry)], color, clip);
}

fn paint_annotation(
    frame: &mut Frame<'_>,
    ann: &Annotation,
    is_dragging_this: bool,
    img_rect: Rect,
    scale_x: f32,
    scale_y: f32,
    clip: Rect,
) {
    let avg_scale = (scale_x + scale_y) * 0.5;
    let stroke_w = (ann.stroke_width * avg_scale).max(1.0);
    let color = to_cpui_color(ann.color);
    let map_pt = |p: Point| (img_rect.x + p.x * scale_x, img_rect.y + p.y * scale_y);

    match &ann.shape {
        AnnotationShape::Line { start, end } => {
            let (x0, y0) = map_pt(*start);
            let (x1, y1) = map_pt(*end);
            frame.stroke(&[Stroke::Line(x0, y0, x1, y1)], stroke_w, color, clip);
        }
        AnnotationShape::Arrow {
            start,
            end,
            head_length,
        } => {
            paint_arrow(
                frame,
                *start,
                *end,
                *head_length,
                stroke_w,
                color,
                map_pt,
                clip,
            );
        }
        AnnotationShape::Rectangle {
            bounds,
            corner_radius,
            filled,
        } => {
            let r = map_rect(*bounds, img_rect, scale_x, scale_y);
            let radius = (*corner_radius * avg_scale).max(0.0);
            if *filled {
                frame.rounded(r, radius, color);
            } else {
                frame.stroke_rounded(r, radius, StrokeStyle::new(stroke_w), color, clip);
            }
        }
        AnnotationShape::Ellipse { bounds, filled } => {
            let r = map_rect(*bounds, img_rect, scale_x, scale_y);
            if *filled {
                frame.rounded(r, (r.w.min(r.h) * 0.5).max(0.0), color);
            } else {
                paint_ellipse_stroke(frame, r, stroke_w, color, clip);
            }
        }
        AnnotationShape::Brush { points } => {
            if points.len() == 1 {
                let (cx, cy) = map_pt(points[0]);
                let rad = (stroke_w * 0.5).max(1.0);
                frame.rounded(
                    Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0),
                    rad,
                    color,
                );
            } else if points.len() >= 2 {
                let strokes: Vec<Stroke> = points
                    .windows(2)
                    .map(|pair| {
                        let (x0, y0) = map_pt(pair[0]);
                        let (x1, y1) = map_pt(pair[1]);
                        Stroke::Line(x0, y0, x1, y1)
                    })
                    .collect();
                frame.stroke(&strokes, stroke_w, color, clip);
            }
        }
        AnnotationShape::Highlighter { points } => {
            // Committed highlighter strokes are baked single-pass into `mosaic_baked_image`.
            // While actively dragging a selected highlighter stroke, paint a live ghost preview.
            if is_dragging_this {
                let tint = color.alpha(HIGHLIGHTER_ALPHA);
                if points.len() == 1 {
                    let (cx, cy) = map_pt(points[0]);
                    let rad = (stroke_w * 0.5).max(2.0);
                    frame.rounded(
                        Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0),
                        rad,
                        tint,
                    );
                } else if points.len() >= 2 {
                    let strokes: Vec<Stroke> = points
                        .windows(2)
                        .map(|pair| {
                            let (x0, y0) = map_pt(pair[0]);
                            let (x1, y1) = map_pt(pair[1]);
                            Stroke::Line(x0, y0, x1, y1)
                        })
                        .collect();
                    frame.stroke(&strokes, stroke_w, tint, clip);
                }
            }
        }
        AnnotationShape::Mosaic { bounds, .. } => {
            if is_dragging_this {
                let r = map_rect(*bounds, img_rect, scale_x, scale_y);
                frame.rect(r, Color::hex(0x3b82f6).alpha(0.20));
            }
        }
        AnnotationShape::MosaicBrush { points, .. } => {
            if is_dragging_this {
                let tint = Color::hex(0x3b82f6).alpha(0.26);
                if points.len() == 1 {
                    let (cx, cy) = map_pt(points[0]);
                    let rad = (stroke_w * 0.5).max(2.0);
                    frame.rounded(
                        Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0),
                        rad,
                        tint,
                    );
                } else if points.len() >= 2 {
                    let strokes: Vec<Stroke> = points
                        .windows(2)
                        .map(|pair| {
                            let (x0, y0) = map_pt(pair[0]);
                            let (x1, y1) = map_pt(pair[1]);
                            Stroke::Line(x0, y0, x1, y1)
                        })
                        .collect();
                    frame.stroke(&strokes, stroke_w, tint, clip);
                }
            }
        }
        AnnotationShape::Eraser { .. } => {
            // Committed pixel-restore eraser strokes are baked into `mosaic_baked_image`.
        }
        AnnotationShape::Watermark { bounds, tiled, .. } => {
            // Committed watermarks are baked into `mosaic_baked_image`.
            if is_dragging_this && !*tiled {
                let r = map_rect(*bounds, img_rect, scale_x, scale_y);
                frame.rect(r, color.alpha(0.14));
                let dashes = [5.0, 3.0];
                frame.stroke_rounded(
                    r,
                    2.0,
                    StrokeStyle::new(1.5).dash(&dashes, 0.0),
                    color.alpha(0.8),
                    clip,
                );
            }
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
            let x = img_rect.x + origin.x * scale_x;
            let y = img_rect.y + origin.y * scale_y;
            let px_size = (*font_size * avg_scale).max(3.0);
            let line_h = px_size * TEXT_LINE_HEIGHT_FACTOR;
            let font = Font::ui(px_size);
            let lines: Vec<&str> = content.split('\n').collect();
            if let Some(bg) = background {
                let max_w = lines
                    .iter()
                    .map(|l| frame.measure(font, l))
                    .fold(0.0_f32, f32::max);
                let total_h = lines.len().max(1) as f32 * line_h;
                frame.rounded(
                    Rect::new(x - 4.0, y - 2.0, max_w + 8.0, total_h + 4.0),
                    4.0,
                    to_cpui_color(*bg),
                );
            }
            for (idx, line) in lines.iter().enumerate() {
                if !line.is_empty() {
                    let baseline_y = y + idx as f32 * line_h + px_size;
                    frame.text(font, (x, baseline_y), line, color, clip);
                }
            }
        }
    }
}

fn paint_text_draft(
    frame: &mut Frame<'_>,
    draft: &TextDraft,
    img_rect: Rect,
    scale_x: f32,
    scale_y: f32,
    clip: Rect,
) {
    let avg_scale = (scale_x + scale_y) * 0.5;
    let px_size = (draft.font_size * avg_scale).max(3.0);
    let line_h = px_size * TEXT_LINE_HEIGHT_FACTOR;
    let font = Font::ui(px_size);
    let color = to_cpui_color(draft.color);
    let x = img_rect.x + draft.origin_img.x * scale_x;
    let y = img_rect.y + draft.origin_img.y * scale_y;

    let byte_idx = draft.cursor_byte_index();
    let before = &draft.content[..byte_idx];
    let after = &draft.content[byte_idx..];

    let before_lines: Vec<&str> = before.split('\n').collect();
    let after_lines: Vec<&str> = after.split('\n').collect();
    let caret_line = before_lines.len().saturating_sub(1);

    for (idx, line) in before_lines.iter().take(caret_line).enumerate() {
        if !line.is_empty() {
            frame.text(
                font,
                (x, y + idx as f32 * line_h + px_size),
                line,
                color,
                clip,
            );
        }
    }

    let line_top_y = y + caret_line as f32 * line_h;
    let baseline_y = line_top_y + px_size;
    let before_part = before_lines.get(caret_line).copied().unwrap_or("");
    let after_part = after_lines.first().copied().unwrap_or("");

    let w_before = if before_part.is_empty() {
        0.0
    } else {
        frame.text(font, (x, baseline_y), before_part, color, clip);
        frame.measure(font, before_part)
    };

    let w_preedit = if draft.preedit.is_empty() {
        0.0
    } else {
        let px = x + w_before;
        frame.text(font, (px, baseline_y), &draft.preedit, color, clip);
        let w = frame.measure(font, &draft.preedit);
        frame.stroke(
            &[Stroke::Line(px, baseline_y + 2.5, px + w, baseline_y + 2.5)],
            1.5,
            color,
            clip,
        );
        w
    };

    if !after_part.is_empty() {
        frame.text(
            font,
            (x + w_before + w_preedit, baseline_y),
            after_part,
            color,
            clip,
        );
    }

    for (offset, line) in after_lines.iter().skip(1).enumerate() {
        if !line.is_empty() {
            let idx = caret_line + 1 + offset;
            frame.text(
                font,
                (x, y + idx as f32 * line_h + px_size),
                line,
                color,
                clip,
            );
        }
    }

    let caret_x = x + w_before + w_preedit;
    let caret_h = px_size * 1.15;
    frame.rect(
        Rect::new(caret_x - 0.5, line_top_y + 1.0, 3.0, caret_h),
        Color::hex(0x000000).alpha(0.35),
    );
    frame.rect(Rect::new(caret_x, line_top_y + 1.0, 2.0, caret_h), color);
}

fn paint_selected_annotation_chrome(
    frame: &mut Frame<'_>,
    ann: &Annotation,
    img_rect: Rect,
    scale_x: f32,
    scale_y: f32,
    clip: Rect,
) {
    if matches!(ann.shape, AnnotationShape::Watermark { tiled: true, .. }) {
        return;
    }

    let accent = Color::hex(0x3b82f6);
    let dashes = [5.0, 3.0];

    if let Some(bounds) = ann.box_bounds() {
        let r = map_rect(bounds, img_rect, scale_x, scale_y);
        frame.stroke_rounded(
            r,
            0.0,
            StrokeStyle::new(1.5).dash(&dashes, 0.0),
            accent,
            clip,
        );
    } else if ann.endpoint_handles().is_none() {
        let r = map_rect(ann.bounding_rect(), img_rect, scale_x, scale_y);
        let padded = Rect::new(r.x - 4.0, r.y - 4.0, r.w + 8.0, r.h + 8.0);
        frame.stroke_rounded(
            padded,
            3.0,
            StrokeStyle::new(1.5).dash(&dashes, 0.0),
            accent,
            clip,
        );
    }

    let handles = annotation_handle_centers(ann, img_rect, scale_x, scale_y);
    let half = ANNOTATION_HANDLE_SIZE * 0.5;
    for (_, (cx, cy)) in handles {
        let h_rect = Rect::new(
            cx - half,
            cy - half,
            ANNOTATION_HANDLE_SIZE,
            ANNOTATION_HANDLE_SIZE,
        );
        frame.rounded(h_rect, half, Color::hex(0xffffff));
        frame.stroke_rounded(h_rect, half, StrokeStyle::new(1.8), accent, clip);
    }
}

fn paint_drawing_draft(
    frame: &mut Frame<'_>,
    draft: &DrawingDraft,
    img_rect: Rect,
    scale_x: f32,
    scale_y: f32,
    clip: Rect,
) {
    let avg_scale = (scale_x + scale_y) * 0.5;
    let stroke_w = (draft.stroke_width * avg_scale).max(1.0);
    let color = to_cpui_color(draft.color);
    let map_pt = |p: Point| (img_rect.x + p.x * scale_x, img_rect.y + p.y * scale_y);

    match draft.tool {
        ToolKind::Line => {
            let (x0, y0) = map_pt(draft.start);
            let (x1, y1) = map_pt(draft.current);
            frame.stroke(&[Stroke::Line(x0, y0, x1, y1)], stroke_w, color, clip);
        }
        ToolKind::Arrow => {
            let head_len = arrow_head_length_for_stroke(draft.stroke_width);
            paint_arrow(
                frame,
                draft.start,
                draft.current,
                head_len,
                stroke_w,
                color,
                map_pt,
                clip,
            );
        }
        ToolKind::Rectangle => {
            let r = map_rect(
                CoreRect::from_points(draft.start, draft.current),
                img_rect,
                scale_x,
                scale_y,
            );
            frame.stroke_rounded(r, 0.0, StrokeStyle::new(stroke_w), color, clip);
        }
        ToolKind::Ellipse => {
            let r = map_rect(
                CoreRect::from_points(draft.start, draft.current),
                img_rect,
                scale_x,
                scale_y,
            );
            paint_ellipse_stroke(frame, r, stroke_w, color, clip);
        }
        ToolKind::Brush => {
            if draft.brush_mosaic {
                let (cx, cy) = map_pt(draft.current);
                let rad = (stroke_w * 0.5).max(4.0);
                let ring = Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0);
                frame.stroke_rounded(
                    ring,
                    rad,
                    StrokeStyle::new(1.5),
                    Color::hex(0x000000).alpha(0.55),
                    clip,
                );
                frame.stroke_rounded(
                    Rect::new(
                        cx - rad + 1.0,
                        cy - rad + 1.0,
                        (rad - 1.0).max(1.0) * 2.0,
                        (rad - 1.0).max(1.0) * 2.0,
                    ),
                    (rad - 1.0).max(1.0),
                    StrokeStyle::new(1.2),
                    Color::hex(0x38bdf8).alpha(0.95),
                    clip,
                );
            } else if draft.points.len() == 1 {
                let (cx, cy) = map_pt(draft.points[0]);
                let rad = (stroke_w * 0.5).max(1.0);
                frame.rounded(
                    Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0),
                    rad,
                    color,
                );
            } else if draft.points.len() >= 2 {
                let strokes: Vec<Stroke> = draft
                    .points
                    .windows(2)
                    .map(|pair| {
                        let (x0, y0) = map_pt(pair[0]);
                        let (x1, y1) = map_pt(pair[1]);
                        Stroke::Line(x0, y0, x1, y1)
                    })
                    .collect();
                frame.stroke(&strokes, stroke_w, color, clip);
            }
        }
        ToolKind::Highlighter => {
            let hl_color = color.alpha(HIGHLIGHTER_ALPHA);
            if draft.points.len() == 1 {
                let (cx, cy) = map_pt(draft.points[0]);
                let rad = (stroke_w * 0.5).max(2.0);
                frame.rounded(
                    Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0),
                    rad,
                    hl_color,
                );
            } else if draft.points.len() >= 2 {
                let strokes: Vec<Stroke> = draft
                    .points
                    .windows(2)
                    .map(|pair| {
                        let (x0, y0) = map_pt(pair[0]);
                        let (x1, y1) = map_pt(pair[1]);
                        Stroke::Line(x0, y0, x1, y1)
                    })
                    .collect();
                frame.stroke(&strokes, stroke_w, hl_color, clip);
            }
        }
        ToolKind::Mosaic => {
            let r = map_rect(
                CoreRect::from_points(draft.start, draft.current),
                img_rect,
                scale_x,
                scale_y,
            );
            frame.rect(r, Color::hex(0x3b82f6).alpha(0.18));
            let dashes = [6.0, 4.0];
            frame.stroke_rounded(
                r,
                0.0,
                StrokeStyle::new(1.5).dash(&dashes, 0.0),
                Color::hex(0x3b82f6),
                clip,
            );
        }
        ToolKind::Watermark => {
            let r = map_rect(
                CoreRect::from_points(draft.start, draft.current),
                img_rect,
                scale_x,
                scale_y,
            );
            frame.rect(r, color.alpha(0.12));
            let dashes = [6.0, 4.0];
            frame.stroke_rounded(
                r,
                2.0,
                StrokeStyle::new(1.5).dash(&dashes, 0.0),
                color.alpha(0.75),
                clip,
            );
        }
        ToolKind::Select | ToolKind::Text | ToolKind::Eraser => {}
    }
}

fn paint_ellipse_stroke(frame: &mut Frame<'_>, r: Rect, stroke_w: f32, color: Color, clip: Rect) {
    let rx = (r.w * 0.5).max(1.0);
    let ry = (r.h * 0.5).max(1.0);
    let cx = r.x + rx;
    let cy = r.y + ry;
    let segs = 48usize;
    let mut strokes = Vec::with_capacity(segs);
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        strokes.push(Stroke::Line(
            cx + rx * a0.cos(),
            cy + ry * a0.sin(),
            cx + rx * a1.cos(),
            cy + ry * a1.sin(),
        ));
    }
    frame.stroke(&strokes, stroke_w, color, clip);
}

pub fn map_rect(src: CoreRect, img_rect: Rect, scale_x: f32, scale_y: f32) -> Rect {
    Rect::new(
        img_rect.x + src.x * scale_x,
        img_rect.y + src.y * scale_y,
        src.width * scale_x,
        src.height * scale_y,
    )
}
