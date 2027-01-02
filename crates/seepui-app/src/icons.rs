use std::collections::HashMap;

use cpui::{Bitmap, Color};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options as UsvgOptions, Resolvers, Tree};
#[cfg(any(target_os = "macos", test))]
use seepui_core::RgbaImage;

const APP_ICON_SVG: &str = include_str!("../assets/brand/seepui-icon.svg");

/// Rasterizes an SVG string into straight (non-premultiplied) RGBA bytes of `size_px × size_px`.
fn rasterize_svg_rgba(svg: &str, size_px: u32) -> Vec<u8> {
    let opts = UsvgOptions::default();
    let resolvers = Resolvers::default();
    let tree = Tree::from_str(svg, &opts, &resolvers)
        .expect("embedded SeePUI brand icon SVG must parse");

    let mut pixmap = Pixmap::new(size_px, size_px).expect("valid app icon pixmap size");
    let svg_size = tree.size();
    let sx = size_px as f32 / svg_size.width().max(1.0);
    let sy = size_px as f32 / svg_size.height().max(1.0);
    resvg::render(&tree, Transform::from_scale(sx, sy), &mut pixmap.as_mut());

    // Convert tiny-skia premultiplied RGBA -> straight RGBA so edges stay crisp on all backgrounds.
    let src = pixmap.data();
    let mut rgba = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        let a = px[3];
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(px);
        } else {
            let af = f32::from(a) / 255.0;
            let r = (f32::from(px[0]) / af).round().clamp(0.0, 255.0) as u8;
            let g = (f32::from(px[1]) / af).round().clamp(0.0, 255.0) as u8;
            let b = (f32::from(px[2]) / af).round().clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    rgba
}

/// Wraps `seepui-icon.svg` inside a 1024×1024 macOS HIG canvas where the squircle fills 824×824
/// (100px transparent margin on each side) with a subtle bottom drop shadow, matching `app-icon.icns`.
#[cfg(any(target_os = "macos", test))]
fn macos_hig_app_icon_svg() -> String {
    let inner = APP_ICON_SVG
        .find('>')
        .and_then(|start| {
            APP_ICON_SVG
                .rfind("</svg>")
                .map(|end| &APP_ICON_SVG[start + 1..end])
        })
        .expect("embedded SeePUI brand icon SVG must have outer <svg> tag");
    // Source squircle in 256×256 SVG is [12..244] (232px wide, rx=54).
    // Map it to [100..924] (824px wide) on a 1024×1024 canvas per Apple HIG.
    let scale = 824.0_f64 / 232.0;
    let translate = 100.0_f64 - 12.0 * scale;
    let rx = 54.0_f64 * scale;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>
    <filter id="macos-shadow" x="-15%" y="-15%" width="130%" height="135%">
      <feDropShadow dx="0" dy="12" stdDeviation="14" flood-color="#000000" flood-opacity="0.32"/>
    </filter>
  </defs>
  <rect x="100" y="100" width="824" height="824" rx="{rx:.4}" fill="#000000" filter="url(#macos-shadow)"/>
  <g transform="translate({translate:.6}, {translate:.6}) scale({scale:.8})">
{inner}
  </g>
</svg>"##
    )
}

/// Rasterizes the embedded SeePUI vector brand icon into straight (non-premultiplied) RGBA bytes.
pub fn rasterize_app_icon_rgba(size_px: u32) -> Vec<u8> {
    rasterize_svg_rgba(APP_ICON_SVG, size_px)
}

/// Renders the embedded SeePUI brand icon as a CPUI `Bitmap` (for `Options::icon` & About window).
pub fn render_app_icon_bitmap(size_px: u32) -> Bitmap {
    let rgba = rasterize_app_icon_rgba(size_px);
    Bitmap::from_rgba(size_px, size_px, rgba).expect("app icon RGBA buffer matches dimensions")
}

/// Encodes the macOS HIG-padded SeePUI brand icon as PNG bytes (for macOS Dock / App Switcher).
#[cfg(any(target_os = "macos", test))]
pub fn render_app_icon_png(size_px: u32) -> Option<Vec<u8>> {
    let svg = macos_hig_app_icon_svg();
    let rgba = rasterize_svg_rgba(&svg, size_px);
    let img = RgbaImage::from_raw(size_px, size_px, rgba).ok()?;
    img.encode_png().ok()
}

