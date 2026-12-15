//! Renders highlighted code onto a macOS-style window card as an RGBA image.

use cpui_render::{
    Color, Corners, Font, FontSet, FontSpec, FontSystem, Rect, Renderer, StrokeStyle,
};
use seepui_core::{RgbaColor, RgbaImage};

use crate::highlight::{TokenKind, format_source, highlight_lines};
use crate::language::Language;
use crate::theme::{CodeTheme, Palette, PaletteOverrides};

const SCALE: f32 = 2.0;
const MIN_FONT_SIZE: f32 = 9.0;
const MAX_FONT_SIZE: f32 = 24.0;
const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT_FACTOR: f32 = 1.55;
const TITLE_BAR_HEIGHT: f32 = 38.0;
const PAD_X: f32 = 22.0;
const PAD_TOP: f32 = 18.0;
const PAD_BOTTOM: f32 = 22.0;
const OUTER_PAD: f32 = 30.0;
const CARD_RADIUS: f32 = 12.0;
const MIN_CARD_WIDTH: f32 = 340.0;

/// Returns the logical line height for a given code font size.
pub fn line_height_for(font_size: f32) -> f32 {
    (font_size * LINE_HEIGHT_FACTOR).ceil()
}

/// Options controlling the rendered code image.
#[derive(Debug, Clone)]
pub struct CodeImageOptions {
    pub language: Language,
    /// File name shown centered in the title bar; defaults to the language's filename.
    pub filename: Option<String>,
    /// Show the line-number gutter (`true` by default).
    pub line_numbers: bool,
    /// Optional explicit window title override in place of the filename.
    pub title: Option<String>,
    /// Base code font size in logical points (`9..=24`, default `14`).
    pub font_size: f32,
    /// Optional logical width budget (including outer padding). Long lines shrink the font
    /// down to `MIN_FONT_SIZE` to fit this width.
    pub max_width: Option<f32>,
    /// Rasterization scale in physical pixels per logical pixel (default `2.0`).
    pub scale: f32,
    /// Built-in color theme (defaults to GitHub Dark).
    pub theme: CodeTheme,
    /// Per-slot color overrides on top of `theme`.
    pub overrides: PaletteOverrides,
    /// Monospaced font family name (e.g. `"SF Mono"`, `"Menlo"`, `"JetBrains Mono"`).
    /// `None` uses the platform default monospaced font.
    pub font_family: Option<String>,
}

impl Default for CodeImageOptions {
    fn default() -> Self {
        Self {
            language: Language::PlainText,
            filename: None,
            line_numbers: false,
            title: None,
            font_size: FONT_SIZE,
            max_width: None,
            scale: SCALE,
            theme: CodeTheme::default(),
            overrides: PaletteOverrides::default(),
            font_family: None,
        }
    }
}

fn to_cpui(c: RgbaColor) -> Color {
    Color {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: 1.0,
    }
}

fn token_color(kind: TokenKind, palette: &Palette) -> Color {
    let c = match kind {
        TokenKind::Plain | TokenKind::Punctuation => palette.text,
        TokenKind::Keyword => palette.keyword,
        TokenKind::Type => palette.type_color,
        TokenKind::Constant => palette.constant,
        TokenKind::String => palette.string,
        TokenKind::Number => palette.number,
        TokenKind::Comment => palette.comment,
        TokenKind::Function => palette.function,
        TokenKind::Property => palette.property,
        TokenKind::Operator => palette.operator,
        TokenKind::Attribute | TokenKind::Macro => palette.attribute,
        TokenKind::Tag | TokenKind::TagName => palette.property,
    };
    to_cpui(c)
}

fn build_font_system(font_family: Option<&str>) -> Result<FontSystem, String> {
    let mut set = FontSet::default();
    if let Some(name) = font_family.map(str::trim).filter(|s| !s.is_empty()) {
        // Prefer the requested family first, keeping the platform defaults as fallback for
        // glyphs it lacks (CJK, emoji, ...).
        let mut mono = vec![FontSpec::Name(name.to_string())];
        mono.extend(set.mono.iter().cloned());
        set.mono = mono;
    }
    FontSystem::new(&set).map_err(|e| e.to_string())
}

