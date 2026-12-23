use seepui_core::{Point, Rect, RgbaColor};
use serde::{Deserialize, Serialize};

use crate::tool::ToolKind;

/// Monotonically increasing annotation identifier within an [`crate::EditorDocument`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnnotationId(pub u64);

/// Mosaic rendering mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MosaicMode {
    Pixelate,
    Blur,
}

/// Vector/effect annotation shape stored in image pixel coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnnotationShape {
    /// Straight line (can snap horizontally/vertically when Shift is held).
    Line { start: Point, end: Point },
    /// Circle or ellipse inscribed within `bounds`.
    Ellipse { bounds: Rect, filled: bool },
    /// Axis-aligned rectangle with optional corner radius.
    Rectangle {
        bounds: Rect,
        corner_radius: f32,
        filled: bool,
    },
    /// Directional arrow from `start` to `end`.
    Arrow {
        start: Point,
        end: Point,
        head_length: f32,
    },
    /// Freehand color brush path.
    Brush { points: Vec<Point> },
    /// Freehand pixel-restore eraser path that restores swept pixels back to the base screenshot.
    Eraser { points: Vec<Point> },
    /// Wide translucent fluorescent highlighter stroke (rendered single-pass with no overlap darkening).
    Highlighter { points: Vec<Point> },
    /// Freehand mosaic brush path (pixelates/blurs along `points` with width `stroke_width`).
    MosaicBrush {
        points: Vec<Point>,
        block_size: u32,
        mode: MosaicMode,
    },
    /// Rectangular pixelation or blur mosaic region.
    Mosaic {
        bounds: Rect,
        block_size: u32,
        mode: MosaicMode,
    },
    /// Text callout placed at `origin`.
    Text {
        origin: Point,
        content: String,
        font_size: f32,
        background: Option<RgbaColor>,
    },
    /// Tiled diagonal or single-position text watermark rendered inside `bounds`.
    Watermark {
        bounds: Rect,
        text: String,
        font_size: f32,
        opacity: f32,
        angle_deg: f32,
        tiled: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: AnnotationId,
    pub color: RgbaColor,
    pub stroke_width: f32,
    pub shape: AnnotationShape,
}

impl Annotation {
    /// Returns the matching [`ToolKind`] for this annotation's shape.
    pub fn tool_kind(&self) -> ToolKind {
        match &self.shape {
            AnnotationShape::Line { .. } => ToolKind::Line,
            AnnotationShape::Ellipse { .. } => ToolKind::Ellipse,
            AnnotationShape::Rectangle { .. } => ToolKind::Rectangle,
            AnnotationShape::Arrow { .. } => ToolKind::Arrow,
            AnnotationShape::Brush { .. } | AnnotationShape::MosaicBrush { .. } => ToolKind::Brush,
            AnnotationShape::Eraser { .. } => ToolKind::Eraser,
            AnnotationShape::Highlighter { .. } => ToolKind::Highlighter,
            AnnotationShape::Mosaic { .. } => ToolKind::Mosaic,
            AnnotationShape::Text { .. } => ToolKind::Text,
            AnnotationShape::Watermark { .. } => ToolKind::Watermark,
        }
    }

    /// Returns whether this annotation modifies the baked underlay image layer (mosaic or highlighter).
    /// Returns whether this annotation modifies the baked underlay image layer
    /// (mosaic, mosaic brush, highlighter, or watermark).
    pub fn is_mosaic_effect(&self) -> bool {
        matches!(
            self.shape,
            AnnotationShape::Mosaic { .. }
                | AnnotationShape::MosaicBrush { .. }
                | AnnotationShape::Highlighter { .. }
                | AnnotationShape::Watermark { .. }
                | AnnotationShape::Eraser { .. }
        )
    }