/// Lucide icons (sourced from https://lucide.dev/icons) embedded as SVGs and rasterized via `resvg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LucideIcon {
    // Annotation tools
    Minus,
    Circle,
    Square,
    ArrowUpRight,
    Brush,
    Highlighter,
    Grid3x3,
    Type,
    Stamp,
    Eraser,
    // Toolbar actions
    Undo2,
    Redo2,
    ScanText,
    ScrollText,
    ArrowUp,
    ArrowDown,
    Check,
    Copy,
    Save,
    Pin,
    X,
    GripVertical,
    // Settings & chrome
    Crop,
    History,
    Settings,
    Keyboard,
    RotateCcw,
    Trash2,
    FolderOpen,
    // Toolbar settings tab
    SquareScissors,
    // Code Image settings tab
    SquareCode,
}

impl LucideIcon {
    #[cfg(test)]
    pub const ALL: [Self; 31] = [
        Self::Minus,
        Self::Circle,
        Self::Square,
        Self::ArrowUpRight,
        Self::Brush,
        Self::Highlighter,
        Self::Grid3x3,
        Self::Type,
        Self::Stamp,
        Self::Eraser,
        Self::Undo2,
        Self::Redo2,
        Self::ScanText,
        Self::ScrollText,
        Self::ArrowUp,
        Self::ArrowDown,
        Self::Check,
        Self::Copy,
        Self::Save,
        Self::Pin,
        Self::X,
        Self::GripVertical,
        Self::Crop,
        Self::History,
        Self::Settings,
        Self::Keyboard,
        Self::RotateCcw,
        Self::Trash2,
        Self::FolderOpen,
        Self::SquareScissors,
        Self::SquareCode,
    ];

    pub const fn svg(self) -> &'static str {
        match self {
            Self::Minus => include_str!("../assets/icons/minus.svg"),
            Self::Circle => include_str!("../assets/icons/circle.svg"),
            Self::Square => include_str!("../assets/icons/square.svg"),
            Self::ArrowUpRight => include_str!("../assets/icons/arrow-up-right.svg"),
            Self::Brush => include_str!("../assets/icons/brush.svg"),
            Self::Highlighter => include_str!("../assets/icons/highlighter.svg"),
            Self::Grid3x3 => include_str!("../assets/icons/grid-3x3.svg"),
            Self::Type => include_str!("../assets/icons/type.svg"),
            Self::Stamp => include_str!("../assets/icons/stamp.svg"),
            Self::Eraser => include_str!("../assets/icons/eraser.svg"),
            Self::Undo2 => include_str!("../assets/icons/undo-2.svg"),
            Self::Redo2 => include_str!("../assets/icons/redo-2.svg"),
            Self::ScanText => include_str!("../assets/icons/scan-text.svg"),
            Self::ScrollText => include_str!("../assets/icons/scroll-text.svg"),
            Self::ArrowUp => include_str!("../assets/icons/arrow-up.svg"),
            Self::ArrowDown => include_str!("../assets/icons/arrow-down.svg"),
            Self::Check => include_str!("../assets/icons/check.svg"),
            Self::Copy => include_str!("../assets/icons/copy.svg"),
            Self::Save => include_str!("../assets/icons/save.svg"),
            Self::Pin => include_str!("../assets/icons/pin.svg"),
            Self::X => include_str!("../assets/icons/x.svg"),
            Self::GripVertical => include_str!("../assets/icons/grip-vertical.svg"),
            Self::Crop => include_str!("../assets/icons/crop.svg"),
            Self::History => include_str!("../assets/icons/history.svg"),
            Self::Settings => include_str!("../assets/icons/settings.svg"),
            Self::Keyboard => include_str!("../assets/icons/keyboard.svg"),
            Self::RotateCcw => include_str!("../assets/icons/rotate-ccw.svg"),
            Self::Trash2 => include_str!("../assets/icons/trash-2.svg"),
            Self::FolderOpen => include_str!("../assets/icons/folder-open.svg"),
            Self::SquareScissors => include_str!("../assets/icons/square-scissors.svg"),
            Self::SquareCode => include_str!("../assets/icons/square-code.svg"),
        }
    }
}