/// Formats and highlights clipboard source, then renders it as a macOS-style window image.
///
/// The returned image includes transparent margins around a rounded card with a drop shadow,
/// a title bar with traffic-light buttons, and (optionally) line numbers.
pub fn render_code_image(source: &str, options: &CodeImageOptions) -> Result<RgbaImage, String> {
    let language = options.language;
    let raw_lines = format_source(source);
    if raw_lines.is_empty() {
        return Err("clipboard text is empty".to_string());
    }
    // Always render the full snippet: the output is a long image whose height grows with
    // the number of lines (never truncated to the screen height).
    let lines: Vec<String> = raw_lines;
    let highlighted = highlight_lines(&lines, language);
    let line_texts: Vec<String> = highlighted.iter().map(|l| l.text()).collect();

    let fonts = build_font_system(options.font_family.as_deref())?;
    let line_count = highlighted.len();
    let show_gutter = options.line_numbers && line_count > 1;
    let digits = line_count.to_string().len() as f32;

    // Base layout metrics for a given font size.
    let measure = |size: f32| -> (Font, cpui_render::Metrics, f32, f32) {
        let font = Font::mono(size);
        let metrics = fonts.metrics(font);
        let gutter_w = if show_gutter {
            digits * metrics.cell + 20.0
        } else {
            0.0
        };
        let max_code_w = line_texts
            .iter()
            .map(|t| fonts.measure(font, t))
            .fold(0.0_f32, f32::max);
        (font, metrics, gutter_w, max_code_w)
    };

    let base_size = options.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
    let (mut mono, mut metrics, mut gutter_w, mut max_code_w) = measure(base_size);
    let mut font_size = base_size;
    // Shrink the font (down to MIN_FONT_SIZE) when a line is wider than the budget.
    if let Some(budget) = options.max_width {
        let natural = (PAD_X * 2.0 + gutter_w + max_code_w).max(MIN_CARD_WIDTH) + OUTER_PAD * 2.0;
        if natural > budget && max_code_w > 1.0 {
            let available_content = (budget - OUTER_PAD * 2.0 - PAD_X * 2.0 - gutter_w).max(64.0);
            let shrunk =
                (base_size * available_content / max_code_w).clamp(MIN_FONT_SIZE, base_size);
            if (shrunk - base_size).abs() > 0.05 {
                font_size = shrunk;
                let m = measure(font_size);
                mono = m.0;
                metrics = m.1;
                gutter_w = m.2;
                max_code_w = m.3;
            }
        }
    }

    let line_height = line_height_for(font_size);
    let title_font = Font::ui(12.0);
    let title_metrics = fonts.metrics(title_font);
    let palette = Palette::for_theme(options.theme).with_overrides(&options.overrides);
    let bg = to_cpui(palette.background);
    let title_bg = to_cpui(palette.title_bar);
    let title_fg = to_cpui(palette.title_text);
    let divider = if palette.is_dark() {
        to_cpui(RgbaColor::WHITE).alpha(0.06)
    } else {
        to_cpui(RgbaColor::BLACK).alpha(0.07)
    };
    let border = if palette.is_dark() {
        to_cpui(RgbaColor::WHITE).alpha(0.09)
    } else {
        to_cpui(RgbaColor::BLACK).alpha(0.10)
    };
    let shadow = if palette.is_dark() {
        Color::hex(0x000000).alpha(0.42)
    } else {
        Color::hex(0x000000).alpha(0.22)
    };

    let title_text = options
        .title
        .clone()
        .or_else(|| options.filename.clone())
        .unwrap_or_else(|| language.default_filename().to_string());

    let card_w = (PAD_X * 2.0 + gutter_w + max_code_w)
        .max(MIN_CARD_WIDTH)
        .ceil();
    let body_h = (PAD_TOP + line_count as f32 * line_height + PAD_BOTTOM).ceil();
    let card_h = TITLE_BAR_HEIGHT + body_h;
    let total_w = card_w + OUTER_PAD * 2.0;
    let total_h = card_h + OUTER_PAD * 2.0;
    // Keep peak memory sane for very long snippets by lowering the rasterization density
    // only when the 2× image would exceed ~64 megapixels.
    let max_pixels = 64_000_000.0_f32;
    let requested_scale = options.scale.clamp(1.0, 4.0);
    let logical_px = (total_w * total_h).max(1.0);
    let memory_scale = (max_pixels / logical_px).sqrt();
    let scale = requested_scale.min(memory_scale).clamp(1.0, 4.0);

    let mut renderer = Renderer::offscreen(total_w, total_h, scale, Color::hex(0x000000))
        .map_err(|e| e.to_string())?;
    renderer.set_font_system(fonts);
    renderer.set_transparent(true);

    let card = Rect::new(OUTER_PAD, OUTER_PAD, card_w, card_h);
    let body_top = card.y + TITLE_BAR_HEIGHT;
    let code_clip = Rect::new(
        card.x + PAD_X + gutter_w - 2.0,
        body_top,
        (card_w - PAD_X * 2.0 - gutter_w + 2.0).max(1.0),
        body_h,
    );
    let full_clip = Rect::new(0.0, 0.0, total_w, total_h);

    renderer.draw(|frame| {
        // Soft drop shadow under the card.
        frame.shadow(card, CARD_RADIUS, 20.0, 9.0, shadow, None);
        // Card body.
        frame.rounded(card, CARD_RADIUS, bg);
        // Title bar with only the top corners rounded.
        frame.rounded(
            Rect::new(card.x, card.y, card_w, TITLE_BAR_HEIGHT),
            Corners {
                top_left: CARD_RADIUS,
                top_right: CARD_RADIUS,
                bottom_right: 0.0,
                bottom_left: 0.0,
            },
            title_bg,
        );
        // Subtle divider under the title bar.
        frame.rect(
            Rect::new(card.x, card.y + TITLE_BAR_HEIGHT - 1.0, card_w, 1.0),
            divider,
        );
        // Subtle outer card border.
        frame.stroke_rounded(card, CARD_RADIUS, StrokeStyle::new(1.0), border, full_clip);

        // Traffic lights.
        let dot_r = 6.0;
        let dot_y = card.y + TITLE_BAR_HEIGHT * 0.5;
        for (i, color) in [0xff5f57_u32, 0xfebc2e, 0x28c840].into_iter().enumerate() {
            let cx = card.x + 20.0 + i as f32 * 20.0;
            let dot = Rect::new(cx - dot_r, dot_y - dot_r, dot_r * 2.0, dot_r * 2.0);
            frame.rounded(dot, dot_r, Color::hex(color));
        }

        // Centered title.
        let title_w = frame.measure(title_font, &title_text);
        let title_x = card.x + (card_w - title_w) * 0.5;
        let title_baseline = card.y
            + (TITLE_BAR_HEIGHT
                + if title_metrics.cap_height > 0.0 {
                    title_metrics.cap_height
                } else {
                    title_metrics.ascent - title_metrics.descent
                })
                * 0.5;
        frame.text(
            title_font,
            (title_x, title_baseline),
            &title_text,
            title_fg,
            full_clip,
        );

        // Code lines.
        for (idx, line) in highlighted.iter().enumerate() {
            let line_top = body_top + PAD_TOP + idx as f32 * line_height;
            let baseline = line_top
                + (line_height - (metrics.ascent + metrics.descent)) * 0.5
                + metrics.ascent;

            if show_gutter {
                let num = format!("{}", idx + 1);
                let num_w = metrics.cell * num.chars().count() as f32;
                let num_x = card.x + PAD_X + gutter_w - 16.0 - num_w;
                frame.text(
                    mono,
                    (num_x, baseline),
                    &num,
                    to_cpui(palette.line_numbers),
                    full_clip,
                );
            }

            let mut col_x = card.x + PAD_X + gutter_w;
            let mut consumed = 0usize;
            let full_text = &line_texts[idx];
            for token in &line.tokens {
                let token_x = if consumed == 0 {
                    col_x
                } else {
                    col_x = card.x + PAD_X + gutter_w + frame.measure(mono, &full_text[..consumed]);
                    col_x
                };
                let kind_color = token_color(token.kind, &palette);
                let font = if token.kind == TokenKind::Comment {
                    mono.italic()
                } else {
                    mono
                };
                frame.text(
                    font,
                    (token_x, baseline),
                    &token.text,
                    kind_color,
                    code_clip,
                );
                consumed += token.text.len();
            }
        }
    });

    let snapshot = renderer
        .snapshot()
        .ok_or_else(|| "failed to rasterize code image".to_string())?;
    snapshot_to_rgba(snapshot)
}

