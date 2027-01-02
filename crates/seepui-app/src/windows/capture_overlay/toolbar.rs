use std::time::Duration;

use cpui::{Color, ColorStop, CursorIcon, GradientShape, Place, Rect, Style, Ui, t};
use seepui_core::{RgbaColor, ToolbarConfig, ToolbarItem};
use seepui_editor::{
    Annotation, AnnotationShape, ToolKind, ToolStyle, arrow_head_length_for_stroke,
};

use crate::app::{CAPTURE_TOOLBAR_TITLE, SeePuiApp};
use crate::state::capture_overlay_title;
use crate::icons::LucideIcon;
use crate::shortcut_ui::format_shortcut_hint;
use crate::state::{AutoScrollDirection, CaptureSession, CaptureStage, ToolbarDragState};

use super::paint::to_cpui_color;
use super::{
    apply_redo, apply_undo, commit_text_draft, ensure_tiled_watermark, handle_capture_shortcuts,
    sync_active_watermarks,
};

/// On Linux, normal (non-scroll) capture editing renders the toolbar directly as an overlay inside
/// the fullscreen capture window instead of a second top-level OS window. Wayland forbids clients
/// from positioning or stacking top-level windows, and many X11 window managers override initial
/// coordinates or remember prior window placement across captures; embedding eliminates both.
pub const EMBEDDED_TOOLBAR_IN_OVERLAY: bool = cfg!(target_os = "linux");

/// Canvas coordinate context passed when rendering the toolbar embedded inside the capture overlay.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedToolbarContext {
    pub canvas_rect: Rect,
    pub img_rect: Rect,
    pub img_w: f32,
    pub img_h: f32,
}

/// Computes the canvas-local `(main_x, main_y)` origin of an embedded toolbar pill directly below
/// (or above / inside bottom of) `sel_rect` within `canvas_rect`, matching the standalone layout.
pub fn compute_embedded_toolbar_origin(
    canvas_rect: Rect,
    sel_rect: Rect,
    pill_w: f32,
    pill_h: f32,
) -> (f32, f32) {
    let min_x = canvas_rect.x + 12.0;
    let max_x = (canvas_rect.x + canvas_rect.w - pill_w - 12.0).max(min_x);
    let x = (sel_rect.x + sel_rect.w - pill_w).clamp(min_x, max_x);

    let below_y = sel_rect.y + sel_rect.h + 10.0;
    let above_y = sel_rect.y - pill_h - 10.0;
    let y = if below_y + pill_h <= canvas_rect.y + canvas_rect.h - 12.0 {
        below_y
    } else if above_y >= canvas_rect.y + 12.0 {
        above_y
    } else {
        (canvas_rect.y + canvas_rect.h - pill_h - 16.0).max(canvas_rect.y + 12.0)
    };
    (x.round(), y.round())
}

/// Transparent padding around the opaque toolbar pills inside the floating toolbar window.
///
/// With CPUI 0.5's `Options::popups_outside(true)`, button `.tooltip(...)` bubbles render in
/// native non-activating popup windows outside the toolbar, so the toolbar window hugs the pills
/// tightly with zero invisible overhang blocking the selection's top/bottom resize handles.
pub const TOOLTIP_PAD_TOP: f32 = 0.0;
pub const TOOLTIP_PAD_BOTTOM: f32 = 0.0;
pub const TOOLTIP_PAD_X: f32 = 0.0;

pub const TOOLBAR_SECONDARY_HEIGHT: f32 = 44.0;
pub const TOOLBAR_ROW_GAP: f32 = 6.0;
const COLOR_PICKER_PANEL_HEIGHT: f32 = 186.0;

/// 9 curated high-contrast colors that fit neatly inside the compact floating toolbar window.
const SWATCH_PALETTE: [RgbaColor; 9] = [
    RgbaColor::rgb(239, 68, 68),   // Red
    RgbaColor::rgb(249, 115, 22),  // Orange
    RgbaColor::rgb(234, 179, 8),   // Yellow
    RgbaColor::rgb(34, 197, 94),   // Green
    RgbaColor::rgb(6, 182, 212),   // Cyan
    RgbaColor::rgb(59, 130, 246),  // Blue
    RgbaColor::rgb(168, 85, 247),  // Purple
    RgbaColor::rgb(255, 255, 255), // White
    RgbaColor::rgb(17, 24, 39),    // Black
];

/// Vivid fluorescent marker palette for the Highlighter tool.
const HIGHLIGHTER_PALETTE: [RgbaColor; 7] = [
    RgbaColor::rgb(250, 204, 21),  // Fluorescent Yellow
    RgbaColor::rgb(74, 222, 128),  // Fluorescent Green
    RgbaColor::rgb(56, 189, 248),  // Fluorescent Sky
    RgbaColor::rgb(244, 114, 182), // Fluorescent Pink
    RgbaColor::rgb(251, 146, 60),  // Fluorescent Orange
    RgbaColor::rgb(167, 139, 250), // Fluorescent Violet
    RgbaColor::rgb(248, 113, 113), // Fluorescent Coral
];

/// Compact high-contrast palette suited for screenshot watermarks.
const WATERMARK_PALETTE: [RgbaColor; 5] = [
    RgbaColor::rgb(255, 255, 255), // White
    RgbaColor::rgb(17, 24, 39),    // Dark Slate
    RgbaColor::rgb(100, 116, 139), // Neutral Gray
    RgbaColor::rgb(239, 68, 68),   // Red
    RgbaColor::rgb(59, 130, 246),  // Blue
];

const STROKE_PRESETS: [f32; 4] = [2.0, 4.0, 8.0, 12.0];
const HIGHLIGHTER_PRESETS: [f32; 4] = [14.0, 24.0, 34.0, 46.0];
const ERASER_PRESETS: [f32; 4] = [12.0, 24.0, 40.0, 60.0];
const BRUSH_MOSAIC_PRESETS: [f32; 4] = [10.0, 18.0, 28.0, 38.0];
const MOSAIC_PRESETS: [u32; 4] = [6, 12, 18, 26];
const FONT_PRESETS: [f32; 4] = [14.0, 20.0, 28.0, 36.0];

#[derive(Default)]
struct ToolbarActions {
    selected_tool: Option<ToolKind>,
    undo: bool,
    redo: bool,
    scroll_toggle: bool,
    scroll_auto_up_toggle: bool,
    scroll_auto_down_toggle: bool,
    scroll_preview_toggle: bool,
    scroll_reset: bool,
    scroll_finish_edit: bool,
    scroll_finish_save: bool,
    scroll_finish_pin: bool,
    scroll_finish_confirm: bool,
    scroll_cancel: bool,
    ocr: bool,
    ocr_copy_all: bool,
    ocr_copy_selected: bool,
    ocr_toggle_panel: bool,
    ocr_exit: bool,
    save: bool,
    pin: bool,
    close: bool,
    confirm: bool,
}

struct ToolbarButtonSpec {
    item: ToolbarItem,
    bmp: cpui::Bitmap,
    tip: String,
    selected: bool,
    disabled: bool,
    primary: bool,
}

#[derive(Default)]
struct OcrBarOutput {
    copy_all: bool,
    copy_selected: bool,
    toggle_panel: bool,
    exit: bool,
    measured_w: f32,
}

#[derive(Default)]
struct StyleBarOutput {
    color: Option<RgbaColor>,
    stroke: Option<f32>,
    mosaic: Option<u32>,
    font: Option<f32>,
    brush_mosaic_toggle: bool,
    watermark_text: Option<String>,
    watermark_opacity: Option<f32>,
    watermark_tiled_toggle: bool,
    toggle_color_picker: bool,
    measured_w: f32,
}

struct ColorPickerOutput {
    color: Option<RgbaColor>,
    hsv: (f32, f32, f32),
    hex: String,
    close: bool,
    measured_w: f32,
}

fn style_from_annotation(ann: &Annotation, fallback: ToolStyle, display_scale: f32) -> ToolStyle {
    let mut style = fallback;
    style.color = ann.color;
    style.stroke_width = ann.stroke_width;
    match &ann.shape {
        AnnotationShape::Mosaic { block_size, .. } => style.mosaic_block_size = *block_size,
        AnnotationShape::MosaicBrush { block_size, .. } => {
            style.mosaic_block_size = *block_size;
            style.brush_mosaic = true;
        }
        AnnotationShape::Brush { .. } => {
            style.brush_mosaic = false;
        }
        AnnotationShape::Text { font_size, .. } => {
            style.font_size = (*font_size / display_scale.max(1.0)).clamp(10.0, 64.0);
        }
        AnnotationShape::Watermark {
            font_size,
            opacity,
            angle_deg,
            tiled,
            ..
        } => {
            style.font_size = (*font_size / display_scale.max(1.0)).clamp(12.0, 64.0);
            style.watermark_opacity = *opacity;
            style.watermark_angle_deg = *angle_deg;
            style.watermark_tiled = *tiled;
        }
        _ => {}
    }
    style
}

fn lucide_for_tool(tool: ToolKind) -> LucideIcon {
    match tool {
        ToolKind::Line => LucideIcon::Minus,
        ToolKind::Ellipse => LucideIcon::Circle,
        ToolKind::Rectangle => LucideIcon::Square,
        ToolKind::Arrow => LucideIcon::ArrowUpRight,
        ToolKind::Brush => LucideIcon::Brush,
        ToolKind::Highlighter => LucideIcon::Highlighter,
        ToolKind::Mosaic => LucideIcon::Grid3x3,
        ToolKind::Text => LucideIcon::Type,
        ToolKind::Watermark => LucideIcon::Stamp,
        ToolKind::Eraser => LucideIcon::Eraser,
        ToolKind::Select => LucideIcon::Crop,
    }
}

fn tool_label(tool: ToolKind) -> String {
    match tool {
        ToolKind::Line => t!("tool-line").to_string(),
        ToolKind::Ellipse => t!("tool-ellipse").to_string(),
        ToolKind::Rectangle => t!("tool-rect").to_string(),
        ToolKind::Arrow => t!("tool-arrow").to_string(),
        ToolKind::Brush => t!("tool-brush").to_string(),
        ToolKind::Highlighter => t!("tool-highlighter").to_string(),
        ToolKind::Mosaic => t!("tool-mosaic").to_string(),
        ToolKind::Text => t!("tool-text").to_string(),
        ToolKind::Watermark => t!("tool-watermark").to_string(),
        ToolKind::Eraser => t!("tool-eraser").to_string(),
        ToolKind::Select => tool.label().to_owned(),
    }
}

/// Computes the square icon-button cell size for a custom toolbar icon size. The cell follows the
/// icon size so smaller icons yield smaller buttons (with a sensible minimum tap size).
pub fn toolbar_cell_size(icon_px: f32, _control_height: f32) -> f32 {
    (icon_px + 16.0).max(26.0).round()
}

/// Computes the main toolbar pill height for a custom toolbar icon size.
pub fn toolbar_pill_height(icon_px: f32, control_height: f32) -> f32 {
    (toolbar_cell_size(icon_px, control_height) + 14.0).ceil()
}

fn count_enabled_seats(items: &[ToolbarItem], is_stitched: bool) -> (f32, f32) {
    let mut seats = 0.0f32;
    let mut separators = 0.0f32;
    let mut prev_group: Option<u8> = None;
    for item in items {
        if *item == ToolbarItem::Scroll && is_stitched {
            continue;
        }
        let group = item.group();
        if let Some(prev) = prev_group
            && prev != group {
                separators += 1.0;
            }
        prev_group = Some(group);
        seats += 1.0;
    }
    (seats, separators)
}

/// Computes the exact logical width of the main toolbar pill (including the drag grip icon,
/// enabled icon buttons, group separators, gaps, padding, and borders).
fn compute_toolbar_pill_width(
    control_height: f32,
    icon_px: f32,
    items: &[ToolbarItem],
    is_stitched: bool,
) -> f32 {
    let cell = toolbar_cell_size(icon_px, control_height);
    let (btn_count, seps) = count_enabled_seats(items, is_stitched);
    let grip_w = 24.0; // px(4) * 2 + 16px icon
    let item_count = btn_count + 1.0 + seps;
    let gaps_w = (item_count - 1.0).max(0.0) * 4.0;
    let chrome_w = 2.0 + 16.0 + 4.0; // border(2) + px(8)*2 + safety margin
    (grip_w + btn_count * cell + seps + gaps_w + chrome_w).ceil()
}