    /// Computes an approximate axis-aligned bounding box in image pixel space.
    pub fn bounding_rect(&self) -> Rect {
        match &self.shape {
            AnnotationShape::Line { start, end } | AnnotationShape::Arrow { start, end, .. } => {
                Rect::from_points(*start, *end).expand(self.stroke_width)
            }
            AnnotationShape::Ellipse { bounds, .. }
            | AnnotationShape::Rectangle { bounds, .. }
            | AnnotationShape::Mosaic { bounds, .. } => bounds.expand(self.stroke_width),
            AnnotationShape::Watermark { bounds, .. } => *bounds,
            AnnotationShape::Brush { points }
            | AnnotationShape::Eraser { points }
            | AnnotationShape::Highlighter { points }
            | AnnotationShape::MosaicBrush { points, .. } => {
                if points.is_empty() {
                    return Rect::default();
                }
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
                let pad = match &self.shape {
                    AnnotationShape::MosaicBrush { block_size, .. } => {
                        (self.stroke_width * 1.2).max(*block_size as f32)
                    }
                    AnnotationShape::Highlighter { .. } => self.stroke_width * 0.65,
                    _ => self.stroke_width,
                };
                Rect::new(min_x, min_y, max_x - min_x, max_y - min_y).expand(pad)
            }
            AnnotationShape::Text {
                origin,
                content,
                font_size,
                ..
            } => {
                let mut max_line_units = 1.0_f32;
                let mut line_count = 0usize;
                for line in content.split('\n') {
                    line_count += 1;
                    let units: f32 = line
                        .chars()
                        .map(|c| if c.is_ascii() { 0.62 } else { 1.05 })
                        .sum();
                    max_line_units = max_line_units.max(units);
                }
                let lines = line_count.max(1) as f32;
                let width = (max_line_units * *font_size).max(*font_size);
                let height = lines * (*font_size * 1.32);
                Rect::new(origin.x, origin.y, width, height)
            }
        }
    }

    /// Returns `(start, end)` endpoints if this annotation is a `Line` or `Arrow`.
    pub fn endpoint_handles(&self) -> Option<(Point, Point)> {
        match &self.shape {
            AnnotationShape::Line { start, end } | AnnotationShape::Arrow { start, end, .. } => {
                Some((*start, *end))
            }
            _ => None,
        }
    }

    /// Returns the editable bounding box for box-based shapes (`Rectangle`, `Ellipse`, `Mosaic`, single `Watermark`).
    pub fn box_bounds(&self) -> Option<Rect> {
        match &self.shape {
            AnnotationShape::Rectangle { bounds, .. }
            | AnnotationShape::Ellipse { bounds, .. }
            | AnnotationShape::Mosaic { bounds, .. } => Some(*bounds),
            AnnotationShape::Watermark {
                bounds,
                tiled: false,
                ..
            } => Some(*bounds),
            _ => None,
        }
    }

    /// Updates either the `start` (`is_end == false`) or `end` (`is_end == true`) endpoint.
    pub fn set_endpoint(&mut self, is_end: bool, pt: Point) {
        match &mut self.shape {
            AnnotationShape::Line { start, end } | AnnotationShape::Arrow { start, end, .. } => {
                if is_end {
                    *end = pt;
                } else {
                    *start = pt;
                }
            }
            _ => {}
        }
    }

    /// Updates the bounding box for `Rectangle`, `Ellipse`, `Mosaic`, or single `Watermark` annotations.
    pub fn set_box_bounds(&mut self, next: Rect) {
        match &mut self.shape {
            AnnotationShape::Rectangle { bounds, .. }
            | AnnotationShape::Ellipse { bounds, .. }
            | AnnotationShape::Mosaic { bounds, .. }
            | AnnotationShape::Watermark { bounds, .. } => {
                *bounds = next;
            }
            _ => {}
        }
    }

    /// Translates the annotation by `(dx, dy)` in image pixel space.
    pub fn translate(&mut self, dx: f32, dy: f32) {
        match &mut self.shape {
            AnnotationShape::Line { start, end } | AnnotationShape::Arrow { start, end, .. } => {
                start.x += dx;
                start.y += dy;
                end.x += dx;
                end.y += dy;
            }
            AnnotationShape::Rectangle { bounds, .. }
            | AnnotationShape::Ellipse { bounds, .. }
            | AnnotationShape::Mosaic { bounds, .. }
            | AnnotationShape::Watermark { bounds, .. } => {
                bounds.x += dx;
                bounds.y += dy;
            }
            AnnotationShape::Brush { points }
            | AnnotationShape::Eraser { points }
            | AnnotationShape::Highlighter { points }
            | AnnotationShape::MosaicBrush { points, .. } => {
                for p in points {
                    p.x += dx;
                    p.y += dy;
                }
            }
            AnnotationShape::Text { origin, .. } => {
                origin.x += dx;
                origin.y += dy;
            }
        }
    }

