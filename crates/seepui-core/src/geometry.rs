use serde::{Deserialize, Serialize};

/// 2D point in logical or pixel space (top-left origin, +X right, +Y down).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance_to(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// 2D size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Axis-aligned rectangle with top-left origin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Creates a normalized rectangle (non-negative width & height) from two corner points.
    pub fn from_points(a: Point, b: Point) -> Self {
        let min_x = a.x.min(b.x);
        let min_y = a.y.min(b.y);
        let max_x = a.x.max(b.x);
        let max_y = a.y.max(b.y);
        Self::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center(self) -> Point {
        Point::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    pub fn area(self) -> f32 {
        self.width.max(0.0) * self.height.max(0.0)
    }

    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn clamp_to(self, bounds: Self) -> Self {
        let x1 = self.x.clamp(bounds.x, bounds.right());
        let y1 = self.y.clamp(bounds.y, bounds.bottom());
        let x2 = self.right().clamp(bounds.x, bounds.right());
        let y2 = self.bottom().clamp(bounds.y, bounds.bottom());
        Self::new(x1, y1, (x2 - x1).max(0.0), (y2 - y1).max(0.0))
    }

    pub fn expand(self, margin: f32) -> Self {
        Self::new(
            self.x - margin,
            self.y - margin,
            (self.width + margin * 2.0).max(0.0),
            (self.height + margin * 2.0).max(0.0),
        )
    }
}

/// Rectangle normalized into `[0.0, 1.0]` image space (top-left origin).
///
/// Note: Apple Vision uses bottom-left normalized coordinates; convert via [`Self::from_bottom_left`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct NormalizedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl NormalizedRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Converts Apple Vision bottom-left normalized coordinates into top-left normalized space.
    pub fn from_bottom_left(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y: 1.0 - y - height,
            width,
            height,
        }
    }

    pub fn to_pixel_rect(self, image_width: u32, image_height: u32) -> Rect {
        Rect::new(
            self.x * image_width as f32,
            self.y * image_height as f32,
            self.width * image_width as f32,
            self.height * image_height as f32,
        )
    }
}

/// Four-corner polygon (clockwise: top-left, top-right, bottom-right, bottom-left) for rotated OCR boxes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Quad {
    pub top_left: Point,
    pub top_right: Point,
    pub bottom_right: Point,
    pub bottom_left: Point,
}

impl Quad {
    pub fn from_rect(r: Rect) -> Self {
        Self {
            top_left: Point::new(r.x, r.y),
            top_right: Point::new(r.right(), r.y),
            bottom_right: Point::new(r.right(), r.bottom()),
            bottom_left: Point::new(r.x, r.bottom()),
        }
    }

    pub fn bounding_rect(self) -> Rect {
        let xs = [
            self.top_left.x,
            self.top_right.x,
            self.bottom_right.x,
            self.bottom_left.x,
        ];
        let ys = [
            self.top_left.y,
            self.top_right.y,
            self.bottom_right.y,
            self.bottom_left.y,
        ];
        let min_x = xs.into_iter().fold(f32::INFINITY, f32::min);
        let max_x = xs.into_iter().fold(f32::NEG_INFINITY, f32::max);
        let min_y = ys.into_iter().fold(f32::INFINITY, f32::min);
        let max_y = ys.into_iter().fold(f32::NEG_INFINITY, f32::max);
        Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vision_bottom_left_conversion_works() {
        let nr = NormalizedRect::from_bottom_left(0.1, 0.2, 0.5, 0.1);
        let px = nr.to_pixel_rect(1000, 1000);
        assert!((px.x - 100.0).abs() < 1e-3);
        assert!((px.y - 700.0).abs() < 1e-3);
        assert!((px.width - 500.0).abs() < 1e-3);
        assert!((px.height - 100.0).abs() < 1e-3);
    }
}