/// Returns `(pill_w, pill_h, window_w, window_h)` for the floating toolbar window opened for a
/// capture session, sized from the customized toolbar configuration.
pub fn toolbar_window_metrics(
    config: &ToolbarConfig,
    control_height: f32,
    is_stitched: bool,
) -> (f32, f32, f32, f32) {
    let icon_px = config.icon_px();
    let pill_w = compute_toolbar_pill_width(control_height, icon_px, &config.items, is_stitched);
    let pill_h = toolbar_pill_height(icon_px, control_height);
    (
        pill_w,
        pill_h,
        pill_w + TOOLTIP_PAD_X * 2.0,
        pill_h + TOOLTIP_PAD_TOP + TOOLTIP_PAD_BOTTOM,
    )
}

/// Maps a configurable toolbar item back to its drawing tool, when it is one.
fn toolbar_item_tool(item: ToolbarItem) -> Option<ToolKind> {
    match item {
        ToolbarItem::Rectangle => Some(ToolKind::Rectangle),
        ToolbarItem::Line => Some(ToolKind::Line),
        ToolbarItem::Ellipse => Some(ToolKind::Ellipse),
        ToolbarItem::Arrow => Some(ToolKind::Arrow),
        ToolbarItem::Brush => Some(ToolKind::Brush),
        ToolbarItem::Highlighter => Some(ToolKind::Highlighter),
        ToolbarItem::Mosaic => Some(ToolKind::Mosaic),
        ToolbarItem::Text => Some(ToolKind::Text),
        ToolbarItem::Watermark => Some(ToolKind::Watermark),
        ToolbarItem::Eraser => Some(ToolKind::Eraser),
        _ => None,
    }
}

/// Renders one toolbar icon button with a configurable icon size, ghost/primary look and hover
/// highlight, showing `tip` as its tooltip.
#[expect(clippy::too_many_arguments)]
fn toolbar_icon_button(
    ui: &mut Ui<'_>,
    bmp: &cpui::Bitmap,
    icon_px: f32,
    cell: f32,
    active: bool,
    disabled: bool,
    theme: &cpui::Theme,
    tip: &str,
) -> cpui::Response {
    let hover_bg = if active {
        theme.accent_hover
    } else {
        theme.muted
    };
    // Fade from the hover color's own hue at zero alpha: easing from transparent black to gray
    // would pass through a dark tint on the way in.
    let bg = if active {
        theme.accent
    } else {
        hover_bg.alpha(0.0)
    };
    let mut container = ui
        .container(
            Style::row()
                .w(cell)
                .h(cell)
                .center()
                .rounded(theme.radius)
                .bg(bg)
                .opacity(if disabled { 0.4 } else { 1.0 }),
        );
    if !disabled {
        container = container.hover(move |style| style.bg(hover_bg));
    }
    let (_, resp) = container.children_with_response(|ui| {
        ui.image(bmp).size(icon_px, icon_px);
    });
    ui.tooltip(&resp, tip);
    resp
}

/// Renders the secondary tool-options bar (stacked dynamically ABOVE or BELOW the main toolbar pill).
///
/// Intentionally does NOT arm window dragging so dragging the thickness/mosaic/font/opacity slider
/// or picking color swatches never moves the toolbar window.
#[allow(clippy::too_many_arguments)]
fn render_secondary_style_bar(
    ui: &mut Ui<'_>,
    style_bar_tool: ToolKind,
    style_bar_style: ToolStyle,
    watermark_text: &str,
    color_picker_open: bool,
    icon_mosaic_brush: &cpui::Bitmap,
    fg: Color,
    accent: Color,
) -> StyleBarOutput {
    let mut out = StyleBarOutput::default();
    let style_row = ui
        .container(
            Style::row()
                .h(TOOLBAR_SECONDARY_HEIGHT)
                .gap(6)
                .px(10)
                .rounded(10)
                .items_center(),
        )
        .bg_surface()
        .bordered();

    let is_mosaic_brush = style_bar_tool == ToolKind::Brush && style_bar_style.brush_mosaic;

    let style_body = |ui: &mut Ui<'_>| {
        if style_bar_tool == ToolKind::Brush {
            let mb_tip = t!("tool-brush-mosaic");
            let mb_btn = ui
                .button(&mb_tip)
                .icon(icon_mosaic_brush)
                .icon_only()
                .small()
                .tooltip(&mb_tip);
            let mb_resp = if style_bar_style.brush_mosaic {
                mb_btn.primary()
            } else {
                mb_btn.ghost()
            }
            .response();
            if mb_resp.clicked() {
                out.brush_mosaic_toggle = true;
            }
            ui.vertical_separator();
        }

        match style_bar_tool {
            ToolKind::Mosaic => {
                let mut block = style_bar_style.mosaic_block_size;
                for (idx, preset) in MOSAIC_PRESETS.iter().enumerate() {
                    let is_selected = block == *preset;
                    let side = 6.0 + idx as f32 * 3.0;
                    let resp = ui.canvas(22, 22).paint(|p| {
                        if is_selected {
                            p.circle((11.0, 11.0), 10.0, 1.5, accent);
                        }
                        let half = side * 0.5;
                        p.rounded(Rect::new(11.0 - half, 11.0 - half, side, side), 2.0, fg);
                    });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        block = *preset;
                    }
                }
                ui.slider(&mut block, 4..=36).w(68);
                ui.text(format!("{block}px"));
                if block != style_bar_style.mosaic_block_size {
                    out.mosaic = Some(block);
                }
            }
            ToolKind::Text => {
                let mut size = style_bar_style.font_size;
                for (idx, preset) in FONT_PRESETS.iter().enumerate() {
                    let is_selected = (size - *preset).abs() < 0.5;
                    let r = 3.0 + idx as f32 * 1.6;
                    let resp = ui.canvas(22, 22).paint(|p| {
                        if is_selected {
                            p.circle((11.0, 11.0), 10.0, 1.5, accent);
                        }
                        p.rounded(Rect::new(11.0 - r, 11.0 - r, r * 2.0, r * 2.0), r, fg);
                    });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        size = *preset;
                    }
                }
                ui.slider(&mut size, 10.0..=64.0).w(68);
                ui.text(format!("{}px", size.round() as u32));
                if (size - style_bar_style.font_size).abs() >= 0.1 {
                    out.font = Some(size);
                }
            }
            ToolKind::Highlighter => {
                let mut width = style_bar_style.stroke_width.clamp(8.0, 64.0);
                for (idx, preset) in HIGHLIGHTER_PRESETS.iter().enumerate() {
                    let is_selected = (width - *preset).abs() < 1.0;
                    let r = 3.0 + idx as f32 * 1.8;
                    let resp = ui.canvas(22, 22).paint(|p| {
                        if is_selected {
                            p.circle((11.0, 11.0), 10.0, 1.5, accent);
                        }
                        p.rounded(Rect::new(11.0 - r, 11.0 - r, r * 2.0, r * 2.0), r, fg);
                    });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        width = *preset;
                    }
                }
                ui.slider(&mut width, 8.0..=64.0).w(68);
                ui.text(format!("{}px", width.round() as u32));
                if (width - style_bar_style.stroke_width).abs() >= 0.1 {
                    out.stroke = Some(width);
                }
            }
            ToolKind::Eraser => {
                let mut size = style_bar_style.stroke_width.clamp(6.0, 80.0);
                for (idx, preset) in ERASER_PRESETS.iter().enumerate() {
                    let is_selected = (size - *preset).abs() < 1.0;
                    let r = 3.0 + idx as f32 * 1.8;
                    let resp = ui.canvas(22, 22).paint(|p| {
                        if is_selected {
                            p.circle((11.0, 11.0), 10.0, 1.5, accent);
                        }
                        p.circle((11.0, 11.0), r, 1.5, fg);
                    });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        size = *preset;
                    }
                }
                ui.slider(&mut size, 6.0..=80.0).w(68);
                ui.text(format!("{}px", size.round() as u32));
                if (size - style_bar_style.stroke_width).abs() >= 0.1 {
                    out.stroke = Some(size);
                }
            }
            ToolKind::Watermark => {
                let mut wm_text = watermark_text.to_owned();
                ui.text_input(&mut wm_text)
                    .w(116)
                    .placeholder(t!("tool-watermark-placeholder"));
                if wm_text != watermark_text {
                    out.watermark_text = Some(wm_text);
                }

                let mode_label = if style_bar_style.watermark_tiled {
                    t!("tool-watermark-tiled")
                } else {
                    t!("tool-watermark-single")
                };
                let mode_btn = ui.button(&mode_label).small();
                let mode_resp = if style_bar_style.watermark_tiled {
                    mode_btn.primary()
                } else {
                    mode_btn.outline()
                }
                .response();
                if mode_resp.clicked() {
                    out.watermark_tiled_toggle = true;
                }

                ui.vertical_separator();

                let mut opacity_pct = (style_bar_style.watermark_opacity * 100.0)
                    .round()
                    .clamp(8.0, 85.0) as u32;
                let op_slider = ui.slider(&mut opacity_pct, 8..=85).w(56).response();
                ui.tooltip(&op_slider, t!("tool-watermark-opacity"));
                ui.text(format!("{opacity_pct}%"));
                let new_op = (opacity_pct as f32 / 100.0).clamp(0.08, 0.85);
                if (new_op - style_bar_style.watermark_opacity).abs() >= 0.005 {
                    out.watermark_opacity = Some(new_op);
                }

                ui.vertical_separator();

                let mut size = style_bar_style.font_size.clamp(12.0, 64.0);
                ui.slider(&mut size, 12.0..=64.0).w(56);
                ui.text(format!("{}px", size.round() as u32));
                if (size - style_bar_style.font_size).abs() >= 0.1 {
                    out.font = Some(size);
                }
            }
            ToolKind::Brush if is_mosaic_brush => {
                let mut width = style_bar_style.stroke_width.clamp(6.0, 44.0);
                for (idx, preset) in BRUSH_MOSAIC_PRESETS.iter().enumerate() {
                    let is_selected = (width - *preset).abs() < 1.0;
                    let r = 3.0 + idx as f32 * 1.7;
                    let resp = ui.canvas(22, 22).paint(|p| {
                        if is_selected {
                            p.circle((11.0, 11.0), 10.0, 1.5, accent);
                        }
                        p.rounded(Rect::new(11.0 - r, 11.0 - r, r * 2.0, r * 2.0), r, fg);
                    });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        width = *preset;
                    }
                }
                ui.slider(&mut width, 6.0..=44.0).w(68);
                ui.text(format!("{}px", width.round() as u32));
                if (width - style_bar_style.stroke_width).abs() >= 0.1 {
                    out.stroke = Some(width);
                }

                ui.vertical_separator();

                let mut block = style_bar_style.mosaic_block_size;
                ui.slider(&mut block, 4..=32).w(64);
                ui.text(format!("{block}px"));
                if block != style_bar_style.mosaic_block_size {
                    out.mosaic = Some(block);
                }
            }
            _ => {
                let mut width = style_bar_style.stroke_width;
                for (idx, preset) in STROKE_PRESETS.iter().enumerate() {
                    let is_selected = (width - *preset).abs() < 0.5;
                    let r = 2.5 + idx as f32 * 1.8;
                    let resp = ui.canvas(22, 22).paint(|p| {
                        if is_selected {
                            p.circle((11.0, 11.0), 10.0, 1.5, accent);
                        }
                        p.rounded(Rect::new(11.0 - r, 11.0 - r, r * 2.0, r * 2.0), r, fg);
                    });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        width = *preset;
                    }
                }
                ui.slider(&mut width, 1.0..=24.0).w(68);
                ui.text(format!("{}px", width.round() as u32));
                if (width - style_bar_style.stroke_width).abs() >= 0.1 {
                    out.stroke = Some(width);
                }
            }
        }

        if style_bar_tool.supports_color() && !is_mosaic_brush {
            ui.vertical_separator();

            let swatches: &[RgbaColor] = match style_bar_tool {
                ToolKind::Highlighter => &HIGHLIGHTER_PALETTE,
                ToolKind::Watermark => &WATERMARK_PALETTE,
                _ => &SWATCH_PALETTE,
            };

            for &swatch in swatches {
                let is_selected = !color_picker_open && swatch == style_bar_style.color;
                let swatch_color = to_cpui_color(swatch);
                let resp = ui.canvas(20, 20).paint(|p| {
                    if is_selected {
                        p.circle((10.0, 10.0), 9.0, 1.5, accent);
                    }
                    p.rounded(Rect::new(3.0, 3.0, 14.0, 14.0), 7.0, swatch_color);
                    p.circle((10.0, 10.0), 7.0, 1.0, Color::hex(0x000000).alpha(0.22));
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    out.color = Some(swatch);
                }
            }

            // Custom color picker toggle button (vivid rainbow ring + current color center).
            let is_custom_active = color_picker_open || !swatches.contains(&style_bar_style.color);
            let current_cpui = to_cpui_color(style_bar_style.color);
            let picker_resp = ui.canvas(22, 22).paint(|p| {
                let ring_dots: [(f32, f32, u32); 6] = [
                    (11.0, 2.5, 0xef4444),
                    (18.4, 6.8, 0xf59e0b),
                    (18.4, 15.2, 0x22c55e),
                    (11.0, 19.5, 0x06b6d4),
                    (3.6, 15.2, 0x3b82f6),
                    (3.6, 6.8, 0xa855f7),
                ];
                for (dx, dy, hex) in ring_dots {
                    p.rounded(
                        Rect::new(dx - 2.3, dy - 2.3, 4.6, 4.6),
                        2.3,
                        Color::hex(hex),
                    );
                }
                if is_custom_active {
                    p.circle((11.0, 11.0), 10.2, 1.5, accent);
                }
                p.rounded(Rect::new(5.5, 5.5, 11.0, 11.0), 5.5, current_cpui);
                p.circle((11.0, 11.0), 5.5, 1.0, Color::hex(0xffffff).alpha(0.85));
            });
            ui.tooltip(&picker_resp, t!("toolbar-color-custom"));
            if picker_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if picker_resp.clicked() {
                out.toggle_color_picker = true;
            }
        }
    };

    let (_, resp) = style_row.children_with_response(style_body);
    if resp.rect().w > 1.0 {
        out.measured_w = (resp.rect().w + 4.0).ceil();
    }

    out
}

