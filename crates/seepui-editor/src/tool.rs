use seepui_core::RgbaColor;
use serde::{Deserialize, Serialize};

/// Default opacity applied to translucent highlighter marker strokes (0.0..=1.0).
pub const HIGHLIGHTER_ALPHA: f32 = 0.38;

/// Computes the bold arrowhead length in image pixels for a given arrow `stroke_width`.
pub fn arrow_head_length_for_stroke(stroke_width: f32) -> f32 {
    (stroke_width * 5.6).clamp(22.0, 68.0)
}

/// Annotation tools exposed in the screenshot editor toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolKind {
    Select,
    /// Straight / horizontal line (`横线 / 直线`).
    Line,
    /// Circle or ellipse (`圆圈`).
    Ellipse,
    /// Rectangle (`矩形`).
    Rectangle,
    /// Directional arrow (`箭头`).
    Arrow,
    /// Freehand brush (`画笔`, supports both solid color brush and mosaic brush).
    Brush,
    /// Wide translucent fluorescent marker (`荧光笔`).
    Highlighter,
    /// Pixelation / blur mosaic (`马赛克`).
    Mosaic,
    /// Text annotation (`文字`).
    Text,
    /// Watermark overlay (`水印`, tiled diagonal or single-placement text watermark).
    Watermark,
    /// Eraser tool (`橡皮擦`) that removes existing annotations on click or drag.
    Eraser,
}

impl ToolKind {
    pub const ALL_DRAWING: [Self; 10] = [
        Self::Rectangle,
        Self::Line,
        Self::Ellipse,
        Self::Arrow,
        Self::Brush,
        Self::Highlighter,
        Self::Mosaic,
        Self::Text,
        Self::Watermark,
        Self::Eraser,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Line => "Line",
            Self::Ellipse => "Circle",
            Self::Rectangle => "Rect",
            Self::Arrow => "Arrow",
            Self::Brush => "Brush",
            Self::Highlighter => "Highlighter",
            Self::Mosaic => "Mosaic",
            Self::Text => "Text",
            Self::Watermark => "Watermark",
            Self::Eraser => "Eraser",
        }
    }

    /// Whether this tool uses a foreground color picker in its sub-toolbar.
    pub const fn supports_color(self) -> bool {
        matches!(
            self,
            Self::Line
                | Self::Ellipse
                | Self::Rectangle
                | Self::Arrow
                | Self::Brush
                | Self::Highlighter
                | Self::Text
                | Self::Watermark
        )
    }

    /// Whether this tool exposes a thickness / size option in its sub-toolbar.
    pub const fn supports_thickness(self) -> bool {
        !matches!(self, Self::Select)
    }

    /// Default style tailored for each tool.
    pub const fn default_style(self) -> ToolStyle {
        match self {
            Self::Arrow => ToolStyle {
                color: RgbaColor::RED,
                stroke_width: 7.0,
                font_size: 20.0,
                mosaic_block_size: 14,
                filled: false,
                brush_mosaic: false,
                watermark_opacity: 0.30,
                watermark_tiled: true,
                watermark_angle_deg: -28.0,
            },
            Self::Brush => ToolStyle {
                color: RgbaColor::RED,
                stroke_width: 4.0,
                font_size: 20.0,
                mosaic_block_size: 14,
                filled: false,
                brush_mosaic: false,
                watermark_opacity: 0.30,
                watermark_tiled: true,
                watermark_angle_deg: -28.0,
            },
            Self::Highlighter => ToolStyle {
                color: RgbaColor::new(250, 204, 21, 255),
                stroke_width: 24.0,
                font_size: 20.0,
                mosaic_block_size: 14,
                filled: false,
                brush_mosaic: false,
                watermark_opacity: 0.30,
                watermark_tiled: true,
                watermark_angle_deg: -28.0,
            },
            Self::Mosaic => ToolStyle {
                color: RgbaColor::RED,
                stroke_width: 3.0,
                font_size: 20.0,
                mosaic_block_size: 14,
                filled: false,
                brush_mosaic: false,
                watermark_opacity: 0.30,
                watermark_tiled: true,
                watermark_angle_deg: -28.0,
            },
            Self::Text => ToolStyle {
                color: RgbaColor::RED,
                stroke_width: 3.0,
                font_size: 20.0,
                mosaic_block_size: 14,
                filled: false,
                brush_mosaic: false,
                watermark_opacity: 0.30,
                watermark_tiled: true,
                watermark_angle_deg: -28.0,
            },
            Self::Watermark => ToolStyle {
                color: RgbaColor::new(255, 255, 255, 255),
                stroke_width: 3.0,
                font_size: 26.0,
                mosaic_block_size: 14,
                filled: false,
                brush_mosaic: false,
                watermark_opacity: 0.30,
                watermark_tiled: true,
                watermark_angle_deg: -28.0,
            },
            Self::Eraser => ToolStyle {
                color: RgbaColor::RED,
                stroke_width: 24.0,
                font_size: 20.0,
                mosaic_block_size: 14,
                filled: false,
                brush_mosaic: false,
                watermark_opacity: 0.30,
                watermark_tiled: true,
                watermark_angle_deg: -28.0,
            },
            _ => ToolStyle {
                color: RgbaColor::RED,
                stroke_width: 3.0,
                font_size: 20.0,
                mosaic_block_size: 14,
                filled: false,
                brush_mosaic: false,
                watermark_opacity: 0.30,
                watermark_tiled: true,
                watermark_angle_deg: -28.0,
            },
        }
    }
}

/// Active drawing style applied to newly created annotations.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToolStyle {
    pub color: RgbaColor,
    pub stroke_width: f32,
    pub font_size: f32,
    pub mosaic_block_size: u32,
    pub filled: bool,
    /// When `true` on `ToolKind::Brush`, freehand strokes paint a pixelation mosaic trail instead of solid ink.
    pub brush_mosaic: bool,
    /// Opacity (`0.08..=0.85`) for [`ToolKind::Watermark`].
    pub watermark_opacity: f32,
    /// When `true`, watermark tiles diagonally across the selection; otherwise placed at a single region.
    pub watermark_tiled: bool,
    /// Rotation angle in degrees for [`ToolKind::Watermark`] (default `-28°`).
    pub watermark_angle_deg: f32,
}

impl Default for ToolStyle {
    fn default() -> Self {
        ToolKind::Rectangle.default_style()
    }
}