/// Renders and caches themed Lucide SVG icons and the SeePUI brand icon as Retina-sharp CPUI `Bitmap`s.
#[derive(Default)]
pub struct LucideIconCache {
    cache: HashMap<(LucideIcon, u32), Bitmap>,
    brand_cache: HashMap<u32, Bitmap>,
}

impl LucideIconCache {
    /// Returns a cached 32×32 (Retina-ready) `Bitmap` of `icon` tinted to `color`.
    pub fn get(&mut self, icon: LucideIcon, color: Color) -> Bitmap {
        let key = (icon, color_key(color));
        if !self.cache.contains_key(&key) && self.cache.len() >= 256 {
            self.cache.clear();
        }
        self.cache
            .entry(key)
            .or_insert_with(|| rasterize_lucide(icon, color, 32))
            .clone()
    }

    /// Returns a cached `size_px × size_px` `Bitmap` of the SeePUI brand icon.
    pub fn brand(&mut self, size_px: u32) -> Bitmap {
        if !self.brand_cache.contains_key(&size_px) && self.brand_cache.len() >= 16 {
            self.brand_cache.clear();
        }
        self.brand_cache
            .entry(size_px)
            .or_insert_with(|| render_app_icon_bitmap(size_px))
            .clone()
    }
}

fn color_key(c: Color) -> u32 {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    let a = (c.a.clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 24) | (g << 16) | (b << 8) | a
}

fn rasterize_lucide(icon: LucideIcon, color: Color, size_px: u32) -> Bitmap {
    // Render stroke mask in pure white, then tint alpha directly to `color` to avoid premultiply halos.
    let svg = icon.svg().replace("currentColor", "#ffffff");
    let opts = UsvgOptions::default();
    let resolvers = Resolvers::default();
    let tree = Tree::from_str(&svg, &opts, &resolvers).expect("embedded Lucide SVG must parse");

    let mut pixmap = Pixmap::new(size_px, size_px).expect("valid icon pixmap size");
    let svg_size = tree.size();
    let sx = size_px as f32 / svg_size.width().max(1.0);
    let sy = size_px as f32 / svg_size.height().max(1.0);
    resvg::render(&tree, Transform::from_scale(sx, sy), &mut pixmap.as_mut());

    let tr = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let tg = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let tb = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let ta = color.a.clamp(0.0, 1.0);

    let src = pixmap.data();
    let mut rgba = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        let out_a = (f32::from(px[3]) * ta).round().clamp(0.0, 255.0) as u8;
        if out_a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            rgba.extend_from_slice(&[tr, tg, tb, out_a]);
        }
    }

    Bitmap::from_rgba(size_px, size_px, rgba).expect("icon RGBA buffer matches dimensions")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_lucide_icons_rasterize() {
        let mut cache = LucideIconCache::default();
        for icon in LucideIcon::ALL {
            let bmp = cache.get(icon, Color::hex(0x111827));
            assert_eq!(bmp.size(), (32, 32));
        }
        let brand = cache.brand(128);
        assert_eq!(brand.size(), (128, 128));
        assert!(render_app_icon_png(128).is_some_and(|b| !b.is_empty()));
    }

    #[test]
    fn macos_dock_icon_has_apple_hig_padding() {
        let size = 256u32;
        let svg = macos_hig_app_icon_svg();
        let rgba = rasterize_svg_rgba(&svg, size);

        // Measure solid squircle bounding box (alpha > 200 excludes the soft drop shadow).
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (size, size, 0u32, 0u32);
        for y in 0..size {
            for x in 0..size {
                let a = rgba[((y * size + x) * 4 + 3) as usize];
                if a > 200 {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        // Apple HIG: 824/1024 (~80.5%) squircle with 100/1024 (~25px at 256px) padding on each side.
        let content_w = max_x - min_x + 1;
        let content_h = max_y - min_y + 1;
        assert!(
            (24..=26).contains(&min_x) && (24..=26).contains(&min_y),
            "expected ~25px HIG margin on 256px canvas, got min=({min_x}, {min_y})"
        );
        assert!(
            (204..=208).contains(&content_w) && (204..=208).contains(&content_h),
            "expected ~206px HIG squircle on 256px canvas, got {content_w}x{content_h}"
        );
    }
}