    /// Tests whether `pt` hits this annotation within `tolerance` image pixels.
    pub fn hit_test(&self, pt: Point, tolerance: f32) -> bool {
        let hit_r = (self.stroke_width * 0.5 + tolerance).max(tolerance);
        match &self.shape {
            AnnotationShape::Line { start, end } => {
                point_to_segment_distance(pt, *start, *end) <= hit_r
            }
            AnnotationShape::Arrow {
                start,
                end,
                head_length,
            } => {
                if point_to_segment_distance(pt, *start, *end) <= hit_r {
                    return true;
                }
                let (left, right) = Self::arrow_head_points(*start, *end, *head_length);
                point_to_segment_distance(pt, *end, left) <= hit_r
                    || point_to_segment_distance(pt, *end, right) <= hit_r
            }
            AnnotationShape::Rectangle { bounds, filled, .. } => {
                if *filled {
                    bounds.expand(tolerance).contains(pt)
                } else {
                    let outer = bounds.expand(hit_r);
                    if !outer.contains(pt) {
                        return false;
                    }
                    let inner_w = bounds.width - hit_r * 2.0;
                    let inner_h = bounds.height - hit_r * 2.0;
                    if inner_w > 0.0 && inner_h > 0.0 {
                        let inner = Rect::new(bounds.x + hit_r, bounds.y + hit_r, inner_w, inner_h);
                        !inner.contains(pt)
                    } else {
                        true
                    }
                }
            }
            AnnotationShape::Ellipse { bounds, filled } => {
                let rx = (bounds.width * 0.5).max(1.0);
                let ry = (bounds.height * 0.5).max(1.0);
                let c = bounds.center();
                let dx = pt.x - c.x;
                let dy = pt.y - c.y;
                if *filled {
                    let nx = dx / (rx + tolerance);
                    let ny = dy / (ry + tolerance);
                    nx * nx + ny * ny <= 1.0
                } else {
                    let ox = dx / (rx + hit_r);
                    let oy = dy / (ry + hit_r);
                    if ox * ox + oy * oy > 1.0 {
                        return false;
                    }
                    let ix_r = rx - hit_r;
                    let iy_r = ry - hit_r;
                    if ix_r > 0.0 && iy_r > 0.0 {
                        let ix = dx / ix_r;
                        let iy = dy / iy_r;
                        ix * ix + iy * iy >= 1.0
                    } else {
                        true
                    }
                }
            }
            AnnotationShape::Brush { points } | AnnotationShape::Highlighter { points } => {
                if points.is_empty() {
                    return false;
                }
                if points.len() == 1 {
                    return pt.distance_to(points[0]) <= hit_r;
                }
                points
                    .windows(2)
                    .any(|seg| point_to_segment_distance(pt, seg[0], seg[1]) <= hit_r)
            }
            AnnotationShape::MosaicBrush {
                points, block_size, ..
            } => {
                if points.is_empty() {
                    return false;
                }
                let r = (self.stroke_width * 1.2).max(*block_size as f32 * 0.6) + tolerance;
                if points.len() == 1 {
                    return pt.distance_to(points[0]) <= r;
                }
                points
                    .windows(2)
                    .any(|seg| point_to_segment_distance(pt, seg[0], seg[1]) <= r)
            }
            AnnotationShape::Mosaic { bounds, .. } => bounds.expand(tolerance).contains(pt),
            AnnotationShape::Text { .. } => self.bounding_rect().expand(tolerance).contains(pt),
            AnnotationShape::Watermark { bounds, tiled, .. } => {
                if *tiled {
                    false
                } else {
                    bounds.expand(tolerance).contains(pt)
                }
            }
            AnnotationShape::Eraser { .. } => false,
        }
    }

    /// Computes the `(left_wing, notch, right_wing)` points for a bold solid arrowhead pointing to `end`.
    pub fn arrow_head_polygon(start: Point, end: Point, head_length: f32) -> (Point, Point, Point) {
        let angle = (end.y - start.y).atan2(end.x - start.x);
        let spread = 0.56_f32; // ~32° half-angle for a crisp, prominent arrowhead
        let left = Point::new(
            end.x - head_length * (angle - spread).cos(),
            end.y - head_length * (angle - spread).sin(),
        );
        let right = Point::new(
            end.x - head_length * (angle + spread).cos(),
            end.y - head_length * (angle + spread).sin(),
        );
        let notch_dist = head_length * 0.72;
        let notch = Point::new(
            end.x - notch_dist * angle.cos(),
            end.y - notch_dist * angle.sin(),
        );
        (left, notch, right)
    }

    /// Computes the two wing tip points of an arrow's head if `self.shape` is [`AnnotationShape::Arrow`].
    pub fn arrow_head_points(start: Point, end: Point, head_length: f32) -> (Point, Point) {
        let (left, _, right) = Self::arrow_head_polygon(start, end, head_length);
        (left, right)
    }
}

fn point_to_segment_distance(p: Point, a: Point, b: Point) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-6 {
        return p.distance_to(a);
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len2).clamp(0.0, 1.0);
    let proj = Point::new(a.x + abx * t, a.y + aby * t);
    p.distance_to(proj)
}
