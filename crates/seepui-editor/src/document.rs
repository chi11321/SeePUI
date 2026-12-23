use std::collections::HashMap;

use seepui_core::{Point, Rect, RgbaColor, RgbaImage};

use crate::annotation::{Annotation, AnnotationId, AnnotationShape};
use crate::history::{EditCommand, EditHistory};
use crate::mosaic::{apply_mosaic, apply_mosaic_brush};
use crate::tool::{HIGHLIGHTER_ALPHA, ToolKind, ToolStyle};

/// Non-destructive screenshot editing document combining a base image and vector annotations.
#[derive(Debug, Clone)]
pub struct EditorDocument {
    base_image: RgbaImage,
    annotations: Vec<Annotation>,
    history: EditHistory,
    next_id: u64,
    pub active_tool: ToolKind,
    pub style: ToolStyle,
    tool_styles: HashMap<ToolKind, ToolStyle>,
}

impl EditorDocument {
    pub fn new(base_image: RgbaImage) -> Self {
        let mut tool_styles = HashMap::new();
        for tool in ToolKind::ALL_DRAWING {
            tool_styles.insert(tool, tool.default_style());
        }
        Self {
            base_image,
            annotations: Vec::new(),
            history: EditHistory::default(),
            next_id: 1,
            active_tool: ToolKind::Select,
            style: ToolStyle::default(),
            tool_styles,
        }
    }

    pub fn base_image(&self) -> &RgbaImage {
        &self.base_image
    }

    /// Replaces the document's base image in-place (preserving annotations and undo history)
    /// and returns the previous base image.
    pub fn swap_base_image(&mut self, image: RgbaImage) -> RgbaImage {
        std::mem::replace(&mut self.base_image, image)
    }

    pub fn annotations(&self) -> &[Annotation] {
        &self.annotations
    }

