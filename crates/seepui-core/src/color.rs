use serde::{Deserialize, Serialize};

/// Straight (non-premultiplied) 8-bit RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const BLACK: Self = Self::new(0, 0, 0, 255);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);
    pub const RED: Self = Self::new(239, 68, 68, 255);
    pub const ORANGE: Self = Self::new(249, 115, 22, 255);
    pub const YELLOW: Self = Self::new(234, 179, 8, 255);
    pub const GREEN: Self = Self::new(34, 197, 94, 255);
    pub const BLUE: Self = Self::new(59, 130, 246, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::new(r, g, b, 255)
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    /// Relative luminance approximation in `[0.0, 1.0]` for choosing readable foreground text.
    pub fn relative_luminance(self) -> f32 {
        (0.2126 * f32::from(self.r) + 0.7152 * f32::from(self.g) + 0.0722 * f32::from(self.b))
            / 255.0
    }

    /// Returns black or white depending on which contrasts better against `self`.
    pub fn contrasting_text_color(self) -> Self {
        if self.relative_luminance() > 0.55 {
            Self::BLACK
        } else {
            Self::WHITE
        }
    }

    /// Alpha-blends `src` over `self` (Porter-Duff source-over).
    pub fn blend_over(self, dst: Self) -> Self {
        let sa = f32::from(self.a) / 255.0;
        let da = f32::from(dst.a) / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= f32::EPSILON {
            return Self::TRANSPARENT;
        }
        let blend = |s: u8, d: u8| -> u8 {
            ((f32::from(s) * sa + f32::from(d) * da * (1.0 - sa)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self::new(
            blend(self.r, dst.r),
            blend(self.g, dst.g),
            blend(self.b, dst.b),
            (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    }
}