/// Docked HSV + `#RRGGBB` custom color picker card stacked cleanly with the secondary style bar.
fn render_color_picker_panel(
    ui: &mut Ui<'_>,
    current_hsv: (f32, f32, f32),
    current_hex: &str,
    icon_close: &cpui::Bitmap,
) -> ColorPickerOutput {
    let (mut h, mut sat, mut val) = current_hsv;
    let mut hex_str = current_hex.to_owned();
    let mut picked_color: Option<RgbaColor> = None;
    let mut close_picker = false;
    let mut measured_w = 248.0_f32;

    let panel = ui
        .container(
            Style::column()
                .w(248)
                .h(COLOR_PICKER_PANEL_HEIGHT)
                .p(10)
                .gap(8)
                .rounded(10),
        )
        .bg_surface()
        .bordered();

    let body = |ui: &mut Ui<'_>| {
        // 1. 2D Saturation / Brightness canvas (228×104).
        let sv_w = 228.0_f32;
        let sv_h = 104.0_f32;
        let cur_h = h;
        let cur_s = sat;
        let cur_v = val;
        let sv_resp = ui.canvas(sv_w, sv_h).rounded(6).paint(move |p| {
            let sv_rect = Rect::new(0.0, 0.0, sv_w, sv_h);
            let pure_hue = to_cpui_color(hsv_to_rgb(cur_h, 1.0, 1.0));
            let sat_stops = [
                ColorStop::new(Color::hex(0xffffff), 0.0),
                ColorStop::new(pure_hue, 1.0),
            ];
            let val_stops = [
                ColorStop::new(Color::hex(0x000000).alpha(0.0), 0.0),
                ColorStop::new(Color::hex(0x000000), 1.0),
            ];
            p.fill_gradient(sv_rect, 6.0, GradientShape::Linear(90.0), &sat_stops);
            p.fill_gradient(sv_rect, 6.0, GradientShape::Linear(180.0), &val_stops);

            let cx = (cur_s * sv_w).clamp(5.0, sv_w - 5.0);
            let cy = ((1.0 - cur_v) * sv_h).clamp(5.0, sv_h - 5.0);
            let picked = to_cpui_color(hsv_to_rgb(cur_h, cur_s, cur_v));
            p.rounded(Rect::new(cx - 4.5, cy - 4.5, 9.0, 9.0), 4.5, picked);
            p.circle((cx, cy), 6.2, 1.6, Color::hex(0x000000).alpha(0.55));
            p.circle((cx, cy), 4.8, 1.8, Color::hex(0xffffff));
        });
        if sv_resp.hovered() {
            ui.set_cursor(CursorIcon::Crosshair);
        }
        if (sv_resp.pressed() || (sv_resp.hovered() && ui.input().down))
            && let Some((px, py)) = ui.input().pointer {
                let r = sv_resp.rect();
                if r.w > 1.0 && r.h > 1.0 {
                    let ns = ((px - r.x) / r.w).clamp(0.0, 1.0);
                    let nv = (1.0 - (py - r.y) / r.h).clamp(0.0, 1.0);
                    if (ns - sat).abs() > 0.002 || (nv - val).abs() > 0.002 {
                        sat = ns;
                        val = nv;
                        let rgb = hsv_to_rgb(h, sat, val);
                        hex_str = format_hex(rgb);
                        picked_color = Some(rgb);
                    }
                }
            }

        // 2. Hue rainbow slider bar (228×16).
        let hue_w = 228.0_f32;
        let hue_h = 16.0_f32;
        let hue_draw = h;
        let hue_resp = ui.canvas(hue_w, hue_h).rounded(8).paint(move |p| {
            let hue_rect = Rect::new(0.0, 0.0, hue_w, hue_h);
            let hue_stops = [
                ColorStop::new(Color::hex(0xff0000), 0.0 / 6.0),
                ColorStop::new(Color::hex(0xffff00), 1.0 / 6.0),
                ColorStop::new(Color::hex(0x00ff00), 2.0 / 6.0),
                ColorStop::new(Color::hex(0x00ffff), 3.0 / 6.0),
                ColorStop::new(Color::hex(0x0000ff), 4.0 / 6.0),
                ColorStop::new(Color::hex(0xff00ff), 5.0 / 6.0),
                ColorStop::new(Color::hex(0xff0000), 1.0),
            ];
            p.fill_gradient(hue_rect, 8.0, GradientShape::Linear(90.0), &hue_stops);

            let hx = ((hue_draw / 360.0) * hue_w).clamp(7.0, hue_w - 7.0);
            let hy = hue_h * 0.5;
            let hue_col = to_cpui_color(hsv_to_rgb(hue_draw, 1.0, 1.0));
            p.rounded(Rect::new(hx - 5.0, hy - 5.0, 10.0, 10.0), 5.0, hue_col);
            p.circle((hx, hy), 6.2, 1.4, Color::hex(0x000000).alpha(0.45));
            p.circle((hx, hy), 5.0, 1.8, Color::hex(0xffffff));
        });
        if hue_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if (hue_resp.pressed() || (hue_resp.hovered() && ui.input().down))
            && let Some((px, _)) = ui.input().pointer {
                let r = hue_resp.rect();
                if r.w > 1.0 {
                    let nh = (((px - r.x) / r.w).clamp(0.0, 1.0) * 359.9).clamp(0.0, 359.9);
                    if (nh - h).abs() > 0.2 {
                        h = nh;
                        let rgb = hsv_to_rgb(h, sat, val);
                        hex_str = format_hex(rgb);
                        picked_color = Some(rgb);
                    }
                }
            }

        // 3. Footer: live color preview swatch + editable `#RRGGBB` input + close button.
        let live_rgb = picked_color.unwrap_or_else(|| hsv_to_rgb(h, sat, val));
        let live_cpui = to_cpui_color(live_rgb);
        ui.container(Style::row().w_fill().items_center().gap(8))
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w(24)
                        .h(24)
                        .rounded(6)
                        .bg(live_cpui)
                        .border(1.0, Color::hex(0x000000).alpha(0.25)),
                )
                .children(|_| {});

                let prev_hex = hex_str.clone();
                ui.text_input(&mut hex_str).w(104).placeholder("#RRGGBB");
                if hex_str != prev_hex
                    && let Some(parsed) = parse_hex_color(&hex_str) {
                        let (ph, ps, pv) = rgb_to_hsv(parsed);
                        h = ph;
                        sat = ps;
                        val = pv;
                        picked_color = Some(parsed);
                    }

                ui.spacer();

                let close_resp = ui
                    .button(t!("action-close"))
                    .icon(icon_close)
                    .icon_only()
                    .small()
                    .ghost()
                    .tooltip(t!("action-close"))
                    .response();
                if close_resp.clicked() {
                    close_picker = true;
                }
            });
    };

    let (_, resp) = panel.children_with_response(body);
    if resp.rect().w > 1.0 {
        measured_w = (resp.rect().w + 4.0).ceil();
    }

    ColorPickerOutput {
        color: picked_color,
        hsv: (h, sat, val),
        hex: hex_str,
        close: close_picker,
        measured_w,
    }
}