    pub fn annotation(&self, id: AnnotationId) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.id == id)
    }

    pub fn annotation_mut(&mut self, id: AnnotationId) -> Option<&mut Annotation> {
        self.annotations.iter_mut().find(|a| a.id == id)
    }

    /// Finds the topmost annotation hit by `pt` within `tolerance` image pixels.
    pub fn hit_test_annotation(&self, pt: Point, tolerance: f32) -> Option<AnnotationId> {
        self.annotations
            .iter()
            .rev()
            .find(|a| a.hit_test(pt, tolerance))
            .map(|a| a.id)
    }

    /// Switches the active tool and restores its saved color / thickness style.
    pub fn set_active_tool(&mut self, tool: ToolKind) {
        if self.active_tool != ToolKind::Select {
            self.tool_styles.insert(self.active_tool, self.style);
        }
        self.active_tool = tool;
        if tool != ToolKind::Select {
            self.style = *self
                .tool_styles
                .entry(tool)
                .or_insert_with(|| tool.default_style());
        }
    }

    /// Returns the style currently associated with `tool`.
    pub fn style_for(&self, tool: ToolKind) -> ToolStyle {
        if tool == self.active_tool && tool != ToolKind::Select {
            self.style
        } else {
            self.tool_styles
                .get(&tool)
                .copied()
                .unwrap_or_else(|| tool.default_style())
        }
    }

    /// Mutably accesses the active tool's style and persists it in the per-tool map.
    pub fn update_active_style(&mut self, f: impl FnOnce(&mut ToolStyle)) {
        f(&mut self.style);
        if self.active_tool != ToolKind::Select {
            self.tool_styles.insert(self.active_tool, self.style);
        }
    }

    pub fn add_annotation(&mut self, shape: AnnotationShape) -> AnnotationId {
        self.add_annotation_with_stroke_width(shape, self.style.stroke_width)
    }

    pub fn add_annotation_with_stroke_width(
        &mut self,
        shape: AnnotationShape,
        stroke_width: f32,
    ) -> AnnotationId {
        let id = AnnotationId(self.next_id);
        self.next_id += 1;
        let annotation = Annotation {
            id,
            color: self.style.color,
            stroke_width,
            shape,
        };
        self.annotations.push(annotation.clone());
        self.history.push(EditCommand::Add(annotation));
        id
    }

    /// Records an interactive modification (move / resize / re-edit) onto the undo stack.
    pub fn commit_annotation_update(&mut self, before: Annotation, after: Annotation) -> bool {
        if before == after {
            return false;
        }
        if let Some(slot) = self.annotations.iter_mut().find(|a| a.id == after.id) {
            *slot = after.clone();
            self.history.push(EditCommand::Update { before, after });
            true
        } else {
            false
        }
    }

    /// Applies an in-place edit to annotation `id` and records an undo entry if it changed.
    pub fn update_annotation(&mut self, id: AnnotationId, f: impl FnOnce(&mut Annotation)) -> bool {
        let Some(before) = self.annotation(id).cloned() else {
            return false;
        };
        let mut after = before.clone();
        f(&mut after);
        self.commit_annotation_update(before, after)
    }

    pub fn remove_annotation(&mut self, id: AnnotationId) -> bool {
        self.history
            .remove_by_id(&mut self.annotations, id)
            .is_some()
    }

    /// Returns the index of the latest pixel-restore [`AnnotationShape::Eraser`] annotation, if any.
    pub fn last_eraser_index(&self) -> Option<usize> {
        self.annotations
            .iter()
            .rposition(|a| matches!(a.shape, AnnotationShape::Eraser { .. }))
    }

    /// Returns `true` when the document contains at least one pixel-restore eraser stroke.
    pub fn has_eraser_annotations(&self) -> bool {
        self.last_eraser_index().is_some()
    }

    /// Reverts the latest edit. Undoing a selection change writes the old rect into `selection`.
    pub fn undo(&mut self, selection: &mut Option<Rect>) -> bool {
        self.history.undo(&mut self.annotations, selection)
    }

    /// Re-applies the latest undone edit. Redoing a selection change writes the new rect into
    /// `selection`.
    pub fn redo(&mut self, selection: &mut Option<Rect>) -> bool {
        self.history.redo(&mut self.annotations, selection)
    }

    /// Records a finished move or resize of the capture selection on the undo stack. Returns
    /// `false`, recording nothing, when the rect did not change.
    pub fn record_selection_change(&mut self, before: Rect, after: Rect) -> bool {
        if before == after {
            return false;
        }
        self.history.push(EditCommand::Selection { before, after });
        true
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Returns `true` when any annotation requires a baked underlay canvas (Mosaic, Highlighter, Watermark, or Eraser).
    pub fn has_underlay_annotations(&self) -> bool {
        self.annotations.iter().any(|ann| {
            matches!(
                ann.shape,
                AnnotationShape::Mosaic { .. }
                    | AnnotationShape::MosaicBrush { .. }
                    | AnnotationShape::Highlighter { .. }
                    | AnnotationShape::Watermark { .. }
                    | AnnotationShape::Eraser { .. }
            )
        })
    }

    /// Bakes the first `count` annotations in strict chronological Z-order onto a clone of the
    /// SDR base image, invoking `custom` for `Text` and `Watermark` annotations so native fonts
    /// are composited in the exact right layer relative to any subsequent `Eraser` strokes.
    pub fn flatten_prefix_with(
        &self,
        count: usize,
        mut custom: impl FnMut(&mut RgbaImage, &Annotation),
    ) -> RgbaImage {
        let mut canvas = self.base_image.clone_sdr();
        let limit = count.min(self.annotations.len());
        for ann in &self.annotations[..limit] {
            Self::apply_single_annotation(&mut canvas, &self.base_image, ann, &mut custom);
        }
        canvas
    }

    /// Bakes all annotations onto a clone of the base image in strict chronological Z-order,
    /// invoking `custom` for `Text` and `Watermark` annotations.
    pub fn flatten_with(
        &self,
        mut custom: impl FnMut(&mut RgbaImage, &Annotation),
    ) -> RgbaImage {
        let mut canvas = self.base_image.clone();
        for ann in &self.annotations {
            Self::apply_single_annotation(&mut canvas, &self.base_image, ann, &mut custom);
        }
        canvas
    }

    /// Consumes the document and bakes all annotations in strict chronological Z-order (avoiding
    /// a base-image clone when no `Eraser` annotations are present), invoking `custom` for `Text`
    /// and `Watermark` annotations.
    pub fn into_flattened_with(
        mut self,
        mut custom: impl FnMut(&mut RgbaImage, &Annotation),
    ) -> RgbaImage {
        if !self.annotations.is_empty() {
            let base_ref = if self.has_eraser_annotations() {
                Some(self.base_image.clone_sdr())
            } else {
                None
            };
            for ann in &self.annotations {
                Self::apply_single_annotation_opt_base(
                    &mut self.base_image,
                    base_ref.as_ref(),
                    ann,
                    &mut custom,
                );
            }
        }
        self.base_image
    }

    /// Bakes Mosaic, MosaicBrush, and single-pass translucent Highlighter effects onto a clone of
    /// the base image for fast live canvas rendering (vector shapes, text, and watermarks render in `paint_custom`).
    pub fn flatten_mosaics_only(&self) -> RgbaImage {
        let mut canvas = self.base_image.clone_sdr();
        for ann in &self.annotations {
            match &ann.shape {
                AnnotationShape::Mosaic {
                    bounds,
                    block_size,
                    mode,
                } => {
                    apply_mosaic(&mut canvas, *bounds, *block_size, *mode);
                }
                AnnotationShape::MosaicBrush {
                    points,
                    block_size,
                    mode,
                } => {
                    apply_mosaic_brush(&mut canvas, points, ann.stroke_width, *block_size, *mode);
                }
                AnnotationShape::Highlighter { points } => {
                    draw_highlighter_polyline(&mut canvas, points, ann.stroke_width, ann.color);
                }
                _ => {}
            }
        }
        canvas
    }

    /// Bakes all raster/vector annotations onto a clone of the base image for PNG export / clipboard / pinning.
    ///
    /// Note: Text and Watermark glyphs are additionally composited via `seepui_app`'s native font
    /// offscreen rasterizer so CJK/Latin/rotated watermarks match the live canvas pixel-for-pixel.
    /// Consumes the document and bakes all raster/vector annotations directly onto its owned
    /// base image in-place (zero base-image clone), returning `(canvas, annotations)`.
    pub fn into_flattened(mut self) -> (RgbaImage, Vec<Annotation>) {
        if !self.annotations.is_empty() {
            let base_ref = if self.has_eraser_annotations() {
                Some(self.base_image.clone_sdr())
            } else {
                None
            };
            for ann in &self.annotations {
                Self::apply_single_annotation_opt_base(
                    &mut self.base_image,
                    base_ref.as_ref(),
                    ann,
                    &mut |_, _| {},
                );
            }
        }
        (self.base_image, self.annotations)
    }

    pub fn flatten(&self) -> RgbaImage {
        let mut canvas = self.base_image.clone();
        for ann in &self.annotations {
            Self::apply_single_annotation(&mut canvas, &self.base_image, ann, &mut |_, _| {});
        }
        canvas
    }

    fn apply_single_annotation(
        canvas: &mut RgbaImage,
        base: &RgbaImage,
        ann: &Annotation,
        custom: &mut impl FnMut(&mut RgbaImage, &Annotation),
    ) {
        Self::apply_single_annotation_opt_base(canvas, Some(base), ann, custom);
    }

    fn apply_single_annotation_opt_base(
        canvas: &mut RgbaImage,
        base: Option<&RgbaImage>,
        ann: &Annotation,
        custom: &mut impl FnMut(&mut RgbaImage, &Annotation),
    ) {
        match &ann.shape {
            AnnotationShape::Mosaic {
                bounds,
                block_size,
                mode,
            } => apply_mosaic(canvas, *bounds, *block_size, *mode),
            AnnotationShape::MosaicBrush {
                points,
                block_size,
                mode,
            } => {
                apply_mosaic_brush(canvas, points, ann.stroke_width, *block_size, *mode);
            }
            AnnotationShape::Highlighter { points } => {
                draw_highlighter_polyline(canvas, points, ann.stroke_width, ann.color);
            }
            AnnotationShape::Line { start, end } => {
                draw_thick_line(canvas, *start, *end, ann.stroke_width, ann.color);
            }
            AnnotationShape::Arrow {
                start,
                end,
                head_length,
            } => {
                let (left, notch, right) =
                    Annotation::arrow_head_polygon(*start, *end, *head_length);
                if start.distance_to(*end) > *head_length * 0.65 {
                    draw_thick_line(canvas, *start, notch, ann.stroke_width, ann.color);
                }
                draw_filled_triangle(canvas, *end, left, notch, ann.color);
                draw_filled_triangle(canvas, *end, notch, right, ann.color);
            }
            AnnotationShape::Rectangle { bounds, filled, .. } => {
                draw_rect(canvas, *bounds, ann.stroke_width, ann.color, *filled);
            }
            AnnotationShape::Ellipse { bounds, filled } => {
                draw_ellipse(canvas, *bounds, ann.stroke_width, ann.color, *filled);
            }
            AnnotationShape::Brush { points } => {
                if points.len() == 1 {
                    draw_disc(canvas, points[0], ann.stroke_width * 0.5, ann.color);
                } else {
                    for seg in points.windows(2) {
                        draw_thick_line(canvas, seg[0], seg[1], ann.stroke_width, ann.color);
                    }
                }
            }
            AnnotationShape::Eraser { points } => {
                if let Some(base) = base {
                    restore_eraser_polyline(canvas, base, points, ann.stroke_width);
                }
            }
            AnnotationShape::Text { .. } | AnnotationShape::Watermark { .. } => {
                custom(canvas, ann);
            }
        }
    }
}