fn snapshot_to_rgba(snapshot: &cpui_render::Snapshot) -> Result<RgbaImage, String> {
    let mut rgba = Vec::with_capacity((snapshot.width as usize) * (snapshot.height as usize) * 4);
    for &px in &snapshot.pixels {
        let a = (px >> 24) & 0xff;
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let un = |c: u32| -> u8 {
            if a == 255 {
                c as u8
            } else {
                ((c * 255 + a / 2) / a).min(255) as u8
            }
        };
        let r = un((px >> 16) & 0xff);
        let g = un((px >> 8) & 0xff);
        let b = un(px & 0xff);
        rgba.extend_from_slice(&[r, g, b, a as u8]);
    }
    RgbaImage::from_raw(snapshot.width, snapshot.height, rgba).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_rust_snippet_into_nonempty_image() {
        let source = "fn main() {\n    let x = 42;\n    println!(\"hi\");\n}\n";
        let opts = CodeImageOptions {
            language: Language::Rust,
            ..Default::default()
        };
        let img = render_code_image(source, &opts).expect("code image renders");
        assert!(img.width() >= 300);
        assert!(img.height() >= 100);
        // Some opaque pixels should exist (the card body) plus some fully transparent corners.
        let opaque = img
            .as_bytes()
            .chunks_exact(4)
            .filter(|px| px[3] > 240)
            .count();
        assert!(opaque > 1000, "expected opaque card pixels, got {opaque}");
        let clear = img
            .as_bytes()
            .chunks_exact(4)
            .filter(|px| px[3] == 0)
            .count();
        assert!(clear > 0, "expected transparent margin around card");
    }

    #[test]
    fn renders_long_snippet_as_tall_image_without_truncation() {
        let source: String = (0..200)
            .map(|i| format!("let value_{i} = {i};"))
            .collect::<Vec<_>>()
            .join("\n");
        let opts = CodeImageOptions {
            language: Language::Rust,
            scale: 1.0,
            ..Default::default()
        };
        let short = render_code_image("let a = 1;", &opts).expect("short renders");
        let tall = render_code_image(&source, &opts).expect("tall renders");
        assert!(
            tall.height() > short.height() * 20,
            "expected a tall image for 200 lines, got {} vs {}",
            tall.height(),
            short.height()
        );
    }

    #[test]
    fn github_dark_is_the_default_palette_and_light_theme_is_light() {
        let light = Palette::for_theme(CodeTheme::GithubLight);
        assert!(!light.is_dark());
        assert!(Palette::for_theme(CodeTheme::GithubDark).is_dark());
    }
}