fn rgb_to_hsv(c: RgbaColor) -> (f32, f32, f32) {
    let r = f32::from(c.r) / 255.0;
    let g = f32::from(c.g) / 255.0;
    let b = f32::from(c.b) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-6 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h.clamp(0.0, 359.9), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> RgbaColor {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    RgbaColor::rgb(
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn format_hex(c: RgbaColor) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

fn parse_hex_color(input: &str) -> Option<RgbaColor> {
    let trimmed = input.trim().trim_start_matches('#');
    if trimmed.len() != 6 || !trimmed.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
    let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
    let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
    Some(RgbaColor::rgb(r, g, b))
}

/// Renders the secondary OCR action bar (stacked ABOVE or BELOW the main toolbar pill) with
/// live recognition status, line count, Copy All, Copy Selected, Text Panel toggle, and Exit OCR actions.
#[allow(clippy::too_many_arguments)]
fn render_secondary_ocr_bar(
    ui: &mut Ui<'_>,
    ocr_loading: bool,
    line_count: usize,
    has_selection: bool,
    panel_visible: bool,
    has_error: bool,
    copied_recently: bool,
    icon_copy_all: &cpui::Bitmap,
    icon_copy_sel: &cpui::Bitmap,
    icon_panel: &cpui::Bitmap,
    icon_exit: &cpui::Bitmap,
    fg: Color,
) -> OcrBarOutput {
    let mut out = OcrBarOutput::default();
    let theme = ui.theme();
    let muted_fg = theme.muted_foreground;
    let success_color = theme.success;
    let warning_color = theme.warning;
    let row = ui
        .container(
            Style::row()
                .h(TOOLBAR_SECONDARY_HEIGHT)
                .gap(6)
                .px(10)
                .rounded(10)
                .items_center(),
        )
        .bg_surface()
        .bordered();

    let body = |ui: &mut Ui<'_>| {
        let (status_txt, status_color) = if ocr_loading {
            (t!("ocr-recognizing").to_string(), muted_fg)
        } else if copied_recently {
            (format!("✓ {}", t!("ocr-copied")), success_color)
        } else if has_error {
            (
                t!("status-ocr-failed", error = "").to_string(),
                warning_color,
            )
        } else if line_count == 0 {
            (t!("ocr-empty").to_string(), muted_fg)
        } else {
            (
                format!(
                    "{}·{}",
                    t!("ocr-panel-title"),
                    t!("ocr-lines-count", count = line_count)
                ),
                fg,
            )
        };
        ui.container(Style::row().px(2).items_center())
            .text_size(12)
            .text_color(status_color)
            .children(|ui| {
                ui.text(status_txt);
            });

        ui.vertical_separator();

        if line_count > 0 {
            let copy_all_btn = ui
                .button(t!("action-ocr-copy-all"))
                .icon(icon_copy_all)
                .small()
                .primary()
                .response();
            if copy_all_btn.clicked() {
                out.copy_all = true;
            }
        }

        if has_selection {
            let copy_sel_btn = ui
                .button(t!("action-ocr-copy-selected"))
                .icon(icon_copy_sel)
                .small()
                .outline()
                .response();
            if copy_sel_btn.clicked() {
                out.copy_selected = true;
            }
        }

        let panel_btn = ui.button(t!("action-ocr-panel")).icon(icon_panel).small();
        let panel_resp = if panel_visible {
            panel_btn.outline()
        } else {
            panel_btn.ghost()
        }
        .response();
        if panel_resp.clicked() {
            out.toggle_panel = true;
        }

        let exit_resp = ui
            .button(t!("action-ocr-exit"))
            .icon(icon_exit)
            .icon_only()
            .small()
            .ghost()
            .tooltip(t!("action-ocr-exit"))
            .response();
        if exit_resp.clicked() {
            out.exit = true;
        }
    };

    let (_, resp) = row.children_with_response(body);
    if resp.rect().w > 1.0 {
        out.measured_w = (resp.rect().w + 4.0).ceil();
    }

    out
}

/// Moves the floating toolbar back next to the selection after the selection moved, was resized
/// or was restored by undo/redo, using the same placement as when the toolbar first opened.
///
/// Does nothing once the user has dragged the toolbar by hand (`toolbar_user_moved`), before the
/// toolbar window is shown, or during scroll capture. The secondary bar's above/below side is left
/// to the toolbar's own render pass, which re-checks it against the new position.
pub fn snap_toolbar_to_selection(session: &mut CaptureSession) {
    if session.toolbar_user_moved
        || session.is_scroll_active()
        || EMBEDDED_TOOLBAR_IN_OVERLAY
        || !session.toolbar_promoted
    {
        return;
    }
    let (win_w, win_h) = session.toolbar_last_size;
    let pill_w = (win_w - TOOLTIP_PAD_X * 2.0).max(1.0);
    let ((main_x, main_y), _) = session.compute_toolbar_initial_layout(
        pill_w,
        session.toolbar_pill_h,
        TOOLBAR_SECONDARY_HEIGHT,
    );
    if session.toolbar_main_origin_tl == Some((main_x, main_y)) {
        return;
    }
    session.toolbar_main_origin_tl = Some((main_x, main_y));
    let win_x = (main_x - TOOLTIP_PAD_X).round();
    let win_y = (main_y - session.toolbar_extra_top - TOOLTIP_PAD_TOP).round();
    seepui_platform::set_window_frame_top_left(
        CAPTURE_TOOLBAR_TITLE,
        f64::from(win_x),
        f64::from(win_y),
        f64::from(win_w),
        f64::from(win_h),
    );
}

/// Renders the dedicated borderless transparent floating toolbar window (`capture_toolbar_window`).
///
/// - Includes generous transparent top/bottom/side headroom (`TOOLTIP_PAD_*`) so CPUI tooltips
///   float cleanly outside the toolbar pill without ever overlapping buttons.
/// - Dynamically stacks the secondary options bar ABOVE or BELOW the main toolbar pill based on
///   available screen space, keeping the main toolbar pill stationary on screen when toggling.
/// - Switches seamlessly into the live scrolling-capture control bar when `live_scroll` is active.
pub fn render_toolbar(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    // Process any open native Save FileDialog before rendering or closing.
    if app.handle_pending_save_dialog(ui) {
        ui.request_repaint_after(Duration::from_millis(32));
        return;
    }

    let is_editing = app
        .state
        .active_capture
        .as_ref()
        .is_some_and(|s| s.stage == CaptureStage::Editing && !s.is_closing());
    let should_stay_open = is_editing
        && (!EMBEDDED_TOOLBAR_IN_OVERLAY
            || app
                .state
                .active_capture
                .as_ref()
                .is_some_and(CaptureSession::is_scroll_active));
    if !should_stay_open {
        ui.close_window();
        return;
    }

    render_toolbar_impl(app, ui, None);
}

/// Renders the capture toolbar embedded directly inside the fullscreen capture overlay window
/// (used on Linux during non-scroll editing so placement under the selection is exact on both
/// Wayland and X11).
pub fn render_embedded_toolbar(
    app: &mut SeePuiApp,
    ui: &mut Ui<'_>,
    ctx: EmbeddedToolbarContext,
) {
    if app.state.config.toolbar.is_disabled() {
        return;
    }
    let visible = app.state.active_capture.as_ref().is_some_and(|s| {
        s.stage == CaptureStage::Editing
            && !s.is_closing()
            && !s.is_scroll_active()
            && !s.toolbar_hidden_for_drag
    });
    if !visible {
        if let Some(session) = app.state.active_capture.as_mut() {
            session.toolbar_embedded_rect = None;
        }
        return;
    }
    render_toolbar_impl(app, ui, Some(ctx));
}

fn render_toolbar_impl(
    app: &mut SeePuiApp,
    ui: &mut Ui<'_>,
    embedded_ctx: Option<EmbeddedToolbarContext>,
) {
    let is_embedded = embedded_ctx.is_some();

    if !is_embedded {
        // Elevate the native toolbar window above the fullscreen capture overlay and exclude it from
        // screen capture (`NSWindowSharingType::None` / `WDA_EXCLUDEFROMCAPTURE`) so it never appears
        // in live scroll captures.
        if let Some(session) = app.state.active_capture.as_mut()
            && !session.toolbar_promoted
            && seepui_platform::promote_capture_toolbar_window(CAPTURE_TOOLBAR_TITLE)
        {
            session.toolbar_promoted = true;
            session.ime_window_level_active = false;
            if let Some((main_x, main_y)) = session.toolbar_main_origin_tl {
                let extra_top = session.toolbar_extra_top;
                let win_x = (main_x - TOOLTIP_PAD_X).round();
                let win_y = (main_y - extra_top - TOOLTIP_PAD_TOP).round();
                let (win_w, win_h) = session.toolbar_last_size;
                seepui_platform::set_window_frame_top_left(
                    CAPTURE_TOOLBAR_TITLE,
                    f64::from(win_x),
                    f64::from(win_y),
                    f64::from(win_w),
                    f64::from(win_h),
                );
            }
            let owner_title = (!session.is_scroll_active())
                .then(|| capture_overlay_title(session.active_monitor_id));
            seepui_platform::sync_capture_toolbar_owner(
                CAPTURE_TOOLBAR_TITLE,
                owner_title.as_deref(),
            );
        }

        // Keep macOS toolbar window level in sync with IME state (level 19 when typing text/watermark).
        app.sync_capture_ime_window_level();

        // Allow keyboard shortcuts (Esc, Enter -> Copy, Delete, Undo/Redo, Cmd/Ctrl+C) even when toolbar has focus.
        if handle_capture_shortcuts(app, ui) {
            return;
        }
    }

    let native_drag = is_embedded || seepui_platform::supports_native_window_drag();

    // Process deferred drag starting strictly on the frame AFTER mouse-down once pointer movement
    // exceeds 4px, so simple clicks never move or flash the toolbar.
    let mut is_actively_moving_toolbar = false;
    if let Some(ctx) = embedded_ctx {
        if let Some(session) = app.state.active_capture.as_mut()
            && let Some(mut drag) = session.toolbar_drag
        {
            let still_down = !ui.input().released && ui.input().down;
            if !still_down {
                session.toolbar_drag = None;
                if drag.moving {
                    session.toolbar_user_moved = true;
                    session.toolbar_main_origin_tl =
                        Some((drag.last_win_x as f32, drag.last_win_y as f32));
                }
            } else {
                if let Some((mx, my)) = ui.input().pointer {
                    let dx = f64::from(mx) - drag.mouse_x0;
                    let dy = f64::from(my) - drag.mouse_y0;
                    if !drag.moving && dx.hypot(dy) >= 4.0 {
                        drag.moving = true;
                        session.toolbar_user_moved = true;
                    }
                    if drag.moving {
                        is_actively_moving_toolbar = true;
                        let max_x = (ctx.canvas_rect.x + ctx.canvas_rect.w - 64.0)
                            .max(ctx.canvas_rect.x + 8.0);
                        let max_y = (ctx.canvas_rect.y + ctx.canvas_rect.h - 48.0)
                            .max(ctx.canvas_rect.y + 8.0);
                        let nx = (drag.win_x0 + dx)
                            .clamp(f64::from(ctx.canvas_rect.x + 8.0), f64::from(max_x))
                            .round();
                        let ny = (drag.win_y0 + dy)
                            .clamp(f64::from(ctx.canvas_rect.y + 8.0), f64::from(max_y))
                            .round();
                        drag.last_win_x = nx;
                        drag.last_win_y = ny;
                        session.toolbar_main_origin_tl = Some((nx as f32, ny as f32));
                        ui.set_cursor(CursorIcon::Grabbing);
                    }
                }
                session.toolbar_drag = Some(drag);
                ui.request_repaint_after(Duration::from_millis(8));
            }
        }
    } else if native_drag {
        if let Some(session) = app.state.active_capture.as_mut()
            && let Some(mut drag) = session.toolbar_drag {
                let still_down =
                    !ui.input().released && seepui_platform::primary_mouse_button_down();
                if !still_down {
                    session.toolbar_drag = None;
                    // Sync main-pill screen origin after drag ends so secondary bar flip uses live position.
                    if drag.moving {
                        // A hand-placed toolbar stays put instead of following the selection.
                        session.toolbar_user_moved = true;
                        if let Some((wx, wy, _, _)) =
                            seepui_platform::get_window_frame_top_left(CAPTURE_TOOLBAR_TITLE)
                        {
                            let extra_top = if !session.is_scroll_active() {
                                session.toolbar_extra_top
                            } else {
                                0.0
                            };
                            session.toolbar_main_origin_tl = Some((
                                wx as f32 + TOOLTIP_PAD_X,
                                wy as f32 + TOOLTIP_PAD_TOP + extra_top,
                            ));
                        }
                    }
                } else {
                    if let Some((mx, my)) = seepui_platform::current_mouse_location_screen() {
                        let dx = mx - drag.mouse_x0;
                        let dy = my - drag.mouse_y0;
                        if !drag.moving && dx.hypot(dy) >= 4.0 {
                            drag.moving = true;
                        }
                        if drag.moving {
                            is_actively_moving_toolbar = true;
                            let nx = (drag.win_x0 + dx).round();
                            let ny = (drag.win_y0 + dy).round();
                            if nx != drag.last_win_x || ny != drag.last_win_y {
                                seepui_platform::set_window_origin_screen(
                                    CAPTURE_TOOLBAR_TITLE,
                                    nx,
                                    ny,
                                );
                                drag.last_win_x = nx;
                                drag.last_win_y = ny;
                            }
                            ui.set_cursor(CursorIcon::Grabbing);
                        }
                    }
                    session.toolbar_drag = Some(drag);
                    ui.request_repaint_after(Duration::from_millis(8));
                }
            }
    } else if let Some(session) = app.state.active_capture.as_mut() {
        session.toolbar_drag = None;
    }

    let (
        active_tool,
        can_undo,
        can_redo,
        color_picker_open,
        color_picker_hsv,
        color_picker_hex,
        watermark_text,
        ocr_mode,
        ocr_loading,
        ocr_line_count,
        ocr_has_selection,
        ocr_panel_visible,
        ocr_has_error,
        ocr_copied_recently,
        live_scroll_info,
        is_stitched,
        style_bar_tool,
        style_bar_style,
        editing_selected_id,
        monitor_bounds,
    ) = {
        let Some(s) = app.state.active_capture.as_ref() else {
            ui.close_window();
            return;
        };
        let scroll_info = s.live_scroll.as_ref().map(|ls| {
            let warn = ls
                .warning_until
                .is_some_and(|u| std::time::Instant::now() < u);
            (
                ls.frame_count,
                ls.stitched_width,
                ls.stitched_height,
                ls.auto_scroll_dir,
                ls.show_preview,
                warn,
            )
        });
        let display_scale = s.display_scale_factor();
        let (bar_tool, bar_style, sel_id) = if let Some(draft) = s.text_draft.as_ref() {
            let mut st = s.document.style;
            st.color = draft.color;
            st.font_size = (draft.font_size / display_scale.max(1.0)).clamp(10.0, 64.0);
            (ToolKind::Text, st, None)
        } else if let Some(sel_id) = s.selected_annotation {
            if let Some(ann) = s.document.annotation(sel_id) {
                (
                    ann.tool_kind(),
                    style_from_annotation(ann, s.document.style, display_scale),
                    Some(sel_id),
                )
            } else {
                (s.document.active_tool, s.document.style, None)
            }
        } else {
            (s.document.active_tool, s.document.style, None)
        };
        let line_count = s.ocr_result.as_ref().map_or(0, |r| r.lines.len());
        let has_sel = s.ocr_mode && !s.ocr_selection.is_empty();
        let copied_recently = s
            .ocr_copied_notice
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() <= Duration::from_millis(1200));
        (
            s.document.active_tool,
            s.document.can_undo(),
            s.document.can_redo(),
            s.color_picker_open,
            s.color_picker_hsv,
            s.color_picker_hex.clone(),
            s.watermark_text.clone(),
            s.ocr_mode,
            s.ocr_loading,
            line_count,
            has_sel,
            s.ocr_panel_visible,
            s.ocr_error.is_some(),
            copied_recently,
            scroll_info,
            s.is_stitched_image,
            bar_tool,
            bar_style,
            sel_id,
            s.monitor_bounds,
        )
    };

    if live_scroll_info.is_some_and(|i| i.5) || ocr_copied_recently || ocr_loading {
        ui.request_repaint_after(Duration::from_millis(120));
    }

    let scroll_active = live_scroll_info.is_some();
    let theme = ui.theme();
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let active_fg = theme.accent_foreground;
    let accent = theme.accent;
    let warning_color = theme.warning;
    let toolbar_cfg = app.state.config.toolbar.clone();
    let icon_px = toolbar_cfg.icon_px();
    let icon_cell = toolbar_cell_size(icon_px, theme.control_height);

    let main_pill_h = toolbar_pill_height(icon_px, theme.control_height);
    let secondary_pill_h = TOOLBAR_SECONDARY_HEIGHT;
    let has_secondary = !scroll_active && (ocr_mode || style_bar_tool.supports_thickness());
    let color_picker_visible = has_secondary
        && !ocr_mode
        && style_bar_tool.supports_color()
        && !(style_bar_tool == ToolKind::Brush && style_bar_style.brush_mosaic)
        && color_picker_open;
    let picker_extra_h = if color_picker_visible {
        TOOLBAR_ROW_GAP + COLOR_PICKER_PANEL_HEIGHT
    } else {
        0.0
    };
    let extra_stack_h = if has_secondary {
        TOOLBAR_ROW_GAP + secondary_pill_h + picker_extra_h
    } else {
        0.0
    };

    let base_pill_w = if scroll_active {
        596.0
    } else {
        compute_toolbar_pill_width(theme.control_height, icon_px, &toolbar_cfg.items, is_stitched)
    };
    let target_h = main_pill_h + extra_stack_h + TOOLTIP_PAD_TOP + TOOLTIP_PAD_BOTTOM;

    // For embedded overlay mode (Linux), compute canvas-local toolbar position directly from the
    // active selection so it always anchors cleanly beneath the selection even after smart-select.
    let embedded_main_origin: Option<(f32, f32)> = embedded_ctx.map(|ctx| {
        let (user_moved, saved_origin, sel_img) = app
            .state
            .active_capture
            .as_ref()
            .map(|s| (s.toolbar_user_moved, s.toolbar_main_origin_tl, s.selection_rect))
            .unwrap_or((false, None, None));
        if user_moved && let Some((ox, oy)) = saved_origin {
            let max_x = (ctx.canvas_rect.x + ctx.canvas_rect.w - base_pill_w - 8.0)
                .max(ctx.canvas_rect.x + 8.0);
            let max_y = (ctx.canvas_rect.y + ctx.canvas_rect.h - main_pill_h - 8.0)
                .max(ctx.canvas_rect.y + 8.0);
            (
                ox.clamp(ctx.canvas_rect.x + 8.0, max_x).round(),
                oy.clamp(ctx.canvas_rect.y + 8.0, max_y).round(),
            )
        } else {
            let sel_rect = if let Some(sel) = sel_img {
                let sx = ctx.img_rect.w / ctx.img_w.max(1.0);
                let sy = ctx.img_rect.h / ctx.img_h.max(1.0);
                Rect::new(
                    ctx.img_rect.x + sel.x * sx,
                    ctx.img_rect.y + sel.y * sy,
                    sel.width * sx,
                    sel.height * sy,
                )
            } else {
                ctx.canvas_rect
            };
            compute_embedded_toolbar_origin(ctx.canvas_rect, sel_rect, base_pill_w, main_pill_h)
        }
    });

    // Sticky hysteresis for secondary bar placement: stay on the current side (ABOVE or BELOW)
    // and only flip when the current side runs out of space while the opposite side can fit it.
    let prev_above = app
        .state
        .active_capture
        .as_ref()
        .is_some_and(|s| s.toolbar_secondary_above);
    let secondary_above = if has_secondary {
        if let (Some(ctx), Some((_, main_y))) = (embedded_ctx, embedded_main_origin) {
            let room_below = (ctx.canvas_rect.y + ctx.canvas_rect.h) - (main_y + main_pill_h);
            let room_above = main_y - ctx.canvas_rect.y;
            let needed = extra_stack_h + 12.0;
            if prev_above {
                !(room_above < needed && room_below >= needed)
            } else {
                room_below < needed && room_above >= needed
            }
        } else {
            let current_main_y = app
                .state
                .active_capture
                .as_ref()
                .and_then(|s| s.toolbar_main_origin_tl.map(|(_, y)| y))
                .or_else(|| {
                    seepui_platform::get_window_frame_top_left(CAPTURE_TOOLBAR_TITLE)
                        .map(|(_, wy, _, _)| wy as f32 + TOOLTIP_PAD_TOP)
                });
            if let Some(main_y) = current_main_y {
                let room_below =
                    (monitor_bounds.y + monitor_bounds.height) - (main_y + main_pill_h);
                let room_above = main_y - monitor_bounds.y;
                let needed_below = extra_stack_h + TOOLTIP_PAD_BOTTOM + 12.0;
                let needed_above = extra_stack_h + TOOLTIP_PAD_TOP + 12.0;
                if prev_above {
                    !(room_above < needed_above && room_below >= needed_below)
                } else {
                    room_below < needed_below && room_above >= needed_above
                }
            } else {
                prev_above
            }
        }
    } else {
        prev_above
    };

    let icon_grip = app.icons.get(LucideIcon::GripVertical, muted_fg);
    let icon_undo = app.icons.get(
        LucideIcon::Undo2,
        if can_undo { fg } else { muted_fg.alpha(0.42) },
    );
    let icon_redo = app.icons.get(
        LucideIcon::Redo2,
        if can_redo { fg } else { muted_fg.alpha(0.42) },
    );
    let icon_mosaic_brush = app.icons.get(
        LucideIcon::Grid3x3,
        if style_bar_tool == ToolKind::Brush && style_bar_style.brush_mosaic {
            active_fg
        } else {
            fg
        },
    );
    let icon_scroll = app.icons.get(
        LucideIcon::ScrollText,
        if scroll_active { active_fg } else { fg },
    );
    let icon_scroll_auto_up = app.icons.get(
        LucideIcon::ArrowUp,
        if live_scroll_info.is_some_and(|i| i.3 == AutoScrollDirection::Up) {
            active_fg
        } else {
            fg
        },
    );
    let icon_scroll_auto_down = app.icons.get(
        LucideIcon::ArrowDown,
        if live_scroll_info.is_some_and(|i| i.3 == AutoScrollDirection::Down) {
            active_fg
        } else {
            fg
        },
    );
    let icon_scroll_preview = app.icons.get(
        LucideIcon::Crop,
        if live_scroll_info.is_some_and(|i| i.4) {
            active_fg
        } else {
            fg
        },
    );
    let icon_scroll_reset = app.icons.get(LucideIcon::RotateCcw, fg);
    let icon_scroll_edit = app.icons.get(LucideIcon::Brush, fg);
    let icon_ocr = app
        .icons
        .get(LucideIcon::ScanText, if ocr_mode { active_fg } else { fg });
    let icon_copy_primary = app.icons.get(LucideIcon::Copy, active_fg);
    let icon_copy_fg = app.icons.get(LucideIcon::Copy, fg);
    let icon_ocr_panel = app.icons.get(LucideIcon::Type, fg);
    let icon_save = app.icons.get(LucideIcon::Save, fg);
    let icon_pin = app.icons.get(LucideIcon::Pin, fg);
    let icon_close = app.icons.get(LucideIcon::X, fg);
    let icon_confirm = app.icons.get(LucideIcon::Check, active_fg);

    let tool_hk = app.state.config.hotkeys.tools.clone();
    let undo_hk = if cfg!(target_os = "macos") {
        "Cmd+Z"
    } else {
        "Ctrl+Z"
    };
    let redo_hk = if cfg!(target_os = "macos") {
        "Cmd+Shift+Z"
    } else {
        "Ctrl+Shift+Z"
    };
    let mut toolbar_specs: Vec<ToolbarButtonSpec> = Vec::new();
    for item in &toolbar_cfg.items {
        let spec = match item {
            ToolbarItem::Scroll if is_stitched => continue,
            ToolbarItem::Rectangle
            | ToolbarItem::Line
            | ToolbarItem::Ellipse
            | ToolbarItem::Arrow
            | ToolbarItem::Brush
            | ToolbarItem::Highlighter
            | ToolbarItem::Mosaic
            | ToolbarItem::Text
            | ToolbarItem::Watermark
            | ToolbarItem::Eraser => {
                let Some(tool) = toolbar_item_tool(*item) else {
                    continue;
                };
                let selected = !ocr_mode && !scroll_active && active_tool == tool;
                let tint = if selected { active_fg } else { fg };
                let bmp = app.icons.get(lucide_for_tool(tool), tint);
                let label = tool_label(tool);
                let hk_spec = match tool {
                    ToolKind::Rectangle => tool_hk.rect.as_str(),
                    ToolKind::Line => tool_hk.line.as_str(),
                    ToolKind::Ellipse => tool_hk.ellipse.as_str(),
                    ToolKind::Arrow => tool_hk.arrow.as_str(),
                    ToolKind::Brush => tool_hk.brush.as_str(),
                    ToolKind::Highlighter => tool_hk.highlighter.as_str(),
                    ToolKind::Mosaic => tool_hk.mosaic.as_str(),
                    ToolKind::Text => tool_hk.text.as_str(),
                    ToolKind::Watermark => tool_hk.watermark.as_str(),
                    ToolKind::Eraser => tool_hk.eraser.as_str(),
                    ToolKind::Select => "",
                };
                ToolbarButtonSpec {
                    item: *item,
                    bmp,
                    tip: with_shortcut_tip(&label, hk_spec),
                    selected,
                    disabled: false,
                    primary: selected,
                }
            }
            ToolbarItem::Undo => ToolbarButtonSpec {
                item: *item,
                bmp: icon_undo.clone(),
                tip: with_shortcut_tip(&t!("action-undo").to_string(), undo_hk),
                selected: false,
                disabled: !can_undo,
                primary: false,
            },
            ToolbarItem::Redo => ToolbarButtonSpec {
                item: *item,
                bmp: icon_redo.clone(),
                tip: with_shortcut_tip(&t!("action-redo").to_string(), redo_hk),
                selected: false,
                disabled: !can_redo,
                primary: false,
            },
            ToolbarItem::Scroll => ToolbarButtonSpec {
                item: *item,
                bmp: icon_scroll.clone(),
                tip: with_shortcut_tip(&t!("action-scroll").to_string(), &tool_hk.scroll),
                selected: scroll_active,
                disabled: false,
                primary: false,
            },
            ToolbarItem::Ocr => ToolbarButtonSpec {
                item: *item,
                bmp: icon_ocr.clone(),
                tip: with_shortcut_tip(&t!("action-ocr").to_string(), &tool_hk.ocr),
                selected: false,
                // Builds without OCR (non-macOS `--no-default-features`) keep the button visible but inert.
                disabled: !seepui_ocr::OCR_AVAILABLE,
                primary: ocr_mode,
            },
            ToolbarItem::Save => ToolbarButtonSpec {
                item: *item,
                bmp: icon_save.clone(),
                tip: with_shortcut_tip(&t!("action-save").to_string(), &tool_hk.save),
                selected: false,
                disabled: false,
                primary: false,
            },
            ToolbarItem::Pin => ToolbarButtonSpec {
                item: *item,
                bmp: icon_pin.clone(),
                tip: with_shortcut_tip(&t!("action-pin").to_string(), &tool_hk.pin),
                selected: false,
                disabled: false,
                primary: false,
            },
            ToolbarItem::Close => ToolbarButtonSpec {
                item: *item,
                bmp: icon_close.clone(),
                tip: t!("action-close").to_string(),
                selected: false,
                disabled: false,
                primary: false,
            },
            ToolbarItem::Confirm => ToolbarButtonSpec {
                item: *item,
                bmp: icon_confirm.clone(),
                tip: t!("action-confirm").to_string(),
                selected: false,
                disabled: false,
                primary: true,
            },
        };
        toolbar_specs.push(spec);
    }
    let mut actions = ToolbarActions::default();
    let mut updated_color: Option<RgbaColor> = None;
    let mut updated_color_from_preset = false;
    let mut updated_picker_hsv: Option<(f32, f32, f32)> = None;
    let mut updated_picker_hex: Option<String> = None;
    let mut toggle_color_picker = false;
    let mut close_color_picker = false;
    let mut toggle_brush_mosaic = false;
    let mut updated_stroke: Option<f32> = None;
    let mut updated_mosaic: Option<u32> = None;
    let mut updated_font: Option<f32> = None;
    let mut updated_watermark_text: Option<String> = None;
    let mut updated_watermark_opacity: Option<f32> = None;
    let mut toggle_watermark_tiled = false;
    let mut measured_pill_w = base_pill_w;
    let mut arm_native_drag = false;

    let embedded_placement = embedded_ctx.zip(embedded_main_origin).map(|(ctx, (mx, my))| {
        let new_extra_top = if has_secondary && secondary_above {
            extra_stack_h
        } else {
            0.0
        };
        let total_h = main_pill_h + extra_stack_h;
        let max_y = (ctx.canvas_rect.y + ctx.canvas_rect.h - total_h - 8.0)
            .max(ctx.canvas_rect.y + 8.0);
        let oy = (my - new_extra_top)
            .clamp(ctx.canvas_rect.y + 8.0, max_y)
            .round();
        let ox = mx.round();
        (ox, oy, mx, my, new_extra_top)
    });

    let render_pills = |ui: &mut Ui<'_>| {
        if let Some((frames, w, h, auto_dir, show_preview, is_warning)) = live_scroll_info {
            // Live Scroll Capture control bar (`snapit`-style).
            let scroll_row = ui
                .container(
                    Style::row()
                        .h(main_pill_h)
                        .gap(4)
                        .px(8)
                        .rounded(10)
                        .items_center(),
                )
                .bg_surface()
                .bordered();

            let mut scroll_btn_hovered = false;

            let scroll_body = |ui: &mut Ui<'_>| {
                if native_drag {
                    let (_, grip_resp) = ui
                        .container(Style::row().px(4).py(5).rounded(6).items_center())
                        .children_with_response(|ui| {
                            ui.image(&icon_grip).size(16.0, 16.0);
                        });
                    if !is_actively_moving_toolbar && grip_resp.hovered() {
                        ui.set_cursor(CursorIcon::Grab);
                    }
                    if grip_resp.pressed() || (ui.input().pressed && grip_resp.hovered()) {
                        arm_native_drag = true;
                    }
                } else {
                    ui.container(Style::row().px(4).py(5).rounded(6).items_center())
                        .drag_window()
                        .children(|ui| {
                            ui.image(&icon_grip).size(16.0, 16.0);
                        });
                }

                ui.container(Style::row().px(4).items_center())
                    .text_size(12)
                    .text_color(if is_warning { warning_color } else { fg })
                    .children(|ui| {
                        if is_warning {
                            ui.text(t!("scroll-slow-down"));
                        } else {
                            ui.text(t!(
                                "scroll-live-status",
                                frames = frames,
                                width = w,
                                height = h
                            ));
                        }
                    });

                ui.vertical_separator();

                let auto_up = auto_dir == AutoScrollDirection::Up;
                let auto_up_tip = if auto_up {
                    t!("action-scroll-auto-stop")
                } else {
                    t!("action-scroll-auto-up")
                };
                let auto_up_btn = ui
                    .button(&auto_up_tip)
                    .icon(&icon_scroll_auto_up)
                    .icon_only()
                    .tooltip(&auto_up_tip);
                let auto_up_resp = if auto_up {
                    auto_up_btn.primary()
                } else {
                    auto_up_btn.ghost()
                }
                .response();
                if auto_up_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if auto_up_resp.clicked() {
                    actions.scroll_auto_up_toggle = true;
                }

                let auto_down = auto_dir == AutoScrollDirection::Down;
                let auto_down_tip = if auto_down {
                    t!("action-scroll-auto-stop")
                } else {
                    t!("action-scroll-auto-down")
                };
                let auto_down_btn = ui
                    .button(&auto_down_tip)
                    .icon(&icon_scroll_auto_down)
                    .icon_only()
                    .tooltip(&auto_down_tip);
                let auto_down_resp = if auto_down {
                    auto_down_btn.primary()
                } else {
                    auto_down_btn.ghost()
                }
                .response();
                if auto_down_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if auto_down_resp.clicked() {
                    actions.scroll_auto_down_toggle = true;
                }

                let prev_tip = t!("action-scroll-preview");
                let prev_btn = ui
                    .button(&prev_tip)
                    .icon(&icon_scroll_preview)
                    .icon_only()
                    .tooltip(&prev_tip);
                let prev_resp = if show_preview {
                    prev_btn.primary()
                } else {
                    prev_btn.ghost()
                }
                .response();
                if prev_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if prev_resp.clicked() {
                    actions.scroll_preview_toggle = true;
                }

                let reset_resp = ui
                    .button(t!("action-scroll-reset"))
                    .icon(&icon_scroll_reset)
                    .icon_only()
                    .ghost()
                    .tooltip(t!("action-scroll-reset"))
                    .response();
                if reset_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if reset_resp.clicked() {
                    actions.scroll_reset = true;
                }

                ui.vertical_separator();

                let edit_resp = ui
                    .button(t!("action-scroll-edit"))
                    .icon(&icon_scroll_edit)
                    .icon_only()
                    .ghost()
                    .tooltip(t!("action-scroll-edit"))
                    .response();
                if edit_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if edit_resp.clicked() {
                    actions.scroll_finish_edit = true;
                }

                let save_resp = ui
                    .button(t!("action-save"))
                    .icon(&icon_save)
                    .icon_only()
                    .ghost()
                    .tooltip(t!("action-save"))
                    .response();
                if save_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if save_resp.clicked() {
                    actions.scroll_finish_save = true;
                }

                let pin_resp = ui
                    .button(t!("action-pin"))
                    .icon(&icon_pin)
                    .icon_only()
                    .ghost()
                    .tooltip(t!("action-pin"))
                    .response();
                if pin_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if pin_resp.clicked() {
                    actions.scroll_finish_pin = true;
                }

                let cancel_resp = ui
                    .button(t!("action-cancel"))
                    .icon(&icon_close)
                    .icon_only()
                    .ghost()
                    .tooltip(t!("action-cancel"))
                    .response();
                if cancel_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if cancel_resp.clicked() {
                    actions.scroll_cancel = true;
                }

                let confirm_resp = ui
                    .button(t!("action-confirm"))
                    .icon(&icon_confirm)
                    .icon_only()
                    .primary()
                    .tooltip(t!("action-confirm"))
                    .response();
                if confirm_resp.hovered() {
                    scroll_btn_hovered = true;
                }
                if confirm_resp.clicked() {
                    actions.scroll_finish_confirm = true;
                }
            };

            let (_, resp) = scroll_row.children_with_response(scroll_body);
            if resp.rect().w > 1.0 {
                measured_pill_w = (resp.rect().w + 6.0).ceil().max(460.0);
            }
            if native_drag && resp.pressed() && !scroll_btn_hovered {
                arm_native_drag = true;
            }
            return;
        }

        // If toolbar is near the bottom of the display, stack color picker + secondary bar ABOVE main bar!
        if has_secondary && secondary_above {
            if color_picker_visible {
                let cp_out =
                    render_color_picker_panel(ui, color_picker_hsv, &color_picker_hex, &icon_close);
                if cp_out.color.is_some() {
                    updated_color = cp_out.color;
                }
                updated_picker_hsv = Some(cp_out.hsv);
                updated_picker_hex = Some(cp_out.hex);
                close_color_picker |= cp_out.close;
                measured_pill_w = measured_pill_w.max(cp_out.measured_w);
            }
            if ocr_mode {
                let out = render_secondary_ocr_bar(
                    ui,
                    ocr_loading,
                    ocr_line_count,
                    ocr_has_selection,
                    ocr_panel_visible,
                    ocr_has_error,
                    ocr_copied_recently,
                    &icon_copy_primary,
                    &icon_copy_fg,
                    &icon_ocr_panel,
                    &icon_close,
                    fg,
                );
                actions.ocr_copy_all |= out.copy_all;
                actions.ocr_copy_selected |= out.copy_selected;
                actions.ocr_toggle_panel |= out.toggle_panel;
                actions.ocr_exit |= out.exit;
                if out.measured_w > 1.0 {
                    measured_pill_w = measured_pill_w.max(out.measured_w);
                }
            } else {
                let out = render_secondary_style_bar(
                    ui,
                    style_bar_tool,
                    style_bar_style,
                    &watermark_text,
                    color_picker_open,
                    &icon_mosaic_brush,
                    fg,
                    accent,
                );
                if out.color.is_some() {
                    updated_color = out.color;
                    updated_color_from_preset = true;
                }
                if out.stroke.is_some() {
                    updated_stroke = out.stroke;
                }
                if out.mosaic.is_some() {
                    updated_mosaic = out.mosaic;
                }
                if out.font.is_some() {
                    updated_font = out.font;
                }
                if out.watermark_text.is_some() {
                    updated_watermark_text = out.watermark_text;
                }
                if out.watermark_opacity.is_some() {
                    updated_watermark_opacity = out.watermark_opacity;
                }
                toggle_watermark_tiled |= out.watermark_tiled_toggle;
                toggle_brush_mosaic |= out.brush_mosaic_toggle;
                toggle_color_picker |= out.toggle_color_picker;
                if out.measured_w > 1.0 {
                    measured_pill_w = measured_pill_w.max(out.measured_w);
                }
            }
        }

        // Main icon-only Lucide toolbar row:
        // [Grip] [Rect Line Circle Arrow Brush Highlighter Mosaic Text Watermark] | [Undo Redo] | [Scroll OCR Save Pin Close Confirm]
        let main_row = ui
            .container(
                Style::row()
                    .h(main_pill_h)
                    .gap(4)
                    .px(8)
                    .rounded(10)
                    .items_center(),
            )
            .bg_surface()
            .bordered();

        let mut any_btn_hovered = false;

        let main_row_body = |ui: &mut Ui<'_>| {
            if native_drag {
                let (_, grip_resp) = ui
                    .container(Style::row().px(4).py(5).rounded(6).items_center())
                    .children_with_response(|ui| {
                        ui.image(&icon_grip).size(16.0, 16.0);
                    });
                if !is_actively_moving_toolbar && grip_resp.hovered() {
                    ui.set_cursor(CursorIcon::Grab);
                }
                if grip_resp.pressed() || (ui.input().pressed && grip_resp.hovered()) {
                    arm_native_drag = true;
                }
            } else {
                ui.container(Style::row().px(4).py(5).rounded(6).items_center())
                    .drag_window()
                    .children(|ui| {
                        ui.image(&icon_grip).size(16.0, 16.0);
                    });
            }

            let mut prev_group: Option<u8> = None;
            for spec in &toolbar_specs {
                let group = spec.item.group();
                if let Some(prev) = prev_group
                    && prev != group {
                        ui.vertical_separator();
                    }
                prev_group = Some(group);

                let resp = toolbar_icon_button(
                    ui,
                    &spec.bmp,
                    icon_px,
                    icon_cell,
                    spec.primary || spec.selected,
                    spec.disabled,
                    &theme,
                    &spec.tip,
                );
                if resp.hovered() {
                    any_btn_hovered = true;
                }
                if !spec.disabled && resp.clicked() {
                    match spec.item {
                        ToolbarItem::Rectangle => {
                            actions.selected_tool = Some(ToolKind::Rectangle)
                        }
                        ToolbarItem::Line => actions.selected_tool = Some(ToolKind::Line),
                        ToolbarItem::Ellipse => actions.selected_tool = Some(ToolKind::Ellipse),
                        ToolbarItem::Arrow => actions.selected_tool = Some(ToolKind::Arrow),
                        ToolbarItem::Brush => actions.selected_tool = Some(ToolKind::Brush),
                        ToolbarItem::Highlighter => {
                            actions.selected_tool = Some(ToolKind::Highlighter)
                        }
                        ToolbarItem::Mosaic => actions.selected_tool = Some(ToolKind::Mosaic),
                        ToolbarItem::Text => actions.selected_tool = Some(ToolKind::Text),
                        ToolbarItem::Watermark => {
                            actions.selected_tool = Some(ToolKind::Watermark)
                        }
                        ToolbarItem::Eraser => actions.selected_tool = Some(ToolKind::Eraser),
                        ToolbarItem::Undo => actions.undo = true,
                        ToolbarItem::Redo => actions.redo = true,
                        ToolbarItem::Scroll => actions.scroll_toggle = true,
                        ToolbarItem::Ocr => actions.ocr = true,
                        ToolbarItem::Save => actions.save = true,
                        ToolbarItem::Pin => actions.pin = true,
                        ToolbarItem::Close => actions.close = true,
                        ToolbarItem::Confirm => actions.confirm = true,
                    }
                }
            }
        };

        let (_, row_resp) = main_row.children_with_response(main_row_body);
        if row_resp.rect().w > 1.0 {
            measured_pill_w = measured_pill_w.max((row_resp.rect().w + 4.0).ceil());
        }
        if native_drag && row_resp.pressed() && !any_btn_hovered {
            arm_native_drag = true;
        }

        // Standard placement: render secondary options/OCR bar + optional color picker BELOW main bar.
        if has_secondary && !secondary_above {
            if ocr_mode {
                let out = render_secondary_ocr_bar(
                    ui,
                    ocr_loading,
                    ocr_line_count,
                    ocr_has_selection,
                    ocr_panel_visible,
                    ocr_has_error,
                    ocr_copied_recently,
                    &icon_copy_primary,
                    &icon_copy_fg,
                    &icon_ocr_panel,
                    &icon_close,
                    fg,
                );
                actions.ocr_copy_all |= out.copy_all;
                actions.ocr_copy_selected |= out.copy_selected;
                actions.ocr_toggle_panel |= out.toggle_panel;
                actions.ocr_exit |= out.exit;
                if out.measured_w > 1.0 {
                    measured_pill_w = measured_pill_w.max(out.measured_w);
                }
            } else {
                let out = render_secondary_style_bar(
                    ui,
                    style_bar_tool,
                    style_bar_style,
                    &watermark_text,
                    color_picker_open,
                    &icon_mosaic_brush,
                    fg,
                    accent,
                );
                if out.color.is_some() {
                    updated_color = out.color;
                    updated_color_from_preset = true;
                }
                if out.stroke.is_some() {
                    updated_stroke = out.stroke;
                }
                if out.mosaic.is_some() {
                    updated_mosaic = out.mosaic;
                }
                if out.font.is_some() {
                    updated_font = out.font;
                }
                if out.watermark_text.is_some() {
                    updated_watermark_text = out.watermark_text;
                }
                if out.watermark_opacity.is_some() {
                    updated_watermark_opacity = out.watermark_opacity;
                }
                toggle_watermark_tiled |= out.watermark_tiled_toggle;
                toggle_brush_mosaic |= out.brush_mosaic_toggle;
                toggle_color_picker |= out.toggle_color_picker;
                if out.measured_w > 1.0 {
                    measured_pill_w = measured_pill_w.max(out.measured_w);
                }
                if color_picker_visible {
                    let cp_out = render_color_picker_panel(
                        ui,
                        color_picker_hsv,
                        &color_picker_hex,
                        &icon_close,
                    );
                    if cp_out.color.is_some() {
                        updated_color = cp_out.color;
                    }
                    updated_picker_hsv = Some(cp_out.hsv);
                    updated_picker_hex = Some(cp_out.hex);
                    close_color_picker |= cp_out.close;
                    measured_pill_w = measured_pill_w.max(cp_out.measured_w);
                }
            }
        }
    };

    if let Some((ox, oy, mx, my, new_extra_top)) = embedded_placement {
        ui.overlay(Place::At(ox, oy))
            .style(Style::column().gap(TOOLBAR_ROW_GAP))
            .children(render_pills);
        let total_h = (main_pill_h + extra_stack_h).ceil();
        let total_w = measured_pill_w.ceil();
        if let Some(session) = app.state.active_capture.as_mut() {
            session.toolbar_main_origin_tl = Some((mx, my));
            session.toolbar_had_secondary = has_secondary;
            session.toolbar_secondary_above = secondary_above;
            session.toolbar_extra_top = new_extra_top;
            session.toolbar_embedded_rect = Some((ox, oy, total_w, total_h));
        }
        // Arm deferred in-overlay drag on mouse-down when gripping the drag handle or empty pill margin.
        if arm_native_drag && !is_actively_moving_toolbar && !ui.input().released {
            let already_armed = app
                .state
                .active_capture
                .as_ref()
                .is_some_and(|s| s.toolbar_drag.is_some());
            if !already_armed
                && let Some((mx0, my0)) = ui.input().pointer
            {
                if let Some(session) = app.state.active_capture.as_mut() {
                    session.toolbar_drag = Some(ToolbarDragState {
                        mouse_x0: f64::from(mx0),
                        mouse_y0: f64::from(my0),
                        win_x0: f64::from(mx),
                        win_y0: f64::from(my),
                        last_win_x: f64::from(mx),
                        last_win_y: f64::from(my),
                        moving: false,
                    });
                }
                ui.request_repaint_after(Duration::from_millis(8));
            }
        }
    } else {
        // Transparent outer padding leaves clean breathing room for CPUI tooltips above & below the pills.
        ui.container(
            Style::column()
                .w_fill()
                .h_fill()
                .px(TOOLTIP_PAD_X)
                .py(TOOLTIP_PAD_TOP)
                .gap(TOOLBAR_ROW_GAP),
        )
        .children(render_pills);

        // Resize & atomically reposition the native toolbar window when secondary bar toggles/flips
        // so the main toolbar pill stays rock-steady on screen across macOS, Windows, and X11!
        let can_resize_window = !is_actively_moving_toolbar;
        if can_resize_window {
            let target_w = (measured_pill_w + TOOLTIP_PAD_X * 2.0).ceil();
            let target_size = (target_w, target_h);
            if let Some(session) = app.state.active_capture.as_mut() {
                let new_extra_top = if has_secondary && secondary_above {
                    extra_stack_h
                } else {
                    0.0
                };
                let size_changed = (session.toolbar_last_size.0 - target_size.0).abs() >= 1.0
                    || (session.toolbar_last_size.1 - target_size.1).abs() >= 1.0;
                let side_changed = session.toolbar_secondary_above != secondary_above;
                let secondary_changed = session.toolbar_had_secondary != has_secondary;
                let extra_top_changed = (session.toolbar_extra_top - new_extra_top).abs() >= 0.5;
                if size_changed || side_changed || secondary_changed || extra_top_changed {
                    let prev_extra_top = session.toolbar_extra_top;

                    // When the user hasn't dragged the toolbar by hand, trust our computed
                    // selection-anchored origin instead of reading back the OS window frame
                    // (which on X11/WM initial frames may still reflect WM smart-placement).
                    let (main_x, main_y) = if !session.toolbar_user_moved
                        && let Some(desired) = session.toolbar_main_origin_tl
                    {
                        desired
                    } else if let Some((cur_x, cur_y, _, _)) =
                        seepui_platform::get_window_frame_top_left(CAPTURE_TOOLBAR_TITLE)
                    {
                        (
                            cur_x as f32 + TOOLTIP_PAD_X,
                            cur_y as f32 + TOOLTIP_PAD_TOP + prev_extra_top,
                        )
                    } else {
                        session.toolbar_main_origin_tl.unwrap_or((0.0, 0.0))
                    };
                    let win_x = (main_x - TOOLTIP_PAD_X).round();
                    let win_y = (main_y - new_extra_top - TOOLTIP_PAD_TOP).round();
                    session.toolbar_main_origin_tl = Some((main_x, main_y));

                    if !seepui_platform::set_window_frame_top_left(
                        CAPTURE_TOOLBAR_TITLE,
                        f64::from(win_x),
                        f64::from(win_y),
                        f64::from(target_size.0),
                        f64::from(target_size.1),
                    ) {
                        ui.set_window_size(target_size.0, target_size.1);
                    }
                    let owner_title = (!session.is_scroll_active())
                        .then(|| capture_overlay_title(session.active_monitor_id));
                    seepui_platform::sync_capture_toolbar_owner(
                        CAPTURE_TOOLBAR_TITLE,
                        owner_title.as_deref(),
                    );

                    session.toolbar_last_size = target_size;
                    session.toolbar_had_secondary = has_secondary;
                    session.toolbar_secondary_above = secondary_above;
                    session.toolbar_extra_top = new_extra_top;
                }
            }
        }

        // Arm deferred native drag on mouse-down ONLY when gripping the drag handle or empty pill margin
        // (never on toolbar buttons or the secondary style bar / thickness slider).
        if native_drag && arm_native_drag && !is_actively_moving_toolbar && !ui.input().released {
            let already_armed = app
                .state
                .active_capture
                .as_ref()
                .is_some_and(|s| s.toolbar_drag.is_some());
            if !already_armed
                && let (Some((mx0, my0)), Some((wx0, wy0))) = (
                    seepui_platform::current_mouse_location_screen(),
                    seepui_platform::get_window_origin_screen(CAPTURE_TOOLBAR_TITLE),
                )
            {
                if let Some(session) = app.state.active_capture.as_mut() {
                    session.toolbar_drag = Some(ToolbarDragState {
                        mouse_x0: mx0,
                        mouse_y0: my0,
                        win_x0: wx0,
                        win_y0: wy0,
                        last_win_x: wx0,
                        last_win_y: wy0,
                        moving: false,
                    });
                }
                ui.request_repaint_after(Duration::from_millis(8));
            }
        }
    }

    // Apply style changes to both active tool defaults and live text draft / selected annotation / watermark.
    let mut refocus_overlay = false;
    if let Some(session) = app.state.active_capture.as_mut() {
        let mut watermark_dirty = false;

        if let Some(hsv) = updated_picker_hsv {
            session.color_picker_hsv = hsv;
        }
        if let Some(hex) = updated_picker_hex {
            session.color_picker_hex = hex;
        }
        if close_color_picker {
            session.color_picker_open = false;
        } else if toggle_color_picker {
            session.color_picker_open = !session.color_picker_open;
            if session.color_picker_open {
                session.color_picker_hsv = rgb_to_hsv(style_bar_style.color);
                session.color_picker_hex = format_hex(style_bar_style.color);
            }
        }
        if toggle_brush_mosaic {
            session.document.update_active_style(|s| {
                s.brush_mosaic = !s.brush_mosaic;
                if s.brush_mosaic && s.stroke_width < 10.0 {
                    s.stroke_width = 18.0;
                } else if !s.brush_mosaic && s.stroke_width > 16.0 {
                    s.stroke_width = 3.0;
                }
            });
            if session.document.style.brush_mosaic {
                session.color_picker_open = false;
            }
        }
        if let Some(txt) = updated_watermark_text {
            session.watermark_text = txt;
            watermark_dirty = true;
        }
        if let Some(op) = updated_watermark_opacity {
            session
                .document
                .update_active_style(|s| s.watermark_opacity = op);
            watermark_dirty = true;
        }
        if toggle_watermark_tiled {
            session
                .document
                .update_active_style(|s| s.watermark_tiled = !s.watermark_tiled);
            if session.document.style.watermark_tiled {
                ensure_tiled_watermark(session);
            } else {
                watermark_dirty = true;
            }
        }
        if let Some(c) = updated_color {
            session.document.update_active_style(|s| s.color = c);
            if updated_color_from_preset {
                session.color_picker_hsv = rgb_to_hsv(c);
                session.color_picker_hex = format_hex(c);
                session.color_picker_open = false;
            }
            if style_bar_tool == ToolKind::Watermark {
                watermark_dirty = true;
            } else if let Some(draft) = session.text_draft.as_mut() {
                draft.color = c;
                session.bump_revision();
                refocus_overlay = true;
            } else if let Some(sel_id) = editing_selected_id {
                let mut is_baked = false;
                if session.document.update_annotation(sel_id, |a| {
                    a.color = c;
                    is_baked = a.is_mosaic_effect();
                }) {
                    if is_baked || session.document.has_eraser_annotations() {
                        session.refresh_mosaic_layer();
                    } else {
                        session.bump_revision();
                    }
                }
            }
        }
        if let Some(w) = updated_stroke {
            session.document.update_active_style(|s| s.stroke_width = w);
            if let Some(sel_id) = editing_selected_id {
                let mut is_baked_ann = false;
                if session.document.update_annotation(sel_id, |a| {
                    a.stroke_width = w;
                    match &mut a.shape {
                        AnnotationShape::Arrow { head_length, .. } => {
                            *head_length = arrow_head_length_for_stroke(w);
                        }
                        AnnotationShape::MosaicBrush { .. }
                        | AnnotationShape::Highlighter { .. } => {
                            is_baked_ann = true;
                        }
                        _ => {}
                    }
                }) {
                    if is_baked_ann || session.document.has_eraser_annotations() {
                        session.refresh_mosaic_layer();
                    } else {
                        session.bump_revision();
                    }
                }
            }
        }
        if let Some(b) = updated_mosaic {
            session
                .document
                .update_active_style(|s| s.mosaic_block_size = b);
            if let Some(sel_id) = editing_selected_id
                && session
                    .document
                    .update_annotation(sel_id, |a| match &mut a.shape {
                        AnnotationShape::Mosaic { block_size, .. }
                        | AnnotationShape::MosaicBrush { block_size, .. } => {
                            *block_size = b;
                        }
                        _ => {}
                    })
                {
                    session.refresh_mosaic_layer();
                }
        }
        if let Some(f) = updated_font {
            let display_scale = session.display_scale_factor();
            let img_font_size = f * display_scale;
            session.document.update_active_style(|s| s.font_size = f);
            if style_bar_tool == ToolKind::Watermark {
                watermark_dirty = true;
            } else if let Some(draft) = session.text_draft.as_mut() {
                draft.font_size = img_font_size;
                session.bump_revision();
                refocus_overlay = true;
            } else if let Some(sel_id) = editing_selected_id
                && session.document.update_annotation(sel_id, |a| {
                    if let AnnotationShape::Text { font_size, .. } = &mut a.shape {
                        *font_size = img_font_size;
                    }
                }) {
                    if session.document.has_eraser_annotations() {
                        session.refresh_mosaic_layer();
                    } else {
                        session.bump_revision();
                    }
                }
        }
        if watermark_dirty {
            sync_active_watermarks(session, editing_selected_id);
        }
    }

    // Apply toolbar button actions.
    if let Some(tool) = actions.selected_tool {
        if let Some(session) = app.state.active_capture.as_mut() {
            let had_draft = if let Some(draft) = session.text_draft.take() {
                commit_text_draft(session, draft);
                true
            } else {
                false
            };
            session.color_picker_open = false;
            let was_ocr = session.ocr_mode;
            if session.document.active_tool == tool && !session.ocr_mode {
                session.document.set_active_tool(ToolKind::Select);
            } else {
                session.document.set_active_tool(tool);
                session.ocr_mode = false;
                if tool == ToolKind::Text {
                    refocus_overlay = true;
                } else if tool == ToolKind::Watermark && session.document.style.watermark_tiled {
                    ensure_tiled_watermark(session);
                }
            }
            let had_selected = session.selected_annotation.take().is_some();
            if had_draft || had_selected || was_ocr {
                session.bump_revision();
            }
        }
        app.sync_capture_ime_window_level();
    }
    if actions.undo {
        apply_undo(app);
    }
    if actions.redo {
        apply_redo(app);
    }
    if actions.scroll_toggle {
        if let Some(session) = app.state.active_capture.as_mut() {
            if let Some(draft) = session.text_draft.take() {
                commit_text_draft(session, draft);
            }
            session.selected_annotation = None;
            session.color_picker_open = false;
        }
        app.begin_scroll_capture();
    }
    if actions.scroll_auto_up_toggle {
        app.toggle_scroll_auto(AutoScrollDirection::Up);
    }
    if actions.scroll_auto_down_toggle {
        app.toggle_scroll_auto(AutoScrollDirection::Down);
    }
    if actions.scroll_preview_toggle {
        app.toggle_scroll_preview();
    }
    if actions.scroll_reset {
        app.reset_scroll_capture();
    }
    if actions.scroll_finish_edit {
        app.finish_scroll_capture_to_edit();
    }
    if actions.scroll_finish_save {
        app.finish_scroll_capture_and_save(ui);
        return;
    }
    if actions.scroll_finish_pin {
        app.finish_scroll_capture_and_pin(ui);
        return;
    }
    if actions.scroll_finish_confirm {
        app.finish_scroll_capture_and_copy(ui);
        return;
    }
    if actions.scroll_cancel {
        app.cancel_scroll_capture();
    }
    if actions.ocr {
        if let Some(session) = app.state.active_capture.as_mut() {
            if let Some(draft) = session.text_draft.take() {
                commit_text_draft(session, draft);
            }
            session.selected_annotation = None;
            session.color_picker_open = false;
        }
        app.run_ocr_on_active_capture();
    }
    if actions.ocr_copy_all
        && let Some(full_text) = app
            .state
            .active_capture
            .as_ref()
            .and_then(|s| s.ocr_result.as_ref())
            .map(|r| r.full_text())
            .filter(|t| !t.is_empty())
        {
            ui.copy_text(&full_text);
            app.state.status_message = t!("status-copied-text").to_string();
            if let Some(session) = app.state.active_capture.as_mut() {
                session.ocr_copied_notice =
                    Some((t!("ocr-copied").to_string(), std::time::Instant::now()));
            }
        }
    if actions.ocr_copy_selected
        && let Some(sel_text) = app
            .state
            .active_capture
            .as_ref()
            .and_then(|s| {
                s.ocr_result
                    .as_ref()
                    .map(|r| s.ocr_selection.selected_text(r))
            })
            .filter(|t| !t.is_empty())
        {
            ui.copy_text(&sel_text);
            app.state.status_message = t!("status-copied-text").to_string();
            if let Some(session) = app.state.active_capture.as_mut() {
                session.ocr_copied_notice =
                    Some((t!("ocr-copied").to_string(), std::time::Instant::now()));
            }
        }
    if actions.ocr_toggle_panel
        && let Some(session) = app.state.active_capture.as_mut() {
            session.ocr_panel_visible = !session.ocr_panel_visible;
        }
    if actions.ocr_exit {
        app.exit_ocr_mode();
    }
    if actions.save {
        app.save_active_capture(ui);
        return;
    }
    if actions.pin {
        app.pin_active_capture(ui);
        return;
    }
    if actions.close {
        app.begin_capture_fade_out(true);
        if !is_embedded {
            ui.close_window();
        }
        return;
    }
    if actions.confirm {
        app.copy_active_capture_and_finish(ui);
        return;
    }

    if refocus_overlay && !is_embedded {
        app.request_focus_overlay();
    }
}