/// Restores original pixels from `base` onto `canvas` along the capsule segment `a..=b` with
/// diameter `width` (smooth 1px anti-aliased edge), used both for live eraser dragging and export.
pub fn restore_eraser_segment(
    canvas: &mut RgbaImage,
    base: &RgbaImage,
    a: Point,
    b: Point,
    width: f32,
) {
    let w = canvas.width().min(base.width());
    let h = canvas.height().min(base.height());
    if w == 0 || h == 0 {
        return;
    }
    let radius = (width * 0.5).max(1.5);
    let aa_pad = radius + 1.0;

    let x0 = (a.x.min(b.x) - aa_pad).floor().max(0.0) as u32;
    let y0 = (a.y.min(b.y) - aa_pad).floor().max(0.0) as u32;
    let x1 = ((a.x.max(b.x) + aa_pad).ceil().max(0.0) as u32).min(w);
    let y1 = ((a.y.max(b.y) + aa_pad).ceil().max(0.0) as u32).min(h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len2 = abx * abx + aby * aby;
    let stride = canvas.width() as usize * 4;
    let base_stride = base.width() as usize * 4;
    let dst = canvas.as_bytes_mut();
    let src = base.as_bytes();

    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let dst_row = py as usize * stride;
        let src_row = py as usize * base_stride;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let dist = if len2 <= 1e-6 {
                (fx - a.x).hypot(fy - a.y)
            } else {
                let t = (((fx - a.x) * abx + (fy - a.y) * aby) / len2).clamp(0.0, 1.0);
                let qx = a.x + abx * t;
                let qy = a.y + aby * t;
                (fx - qx).hypot(fy - qy)
            };
            let cov = (radius + 0.5 - dist).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let di = dst_row + px as usize * 4;
            let si = src_row + px as usize * 4;
            if cov >= 1.0 {
                dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
            } else {
                let inv = 1.0 - cov;
                for c in 0..4 {
                    dst[di + c] = (f32::from(dst[di + c]) * inv + f32::from(src[si + c]) * cov)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

fn restore_eraser_polyline(
    canvas: &mut RgbaImage,
    base: &RgbaImage,
    points: &[Point],
    width: f32,
) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        restore_eraser_segment(canvas, base, points[0], points[0], width);
    } else {
        for seg in points.windows(2) {
            restore_eraser_segment(canvas, base, seg[0], seg[1], width);
        }
    }
}

/// Renders a single fluorescent highlighter stroke with a tight coverage mask so overlapping
/// joints within one stroke never darken or blotch, preserving crisp underlying text readability.
fn draw_highlighter_polyline(img: &mut RgbaImage, points: &[Point], width: f32, color: RgbaColor) {
    if points.is_empty() || img.width() == 0 || img.height() == 0 {
        return;
    }
    let radius = (width * 0.5).max(1.5);
    let aa_pad = radius + 1.5;

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in points {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }

    let x0 = (min_x - aa_pad).floor().max(0.0) as u32;
    let y0 = (min_y - aa_pad).floor().max(0.0) as u32;
    let x1 = ((max_x + aa_pad).ceil().max(0.0) as u32).min(img.width());
    let y1 = ((max_y + aa_pad).ceil().max(0.0) as u32).min(img.height());
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let mask_w = (x1 - x0) as usize;
    let mask_h = (y1 - y0) as usize;
    let mut coverage = vec![0u8; mask_w * mask_h];

    let stamp_segment = |a: Point, b: Point, cov: &mut [u8]| {
        let sx0 = (a.x.min(b.x) - aa_pad).floor().max(x0 as f32) as u32;
        let sy0 = (a.y.min(b.y) - aa_pad).floor().max(y0 as f32) as u32;
        let sx1 = ((a.x.max(b.x) + aa_pad).ceil() as u32).min(x1);
        let sy1 = ((a.y.max(b.y) + aa_pad).ceil() as u32).min(y1);
        let abx = b.x - a.x;
        let aby = b.y - a.y;
        let len2 = abx * abx + aby * aby;
        for py in sy0..sy1 {
            let fy = py as f32 + 0.5;
            let row = (py - y0) as usize * mask_w;
            for px in sx0..sx1 {
                let fx = px as f32 + 0.5;
                let dist = if len2 <= 1e-6 {
                    (fx - a.x).hypot(fy - a.y)
                } else {
                    let t = (((fx - a.x) * abx + (fy - a.y) * aby) / len2).clamp(0.0, 1.0);
                    let qx = a.x + abx * t;
                    let qy = a.y + aby * t;
                    (fx - qx).hypot(fy - qy)
                };
                if dist < radius + 1.0 {
                    let c = ((radius + 0.5 - dist).clamp(0.0, 1.0) * 255.0).round() as u8;
                    let idx = row + (px - x0) as usize;
                    if c > cov[idx] {
                        cov[idx] = c;
                    }
                }
            }
        }
    };

    if points.len() == 1 {
        stamp_segment(points[0], points[0], &mut coverage);
    } else {
        for seg in points.windows(2) {
            stamp_segment(seg[0], seg[1], &mut coverage);
        }
    }

    let base_alpha = (f32::from(color.a) / 255.0) * HIGHLIGHTER_ALPHA;
    for my in 0..mask_h {
        let py = y0 + my as u32;
        let row = my * mask_w;
        for mx in 0..mask_w {
            let c = coverage[row + mx];
            if c == 0 {
                continue;
            }
            let alpha = (base_alpha * (f32::from(c) / 255.0) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            if alpha > 0 {
                img.blend_pixel(
                    x0 + mx as u32,
                    py,
                    RgbaColor::new(color.r, color.g, color.b, alpha),
                );
            }
        }
    }
}

fn draw_filled_triangle(img: &mut RgbaImage, a: Point, b: Point, c: Point, color: RgbaColor) {
    let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as u32;
    let max_x = (a.x.max(b.x).max(c.x).ceil().max(0.0) as u32).min(img.width());
    let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as u32;
    let max_y = (a.y.max(b.y).max(c.y).ceil().max(0.0) as u32).min(img.height());
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let edge = |p0: Point, p1: Point, px: f32, py: f32| -> f32 {
        (px - p0.x) * (p1.y - p0.y) - (py - p0.y) * (p1.x - p0.x)
    };
    let area = edge(a, b, c.x, c.y);
    if area.abs() <= 1e-4 {
        return;
    }

    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        for x in min_x..max_x {
            let px = x as f32 + 0.5;
            let e0 = edge(a, b, px, py);
            let e1 = edge(b, c, px, py);
            let e2 = edge(c, a, px, py);
            let inside = if area > 0.0 {
                e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0
            } else {
                e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0
            };
            if inside {
                img.blend_pixel(x, y, color);
            }
        }
    }
}

fn draw_disc(img: &mut RgbaImage, center: Point, radius: f32, color: RgbaColor) {
    let r = radius.max(0.5);
    let min_x = (center.x - r).floor().max(0.0) as u32;
    let max_x = ((center.x + r).ceil() as u32).min(img.width().saturating_sub(1));
    let min_y = (center.y - r).floor().max(0.0) as u32;
    let max_y = ((center.y + r).ceil() as u32).min(img.height().saturating_sub(1));
    let r2 = r * r;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 + 0.5 - center.x;
            let dy = y as f32 + 0.5 - center.y;
            if dx * dx + dy * dy <= r2 {
                img.blend_pixel(x, y, color);
            }
        }
    }
}

