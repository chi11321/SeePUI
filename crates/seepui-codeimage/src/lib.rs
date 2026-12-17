//! Clipboard → syntax-highlighted code image.
//!
//! This crate is UI-framework agnostic except for glyph rasterization via `cpui-render`:
//! it detects the language of a clipboard snippet, highlights it with a small built-in
//! lexer, and renders the result into an [`RgbaImage`] styled as a window card over a
//! themed backdrop, with bundled Geist, Geist Mono and Newsreader fonts.

pub mod highlight;
mod keywords;
pub mod language;
pub mod render;
pub mod theme;

pub use highlight::{
    HighlightedLine, Token, TokenKind, format_source, format_source_limited, highlight_lines,
};
pub use language::{Language, detect};
pub use render::{CodeImageOptions, FitCanvas, render_code_image};
pub use theme::{BackgroundStyle, CardStyle, CodeTheme, Palette, PaletteOverrides};

/// Returns the installed monospaced font family names usable for the code image font picker.
/// The list is computed once and cached for the process lifetime.
pub fn installed_monospace_families() -> &'static [String] {
    use std::sync::OnceLock;
    static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        cpui_render::installed_fonts()
            .iter()
            .filter(|family| family.monospaced)
            .map(|family| family.name.clone())
            .collect()
    })
}