fn with_shortcut_tip(label: &str, spec: &str) -> String {
    let hint = format_shortcut_hint(spec);
    if hint.is_empty() {
        label.to_owned()
    } else {
        format!("{label}({hint})")
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_width_follows_enabled_items_and_icon_size() {
        let all = compute_toolbar_pill_width(32.0, 16.0, &ToolbarItem::ALL, false);
        let few = compute_toolbar_pill_width(
            32.0,
            16.0,
            &[ToolbarItem::Rectangle, ToolbarItem::Save],
            false,
        );
        assert!(few < all);
        let big = compute_toolbar_pill_width(32.0, 26.0, &ToolbarItem::ALL, false);
        assert!(big > all);
        // Scroll is dropped for stitched captures, so the pill gets narrower.
        let stitched = compute_toolbar_pill_width(32.0, 16.0, &ToolbarItem::ALL, true);
        assert!(stitched < all);
        // Empty config yields just the grip + chrome width.
        let empty = compute_toolbar_pill_width(32.0, 16.0, &[], false);
        assert!(empty > 0.0 && empty < few);
    }

    #[test]
    fn toolbar_window_metrics_hug_pill_without_blocking_selection_handles() {
        let (pill_w, pill_h, win_w, win_h) = toolbar_window_metrics(
            &ToolbarConfig::default(),
            32.0,
            false,
        );
        assert_eq!(TOOLTIP_PAD_TOP, 0.0);
        assert_eq!(TOOLTIP_PAD_BOTTOM, 0.0);
        assert_eq!(TOOLTIP_PAD_X, 0.0);
        assert_eq!(win_w, pill_w);
        assert_eq!(win_h, pill_h);

        // Toolbar placed below or above selection leaves >= 10px clearance (> 7px handle hit radius).
        let canvas = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let mid_sel = Rect::new(400.0, 300.0, 500.0, 300.0);
        let (_, below_y) = compute_embedded_toolbar_origin(canvas, mid_sel, pill_w, pill_h);
        assert!(below_y >= mid_sel.y + mid_sel.h + 10.0);

        let low_sel = Rect::new(400.0, 760.0, 500.0, 300.0);
        let (_, above_y) = compute_embedded_toolbar_origin(canvas, low_sel, pill_w, pill_h);
        assert!(above_y + pill_h <= low_sel.y - 10.0);
    }

    #[test]
    fn every_drawing_item_maps_to_a_tool() {
        for item in ToolbarItem::ALL {
            if item.is_drawing() {
                assert!(toolbar_item_tool(item).is_some(), "{item:?}");
            } else {
                assert!(toolbar_item_tool(item).is_none(), "{item:?}");
            }
        }
    }

    #[test]
    fn embedded_toolbar_anchors_below_small_selection_and_falls_back_for_large_selection() {
        let canvas = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let pill_w = 500.0;
        let pill_h = 46.0;

        // Large selection reaching near the bottom falls back inside bottom.
        let large_sel = Rect::new(20.0, 10.0, 1880.0, 1060.0);
        let (_, ly) = compute_embedded_toolbar_origin(canvas, large_sel, pill_w, pill_h);
        assert_eq!(ly, 1080.0 - pill_h - 16.0);

        // Small smart-selected region anchors directly 10px below its bottom edge.
        let small_sel = Rect::new(300.0, 200.0, 260.0, 140.0);
        let (sx, sy) = compute_embedded_toolbar_origin(canvas, small_sel, pill_w, pill_h);
        assert_eq!(sy, 200.0 + 140.0 + 10.0);
        assert_eq!(sx, (300.0 + 260.0 - pill_w).max(12.0));
    }
}