fn draw_thick_line(img: &mut RgbaImage, start: Point, end: Point, width: f32, color: RgbaColor) {
    let steps = start.distance_to(end).ceil().max(1.0) as u32;
    let radius = (width * 0.5).max(0.5);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let p = Point::new(
            start.x + (end.x - start.x) * t,
            start.y + (end.y - start.y) * t,
        );
        draw_disc(img, p, radius, color);
    }
}

fn draw_rect(img: &mut RgbaImage, rect: Rect, stroke: f32, color: RgbaColor, filled: bool) {
    if filled {
        let min_x = rect.x.floor().max(0.0) as u32;
        let max_x = (rect.right().ceil() as u32).min(img.width());
        let min_y = rect.y.floor().max(0.0) as u32;
        let max_y = (rect.bottom().ceil() as u32).min(img.height());
        for y in min_y..max_y {
            for x in min_x..max_x {
                img.blend_pixel(x, y, color);
            }
        }
    } else {
        let tl = Point::new(rect.x, rect.y);
        let tr = Point::new(rect.right(), rect.y);
        let br = Point::new(rect.right(), rect.bottom());
        let bl = Point::new(rect.x, rect.bottom());
        draw_thick_line(img, tl, tr, stroke, color);
        draw_thick_line(img, tr, br, stroke, color);
        draw_thick_line(img, br, bl, stroke, color);
        draw_thick_line(img, bl, tl, stroke, color);
    }
}

fn draw_ellipse(img: &mut RgbaImage, rect: Rect, stroke: f32, color: RgbaColor, filled: bool) {
    let rx = (rect.width * 0.5).max(1.0);
    let ry = (rect.height * 0.5).max(1.0);
    let c = rect.center();
    if filled {
        let min_x = rect.x.floor().max(0.0) as u32;
        let max_x = (rect.right().ceil() as u32).min(img.width());
        let min_y = rect.y.floor().max(0.0) as u32;
        let max_y = (rect.bottom().ceil() as u32).min(img.height());
        for y in min_y..max_y {
            for x in min_x..max_x {
                let nx = (x as f32 + 0.5 - c.x) / rx;
                let ny = (y as f32 + 0.5 - c.y) / ry;
                if nx * nx + ny * ny <= 1.0 {
                    img.blend_pixel(x, y, color);
                }
            }
        }
    } else {
        let segments = ((rx + ry) * 2.0).ceil().clamp(24.0, 360.0) as u32;
        let radius = (stroke * 0.5).max(0.5);
        for i in 0..segments {
            let theta = (i as f32 / segments as f32) * std::f32::consts::TAU;
            let p = Point::new(c.x + rx * theta.cos(), c.y + ry * theta.sin());
            draw_disc(img, p, radius, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::MosaicMode;

    #[test]
    fn undo_redo_and_flatten_work() {
        let base = RgbaImage::filled(64, 64, RgbaColor::WHITE);
        let mut doc = EditorDocument::new(base);
        doc.set_active_tool(ToolKind::Rectangle);
        doc.add_annotation(AnnotationShape::Rectangle {
            bounds: Rect::new(8.0, 8.0, 24.0, 24.0),
            corner_radius: 0.0,
            filled: true,
        });
        doc.add_annotation(AnnotationShape::Mosaic {
            bounds: Rect::new(4.0, 4.0, 16.0, 16.0),
            block_size: 4,
            mode: MosaicMode::Pixelate,
        });
        assert_eq!(doc.annotations().len(), 2);
        assert!(doc.undo(&mut None));
        assert_eq!(doc.annotations().len(), 1);
        assert!(doc.redo(&mut None));
        assert_eq!(doc.annotations().len(), 2);

        let flattened = doc.flatten();
        assert_eq!(flattened.get_pixel(20, 20), Some(RgbaColor::RED));
    }

    #[test]
    fn highlighter_single_pass_is_uniform_and_undoable() {
        let base = RgbaImage::filled(64, 64, RgbaColor::WHITE);
        let mut doc = EditorDocument::new(base);
        doc.set_active_tool(ToolKind::Highlighter);
        // Back-and-forth overlapping polyline in a single stroke must blend uniformly once.
        doc.add_annotation(AnnotationShape::Highlighter {
            points: vec![
                Point::new(10.0, 32.0),
                Point::new(50.0, 32.0),
                Point::new(10.0, 32.0),
            ],
        });
        let baked = doc.flatten_mosaics_only();
        let px_mid = baked.get_pixel(30, 32).unwrap();
        let px_left = baked.get_pixel(16, 32).unwrap();
        assert_eq!(px_mid, px_left);
        assert_ne!(px_mid, RgbaColor::WHITE);
        assert!(px_mid.r > 240 && px_mid.g > 220 && px_mid.b < 200);

        assert!(doc.undo(&mut None));
        assert_eq!(
            doc.flatten_mosaics_only().get_pixel(30, 32),
            Some(RgbaColor::WHITE)
        );
    }

    #[test]
    fn watermark_annotation_supports_undo_and_single_hit_test() {
        let base = RgbaImage::filled(128, 128, RgbaColor::BLACK);
        let mut doc = EditorDocument::new(base);
        doc.set_active_tool(ToolKind::Watermark);
        let tiled_id = doc.add_annotation(AnnotationShape::Watermark {
            bounds: Rect::new(0.0, 0.0, 128.0, 128.0),
            text: "SeePUI".into(),
            font_size: 24.0,
            opacity: 0.3,
            angle_deg: -28.0,
            tiled: true,
        });
        // Tiled watermarks should never steal clicks from other annotations.
        assert_eq!(doc.hit_test_annotation(Point::new(64.0, 64.0), 4.0), None);
        assert!(doc.annotation(tiled_id).is_some());

        let single_id = doc.add_annotation(AnnotationShape::Watermark {
            bounds: Rect::new(20.0, 20.0, 80.0, 32.0),
            text: "Draft".into(),
            font_size: 20.0,
            opacity: 0.4,
            angle_deg: 0.0,
            tiled: false,
        });
        assert_eq!(
            doc.hit_test_annotation(Point::new(40.0, 30.0), 4.0),
            Some(single_id)
        );
        assert!(doc.undo(&mut None));
        assert!(doc.annotation(single_id).is_none());
    }

    #[test]
    fn arrow_default_thickness_is_seven_and_mosaic_brush_pixelates() {
        let mut base = RgbaImage::filled(48, 48, RgbaColor::WHITE);
        for y in 0..48 {
            for x in 0..24 {
                base.set_pixel(x, y, RgbaColor::BLACK);
            }
        }
        let mut doc = EditorDocument::new(base);
        doc.set_active_tool(ToolKind::Arrow);
        assert_eq!(doc.style.stroke_width, 7.0);

        doc.set_active_tool(ToolKind::Brush);
        doc.update_active_style(|s| {
            s.brush_mosaic = true;
            s.stroke_width = 10.0;
        });
        doc.add_annotation(AnnotationShape::MosaicBrush {
            points: vec![Point::new(24.0, 12.0), Point::new(24.0, 36.0)],
            block_size: 8,
            mode: MosaicMode::Pixelate,
        });

        let baked = doc.flatten_mosaics_only();
        assert_eq!(baked.width(), 48);
        assert!(doc.can_undo());
        assert!(doc.undo(&mut None));
        assert!(!doc.can_undo());
    }

    #[test]
    fn per_tool_styles_are_preserved_across_tool_switches() {
        let base = RgbaImage::filled(32, 32, RgbaColor::WHITE);
        let mut doc = EditorDocument::new(base);
        doc.set_active_tool(ToolKind::Arrow);
        doc.update_active_style(|s| {
            s.color = RgbaColor::BLUE;
            s.stroke_width = 9.0;
        });
        doc.set_active_tool(ToolKind::Brush);
        doc.update_active_style(|s| {
            s.color = RgbaColor::GREEN;
            s.stroke_width = 11.0;
        });

        doc.set_active_tool(ToolKind::Arrow);
        assert_eq!(doc.style.color, RgbaColor::BLUE);
        assert_eq!(doc.style.stroke_width, 9.0);

        doc.set_active_tool(ToolKind::Brush);
        assert_eq!(doc.style.color, RgbaColor::GREEN);
        assert_eq!(doc.style.stroke_width, 11.0);
    }

    #[test]
    fn hit_test_and_secondary_edit_with_undo() {
        let base = RgbaImage::filled(200, 200, RgbaColor::WHITE);
        let mut doc = EditorDocument::new(base);
        doc.set_active_tool(ToolKind::Rectangle);
        let id = doc.add_annotation(AnnotationShape::Rectangle {
            bounds: Rect::new(20.0, 20.0, 80.0, 60.0),
            corner_radius: 0.0,
            filled: false,
        });

        assert_eq!(
            doc.hit_test_annotation(Point::new(50.0, 20.0), 6.0),
            Some(id)
        );
        assert_eq!(doc.hit_test_annotation(Point::new(60.0, 50.0), 4.0), None);

        assert!(doc.update_annotation(id, |a| {
            a.translate(30.0, 15.0);
            a.color = RgbaColor::BLUE;
        }));
        assert_eq!(
            doc.annotation(id).and_then(Annotation::box_bounds),
            Some(Rect::new(50.0, 35.0, 80.0, 60.0))
        );
        assert_eq!(doc.annotation(id).map(|a| a.color), Some(RgbaColor::BLUE));

        assert!(doc.undo(&mut None));
        assert_eq!(
            doc.annotation(id).and_then(Annotation::box_bounds),
            Some(Rect::new(20.0, 20.0, 80.0, 60.0))
        );
        assert_eq!(doc.annotation(id).map(|a| a.color), Some(RgbaColor::RED));
    }

    #[test]
    fn selection_changes_undo_in_order_with_annotation_edits() {
        let base = RgbaImage::filled(200, 200, RgbaColor::WHITE);
        let mut doc = EditorDocument::new(base);
        let first = Rect::new(10.0, 10.0, 100.0, 80.0);
        let moved = Rect::new(40.0, 30.0, 100.0, 80.0);
        let resized = Rect::new(40.0, 30.0, 140.0, 120.0);

        doc.set_active_tool(ToolKind::Rectangle);
        let id = doc.add_annotation(AnnotationShape::Rectangle {
            bounds: Rect::new(20.0, 20.0, 30.0, 30.0),
            corner_radius: 0.0,
            filled: false,
        });
        assert!(doc.record_selection_change(first, moved));
        assert!(!doc.record_selection_change(moved, moved));
        assert!(doc.record_selection_change(moved, resized));
        // The app's selection sits at the last recorded rect.
        let mut selection = Some(resized);

        // Undo walks back resize, move, then the rectangle.
        assert!(doc.undo(&mut selection));
        assert_eq!(selection, Some(moved));
        assert!(doc.annotation(id).is_some());
        assert!(doc.undo(&mut selection));
        assert_eq!(selection, Some(first));
        assert!(doc.annotation(id).is_some());
        assert!(doc.undo(&mut selection));
        assert_eq!(selection, Some(first));
        assert!(doc.annotation(id).is_none());
        assert!(!doc.undo(&mut selection));

        // Redo replays them forward.
        assert!(doc.redo(&mut selection));
        assert!(doc.annotation(id).is_some());
        assert_eq!(selection, Some(first));
        assert!(doc.redo(&mut selection));
        assert_eq!(selection, Some(moved));
        assert!(doc.redo(&mut selection));
        assert_eq!(selection, Some(resized));
        assert!(!doc.redo(&mut selection));

        // A new selection change after an undo drops the redo branch.
        assert!(doc.undo(&mut selection));
        assert_eq!(selection, Some(moved));
        let other = Rect::new(0.0, 0.0, 50.0, 50.0);
        selection = Some(other);
        assert!(doc.record_selection_change(moved, other));
        assert!(!doc.can_redo());
        assert!(doc.undo(&mut selection));
        assert_eq!(selection, Some(moved));
    }

    #[test]
    fn eraser_restores_only_swept_pixels_and_preserves_z_order_with_undo() {
        // Build a base image with distinct pixel colors so mosaic averaging changes them visibly.
        let mut base = RgbaImage::filled(120, 80, RgbaColor::WHITE);
        for y in 0..80 {
            for x in 0..120 {
                let c = if (x + y) % 2 == 0 {
                    RgbaColor::rgb(240, 20, 20)
                } else {
                    RgbaColor::rgb(20, 20, 240)
                };
                base.set_pixel(x, y, c);
            }
        }
        let orig_erased_px = base.get_pixel(30, 40).unwrap();
        let orig_kept_px = base.get_pixel(90, 40).unwrap();

        let mut doc = EditorDocument::new(base);
        // 1. Add a Mosaic region covering (10..110, 10..70).
        doc.set_active_tool(ToolKind::Mosaic);
        doc.add_annotation(AnnotationShape::Mosaic {
            bounds: Rect::new(10.0, 10.0, 100.0, 60.0),
            block_size: 16,
            mode: MosaicMode::Pixelate,
        });
        let before_erase = doc.flatten();
        assert_ne!(before_erase.get_pixel(30, 40).unwrap(), orig_erased_px);
        assert_ne!(before_erase.get_pixel(90, 40).unwrap(), orig_kept_px);

        // 2. Sweep the Eraser only over the left portion around (30, 40).
        doc.set_active_tool(ToolKind::Eraser);
        doc.update_active_style(|s| s.stroke_width = 20.0);
        doc.add_annotation(AnnotationShape::Eraser {
            points: vec![Point::new(25.0, 40.0), Point::new(35.0, 40.0)],
        });

        // 3. Draw a green line AFTER the eraser over (30, 40) to verify Z-order.
        doc.set_active_tool(ToolKind::Line);
        doc.update_active_style(|s| {
            s.color = RgbaColor::GREEN;
            s.stroke_width = 4.0;
        });
        doc.add_annotation(AnnotationShape::Line {
            start: Point::new(20.0, 40.0),
            end: Point::new(40.0, 40.0),
        });

        let after_all = doc.flatten();
        // Pixel on the green line (30, 40) is green (drawn after eraser).
        assert_eq!(after_all.get_pixel(30, 40).unwrap(), RgbaColor::GREEN);
        // Pixel inside eraser radius but off the green line (30, 46) is restored to original base!
        assert_eq!(
            after_all.get_pixel(30, 46).unwrap(),
            doc.base_image().get_pixel(30, 46).unwrap()
        );
        // Pixel far from eraser (90, 40) stays mosaicked!
        assert_ne!(after_all.get_pixel(90, 40).unwrap(), orig_kept_px);

        // Undo green line -> (30, 40) is now restored to original base pixel.
        assert!(doc.undo(&mut None));
        assert_eq!(doc.flatten().get_pixel(30, 40).unwrap(), orig_erased_px);

        // Undo eraser -> (30, 40) is mosaicked again.
        assert!(doc.undo(&mut None));
        assert_ne!(doc.flatten().get_pixel(30, 40).unwrap(), orig_erased_px);
    }
}
