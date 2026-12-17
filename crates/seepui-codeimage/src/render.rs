//! Renders highlighted code onto a window card over a themed backdrop as an RGBA image.

use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt::Write as _;

use cpui_render::{
    Color, ColorStop, Corners, Font, FontKind, FontSet, FontSpec, FontStack, FontSystem,
    FontWeight, Frame, GradientShape, Rect, Renderer, StrokeStyle,
};
use seepui_core::{RgbaColor, RgbaImage};

use crate::highlight::{TokenKind, format_source, highlight_line_spans};
use crate::language::Language;
use crate::theme::{
    Backdrop, BackdropBase, BackgroundStyle, CardFace, CodeTheme, Glow, GlowY, Palette,
    PaletteOverrides,
};

const SCALE: f32 = 2.0;
const MIN_FONT_SIZE: f32 = 9.0;
const MAX_FONT_SIZE: f32 = 24.0;
const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT_FACTOR: f32 = 1.55;
/// Margin between the card and the image edge; none on a transparent background.
const OUTER_PAD: f32 = 56.0;
const TITLE_BAR_HEIGHT: f32 = 44.0;
const TITLE_BAR_PAD_X: f32 = 16.0;
const DOT_SIZE: f32 = 10.0;
const DOT_GAP: f32 = 8.0;
/// Space between the dots, the title and the language badge.
const TITLE_GAP: f32 = 12.0;
const BADGE_PAD_X: f32 = 10.0;
const BADGE_PAD_Y: f32 = 5.0;
const CODE_PAD_X: f32 = 24.0;
const CODE_PAD_TOP: f32 = 16.0;
const CODE_PAD_BOTTOM: f32 = 20.0;
/// Narrowest line-number column, and the space between it and the code.
const GUTTER_MIN: f32 = 24.0;
const GUTTER_GAP: f32 = 16.0;
const MIN_CARD_WIDTH: f32 = 360.0;

/// Fonts built into the binary, under the SIL Open Font License 1.1 (see `assets/fonts`).
static GEIST_MONO: &[u8] = include_bytes!("../assets/fonts/geist/GeistMono[wght].ttf");
static GEIST: &[u8] = include_bytes!("../assets/fonts/geist/Geist[wght].ttf");
static NEWSREADER: &[u8] = include_bytes!("../assets/fonts/newsreader/Newsreader[opsz,wght].ttf");

/// Font kinds of the bundled card faces, in the order [`card_font_set`] adds them.
const SANS: FontKind = FontKind::Custom(0);
const SERIF: FontKind = FontKind::Custom(1);

thread_local! {
    /// Per-thread warm `FontSystem` cache keyed by normalized monospace font family.
    /// Keeps both the rasterized glyph atlas and `cpui-render`'s loaded font handles warm
    /// across repeated code-image renders.
    static CACHED_FONT_SYSTEM: RefCell<Option<(Option<String>, FontSystem)>> =
        const { RefCell::new(None) };
}

/// Fixed-point 16-bit reciprocal table `ceil((255 << 16) / a)` for fast branch-light
/// premultiplied-to-straight alpha conversion.
const UNPREMUL_SCALE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut a = 1usize;
    while a < 256 {
        table[a] = (255u32 << 16).div_ceil(a as u32);
        a += 1;
    }
    table
};

/// Returns the logical line height for a given code font size.
pub fn line_height_for(font_size: f32) -> f32 {
    (font_size * LINE_HEIGHT_FACTOR).ceil()
}

/// Options controlling the rendered code image.
#[derive(Debug, Clone)]
pub struct CodeImageOptions {
    pub language: Language,
    /// File name shown in the title bar; defaults to the language's filename.
    pub filename: Option<String>,
    /// Show the line-number gutter (`false` by default).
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
    /// Built-in theme (defaults to Timbre Night).
    pub theme: CodeTheme,
    /// What fills the image around the card (defaults to the theme's gradient).
    pub background: BackgroundStyle,
    /// Per-slot color overrides on top of `theme`.
    pub overrides: PaletteOverrides,
    /// Monospaced font family name (e.g. `"SF Mono"`, `"Menlo"`, `"JetBrains Mono"`).
    /// `None` uses the bundled Geist Mono.
    pub font_family: Option<String>,
    /// Renders into a fixed size instead of around the card, for previews. `None` (the default)
    /// sizes the image to the card and its margin.
    pub fit: Option<FitCanvas>,
}

/// A fixed output size, for previews. The background fills all of it and the card sits in the
/// middle, scaled down as a whole when it would come closer than `margin` to an edge. The card's
/// scale depends only on the card, so it is the same size whatever the background style.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FitCanvas {
    /// Logical width of the output.
    pub width: f32,
    /// Logical height of the output.
    pub height: f32,
    /// Smallest logical gap between the card and the output's edges.
    pub margin: f32,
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
            background: BackgroundStyle::default(),
            overrides: PaletteOverrides::default(),
            font_family: None,
            fit: None,
        }
    }
}

fn to_cpui(c: RgbaColor) -> Color {
    Color {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: f32::from(c.a) / 255.0,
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
        TokenKind::Attribute => palette.attribute,
        TokenKind::Macro => palette.macro_color,
        TokenKind::Tag | TokenKind::TagName => palette.property,
    };
    to_cpui(c)
}

/// Returns the fonts of a code image: the user's monospaced family first, then the bundled
/// Geist Mono, then the platform's own monospaced fonts for glyphs neither has (CJK, emoji, ...);
/// plus the bundled Geist and Newsreader for the title bar.
///
/// The bundled fonts have no file next to them, so comments use Geist Mono slanted rather than
/// a true italic.
fn card_font_set(family: Option<&str>) -> FontSet {
    let mut set = FontSet::default();
    let mut mono = Vec::with_capacity(set.mono.len() + 2);
    if let Some(name) = family {
        mono.push(FontSpec::Name(name.to_string()));
    }
    mono.push(FontSpec::Bytes(GEIST_MONO));
    mono.extend(set.mono.iter().cloned());
    set.mono = mono;
    let sans = set.add(FontStack::proportional(vec![FontSpec::Bytes(GEIST)]));
    let serif = set.add(FontStack::proportional(vec![FontSpec::Bytes(NEWSREADER)]));
    debug_assert_eq!((sans, serif), (SANS, SERIF));
    set
}

fn cached_font_system(font_family: Option<&str>) -> Result<FontSystem, String> {
    let key = font_family.map(str::trim).filter(|s| !s.is_empty());
    CACHED_FONT_SYSTEM.with(|slot| {
        if let Some((cached_key, cached_fonts)) = slot.borrow().as_ref()
            && cached_key.as_deref() == key
        {
            return Ok(cached_fonts.clone());
        }
        let fonts = FontSystem::new(&card_font_set(key)).map_err(|e| e.to_string())?;
        *slot.borrow_mut() = Some((key.map(str::to_owned), fonts.clone()));
        Ok(fonts)
    })
}

const fn face_kind(face: CardFace) -> FontKind {
    match face {
        CardFace::Sans => SANS,
        CardFace::Serif => SERIF,
    }
}

/// The baseline that centers capitals of `font` in a band of `height` starting at `top`.
fn centered_baseline(fonts: &FontSystem, font: Font, top: f32, height: f32) -> f32 {
    let m = fonts.metrics(font);
    let cap = if m.cap_height > 0.0 {
        m.cap_height
    } else {
        m.ascent - m.descent
    };
    top + (height + cap) * 0.5
}

/// Paints the theme's gradient backdrop over `area`: the base layer, then each glow.
fn paint_gradient_backdrop(frame: &mut Frame<'_>, backdrop: &Backdrop, area: Rect) {
    match backdrop.base {
        BackdropBase::Solid(color) => frame.rect(area, to_cpui(color)),
        BackdropBase::Linear { angle, stops } => {
            let stops: Vec<ColorStop> = stops
                .iter()
                .map(|&(color, at)| ColorStop::new(to_cpui(color), at))
                .collect();
            frame.fill_gradient(area, 0.0, GradientShape::Linear(angle), &stops, area);
        }
    }
    for glow in backdrop.glows {
        paint_glow(frame, glow, area);
    }
}

/// Paints a circular glow that fades linearly from its color at the center to nothing at its
/// radius, as CSS `radial-gradient(circle r at x y, color, transparent)` does.
fn paint_glow(frame: &mut Frame<'_>, glow: &Glow, area: Rect) {
    let cx = area.x + area.w * glow.x;
    let cy = match glow.y {
        GlowY::Fraction(f) => area.y + area.h * f,
        GlowY::FromBottom(px) => area.y + area.h - px,
    };
    let r = glow.radius;
    let color = to_cpui(glow.color);
    // A radial gradient reaches its last stop at the corners of its box, so in a square of side
    // 2r the circle of radius r sits at 1/sqrt(2) of the way out.
    let stops = [
        ColorStop::new(color, 0.0),
        ColorStop::new(color.alpha(0.0), std::f32::consts::FRAC_1_SQRT_2),
    ];
    let square = Rect::new(cx - r, cy - r, r * 2.0, r * 2.0);
    frame.fill_gradient(square, 0.0, GradientShape::Radial, &stops, area);
}

/// Formats and highlights clipboard source, then renders it as a window card image.
///
/// The card has three window dots, the file name and a language badge in its title bar, and
/// (optionally) line numbers. Around it the theme's gradient or a flat color fills a margin,
/// with the card's shadow; on a transparent background the image is only the card, with
/// transparent corners.
pub fn render_code_image(source: &str, options: &CodeImageOptions) -> Result<RgbaImage, String> {
    let language = options.language;
    // Always render the full snippet: the output is a long image whose height grows with
    // the number of lines (never truncated to the screen height).
    let lines = format_source(source);
    if lines.is_empty() {
        return Err("clipboard text is empty".to_string());
    }
    let line_spans = highlight_line_spans(&lines, language);

    let fonts = cached_font_system(options.font_family.as_deref())?;
    let style = options.theme.card_style();
    let palette = Palette::for_theme(options.theme).with_overrides(&options.overrides);
    let transparent = options.background == BackgroundStyle::Transparent;
    let outer = if transparent { 0.0 } else { OUTER_PAD };

    let line_count = lines.len();
    let show_gutter = options.line_numbers && line_count > 1;
    let digits = (line_count.ilog10() + 1) as f32;

    // Base layout metrics for a given font size.
    let measure = |size: f32| -> (Font, cpui_render::Metrics, f32, f32) {
        let font = Font::mono(size);
        let metrics = fonts.metrics(font);
        let gutter_w = if show_gutter {
            (digits * metrics.cell).max(GUTTER_MIN) + GUTTER_GAP
        } else {
            0.0
        };
        let max_code_w = lines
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
        let natural = outer * 2.0 + (CODE_PAD_X * 2.0 + gutter_w + max_code_w).max(MIN_CARD_WIDTH);
        if natural > budget && max_code_w > 1.0 {
            let available_content = (budget - outer * 2.0 - CODE_PAD_X * 2.0 - gutter_w).max(64.0);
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
    let bg = to_cpui(palette.background);
    let title_bg = to_cpui(palette.title_bar);
    let title_fg = to_cpui(palette.title_text);
    let line_num_color = to_cpui(palette.line_numbers);

    // Title bar: dots, then the title on the left, then the language badge on the right.
    let title_text = options
        .title
        .as_deref()
        .or(options.filename.as_deref())
        .unwrap_or_else(|| language.default_filename());
    let title_font = Font::new(face_kind(style.title.face), style.title.size)
        .weight(FontWeight(style.title.weight));
    let title_w = fonts.measure(title_font, title_text);
    let badge = style.badge;
    let badge_text: Cow<'_, str> = if badge.uppercase {
        Cow::Owned(language.display_name().to_uppercase())
    } else {
        Cow::Borrowed(language.display_name())
    };
    let badge_font = Font::new(SANS, badge.size).weight(FontWeight(badge.weight));
    let badge_chars = badge_text.chars().count();
    let badge_text_w = fonts.measure(badge_font, &badge_text)
        + badge.tracking * badge_chars.saturating_sub(1) as f32;
    let badge_w = (badge_text_w + BADGE_PAD_X * 2.0).ceil();
    // The badge's line box is as tall as its font size (CSS `line-height: 1`).
    let badge_h = badge.size + BADGE_PAD_Y * 2.0;
    let dots_w = DOT_SIZE * 3.0 + DOT_GAP * 2.0;
    let header_w = TITLE_BAR_PAD_X * 2.0 + dots_w + TITLE_GAP * 3.0 + title_w + badge_w;

    let card_w = (CODE_PAD_X * 2.0 + gutter_w + max_code_w)
        .max(MIN_CARD_WIDTH)
        .max(header_w)
        .ceil();
    let body_h = CODE_PAD_TOP + line_count as f32 * line_height + CODE_PAD_BOTTOM;
    let card_h = (TITLE_BAR_HEIGHT + body_h).ceil();
    let requested_scale = options.scale.clamp(1.0, 4.0);
    let (total_w, total_h, card_x, card_y, scale) = match options.fit {
        // Lay the canvas out in card units, `1 / fit` times the output size, and rasterize it at
        // `fit` times the scale: the output keeps its size and everything on it shrinks evenly.
        Some(canvas) => {
            let (out_w, out_h) = (canvas.width.max(1.0), canvas.height.max(1.0));
            let fit = ((out_w - canvas.margin * 2.0) / card_w)
                .min((out_h - canvas.margin * 2.0) / card_h)
                .clamp(0.05, 1.0);
            // The renderer truncates its pixel size; a quarter pixel to spare keeps float error
            // from costing the output its last row or column.
            let (w, h) = ((out_w + 0.25) / fit, (out_h + 0.25) / fit);
            let (x, y) = ((w - card_w) * 0.5, (h - card_h) * 0.5);
            (w, h, x, y, requested_scale * fit)
        }
        None => {
            let (w, h) = (card_w + outer * 2.0, card_h + outer * 2.0);
            // Keep peak memory sane for very long snippets by lowering the rasterization
            // density only when the 2× image would exceed ~64 megapixels.
            let max_pixels = 64_000_000.0_f32;
            let memory_scale = (max_pixels / (w * h).max(1.0)).sqrt();
            (w, h, outer, outer, requested_scale.min(memory_scale).clamp(1.0, 4.0))
        }
    };

    let mut renderer = Renderer::offscreen(total_w, total_h, scale, Color::hex(0x000000))
        .map_err(|e| e.to_string())?;
    renderer.set_font_system(fonts.clone());
    renderer.set_transparent(true);

    let full = Rect::new(0.0, 0.0, total_w, total_h);
    let card = Rect::new(card_x, card_y, card_w, card_h);
    let radius = style.radius;
    let body_top = card.y + TITLE_BAR_HEIGHT;
    let code_start_x = card.x + CODE_PAD_X + gutter_w;
    let code_clip = Rect::new(card.x + 1.0, body_top, card_w - 2.0, card_h - TITLE_BAR_HEIGHT);
    let mono_italic = mono.italic();

    let title_x = card.x + TITLE_BAR_PAD_X + dots_w + TITLE_GAP;
    let title_baseline = centered_baseline(&fonts, title_font, card.y, TITLE_BAR_HEIGHT);
    let badge_rect = Rect::new(
        card.x + card_w - TITLE_BAR_PAD_X - badge_w,
        card.y + ((TITLE_BAR_HEIGHT - badge_h) * 0.5).round(),
        badge_w,
        badge_h,
    );
    let badge_baseline = centered_baseline(&fonts, badge_font, badge_rect.y, badge_h);

    renderer.draw(|frame| {
        match options.background {
            BackgroundStyle::Gradient => paint_gradient_backdrop(frame, &style.backdrop, full),
            BackgroundStyle::Solid => frame.rect(full, to_cpui(style.backdrop.solid)),
            BackgroundStyle::Transparent => {}
        }
        if !transparent {
            let covered = frame.covered(card, radius);
            for shadow in style.shadows {
                frame.shadow(
                    card,
                    radius,
                    shadow.blur,
                    shadow.offset_y,
                    to_cpui(shadow.color),
                    Some(covered),
                );
            }
        }

        // Card body, and a title bar in its own color when the theme has one.
        frame.rounded(card, radius, bg);
        if palette.title_bar != palette.background {
            frame.rounded(
                Rect::new(card.x, card.y, card_w, TITLE_BAR_HEIGHT),
                Corners {
                    top_left: radius,
                    top_right: radius,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
                title_bg,
            );
        }
        if let Some(divider) = style.divider {
            frame.rect(
                Rect::new(card.x, card.y + TITLE_BAR_HEIGHT - 1.0, card_w, 1.0),
                to_cpui(divider),
            );
        }
        // One-pixel border just inside the card's edge.
        frame.stroke_rounded(
            Rect::new(card.x + 0.5, card.y + 0.5, card_w - 1.0, card_h - 1.0),
            (radius - 0.5).max(0.0),
            StrokeStyle::new(1.0),
            to_cpui(style.border),
            full,
        );

        // Window dots in one quiet color.
        let dots = to_cpui(style.dots);
        let dot_top = card.y + (TITLE_BAR_HEIGHT - DOT_SIZE) * 0.5;
        for i in 0..3 {
            let x = card.x + TITLE_BAR_PAD_X + i as f32 * (DOT_SIZE + DOT_GAP);
            frame.rounded(Rect::new(x, dot_top, DOT_SIZE, DOT_SIZE), DOT_SIZE * 0.5, dots);
        }

        frame.text(title_font, (title_x, title_baseline), title_text, title_fg, full);

        // Language badge: a pill with the language name centered in it.
        frame.rounded(badge_rect, badge_h * 0.5, to_cpui(badge.background));
        let badge_fg = to_cpui(badge.foreground);
        let mut x = badge_rect.x + (badge_w - badge_text_w) * 0.5;
        if badge.tracking == 0.0 {
            frame.text(badge_font, (x, badge_baseline), &badge_text, badge_fg, full);
        } else {
            let mut buf = [0u8; 4];
            for ch in badge_text.chars() {
                let glyph = ch.encode_utf8(&mut buf);
                frame.text(badge_font, (x, badge_baseline), &*glyph, badge_fg, full);
                x += frame.measure(badge_font, glyph) + badge.tracking;
            }
        }

        // Code lines.
        let mut num_buf = String::with_capacity(8);
        let baseline_offset =
            (line_height - (metrics.ascent + metrics.descent)) * 0.5 + metrics.ascent;
        for (idx, (line_text, spans)) in lines.iter().zip(line_spans.iter()).enumerate() {
            let line_top = body_top + CODE_PAD_TOP + idx as f32 * line_height;
            let baseline = line_top + baseline_offset;

            if show_gutter {
                num_buf.clear();
                let _ = write!(&mut num_buf, "{}", idx + 1);
                let num_w = metrics.cell * num_buf.len() as f32;
                let num_x = code_start_x - GUTTER_GAP - num_w;
                frame.text(mono, (num_x, baseline), &num_buf, line_num_color, code_clip);
            }

            // Advance x incrementally by each token's width (O(T) per line instead of re-shaping
            // the growing prefix from byte 0 on every token).
            let mut col_x = code_start_x;
            for span in spans {
                let text = &line_text[span.range.clone()];
                let kind_color = token_color(span.kind, &palette);
                let font = if span.kind == TokenKind::Comment {
                    mono_italic
                } else {
                    mono
                };
                frame.text(font, (col_x, baseline), text, kind_color, code_clip);
                col_x += frame.measure(font, text);
            }
        }
    });

    let snapshot = renderer
        .snapshot()
        .ok_or_else(|| "failed to rasterize code image".to_string())?;
    snapshot_to_rgba(snapshot)
}

#[inline]
fn unpremultiply_channel(c: u32, scale: u32) -> u8 {
    (((c * scale) + (1 << 15)) >> 16).min(255) as u8
}

fn snapshot_to_rgba(snapshot: &cpui_render::Snapshot) -> Result<RgbaImage, String> {
    let pixel_count = (snapshot.width as usize).saturating_mul(snapshot.height as usize);
    let mut rgba = vec![0u8; pixel_count.saturating_mul(4)];
    let (dst_pixels, _) = rgba.as_chunks_mut::<4>();

    for (&px, dst) in snapshot.pixels.iter().zip(dst_pixels.iter_mut()) {
        let a = (px >> 24) & 0xff;
        if a == 0 {
            continue;
        }
        let r = (px >> 16) & 0xff;
        let g = (px >> 8) & 0xff;
        let b = px & 0xff;
        if a == 255 {
            *dst = [r as u8, g as u8, b as u8, 255];
        } else {
            let scale = UNPREMUL_SCALE[a as usize];
            *dst = [
                unpremultiply_channel(r, scale),
                unpremultiply_channel(g, scale),
                unpremultiply_channel(b, scale),
                a as u8,
            ];
        }
    }
    RgbaImage::from_raw(snapshot.width, snapshot.height, rgba).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpremultiply_lut_matches_exact_division() {
        for a in 1u32..255 {
            let scale = UNPREMUL_SCALE[a as usize];
            for c in 0u32..=a {
                let exact = ((c * 255 + a / 2) / a).min(255) as u8;
                let fast = unpremultiply_channel(c, scale);
                assert_eq!(fast, exact, "mismatch at a={a}, c={c}");
            }
        }
    }

    const RUST_SNIPPET: &str = "fn main() {\n    let x = 42;\n    println!(\"hi\");\n}\n";

    fn render_with(theme: CodeTheme, background: BackgroundStyle) -> RgbaImage {
        let opts = CodeImageOptions {
            language: Language::Rust,
            theme,
            background,
            scale: 1.0,
            ..Default::default()
        };
        render_code_image(RUST_SNIPPET, &opts).expect("code image renders")
    }

    fn pixel(img: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
        let (pixels, _) = img.as_bytes().as_chunks::<4>();
        pixels[(y * img.width() + x) as usize]
    }

    #[test]
    fn background_styles_fill_or_clear_the_margin() {
        for theme in CodeTheme::ALL {
            let gradient = render_with(theme, BackgroundStyle::Gradient);
            let solid = render_with(theme, BackgroundStyle::Solid);
            let clear = render_with(theme, BackgroundStyle::Transparent);

            // Gradient and solid backgrounds add the same margin; transparent adds none.
            assert_eq!((gradient.width(), gradient.height()), (solid.width(), solid.height()));
            let margin = (OUTER_PAD * 2.0) as u32;
            assert_eq!(gradient.width(), clear.width() + margin, "{}", theme.id());
            assert_eq!(gradient.height(), clear.height() + margin, "{}", theme.id());
            assert!(clear.width() >= MIN_CARD_WIDTH as u32);

            // The margin is opaque, and the solid one is the theme's flat color.
            assert_eq!(pixel(&gradient, 0, 0)[3], 255, "{}", theme.id());
            let flat = theme.card_style().backdrop.solid;
            assert_eq!(pixel(&solid, 0, 0), [flat.r, flat.g, flat.b, 255], "{}", theme.id());

            // A transparent image has clear rounded corners around an opaque card.
            assert_eq!(pixel(&clear, 0, 0)[3], 0, "{}", theme.id());
            let (w, h) = (clear.width(), clear.height());
            assert_eq!(pixel(&clear, w / 2, h / 2)[3], 255, "{}", theme.id());
        }
    }

    #[test]
    fn fit_canvas_fills_its_size_with_one_card_size_for_every_background() {
        const MARGIN: f32 = 16.0;
        for (theme, (w, h)) in [
            (CodeTheme::TimbreDark, (731.0, 192.0)),
            (CodeTheme::FolioLight, (500.0, 300.0)),
            (CodeTheme::GithubDark, (377.0, 211.0)),
        ] {
            let render = |background| {
                let opts = CodeImageOptions {
                    language: Language::Rust,
                    theme,
                    background,
                    fit: Some(FitCanvas { width: w, height: h, margin: MARGIN }),
                    ..Default::default()
                };
                render_code_image(RUST_SNIPPET, &opts).expect("preview renders")
            };
            let (gradient, solid, clear) = (
                render(BackgroundStyle::Gradient),
                render(BackgroundStyle::Solid),
                render(BackgroundStyle::Transparent),
            );
            // Every style fills exactly the requested size, at the default 2x.
            let size = ((w * 2.0) as u32, (h * 2.0) as u32);
            for img in [&gradient, &solid, &clear] {
                assert_eq!((img.width(), img.height()), size, "{}", theme.id());
            }
            assert_eq!(pixel(&gradient, 0, 0)[3], 255, "{}", theme.id());
            assert_eq!(pixel(&gradient, size.0 - 1, size.1 - 1)[3], 255, "{}", theme.id());

            // The card sits in the middle, at least the margin from every edge.
            let (pixels, _) = clear.as_bytes().as_chunks::<4>();
            let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
            for (i, px) in pixels.iter().enumerate() {
                if px[3] > 0 {
                    let (x, y) = (i as u32 % size.0, i as u32 / size.0);
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
            let min_gap = (MARGIN * 2.0) as u32 - 2;
            assert!(x0 >= min_gap && y0 >= min_gap, "{} card at {x0},{y0}", theme.id());
            assert!(size.0 - 1 - x1 >= min_gap && size.1 - 1 - y1 >= min_gap, "{}", theme.id());
            assert!(x0.abs_diff(size.0 - 1 - x1) <= 2, "{} not centered", theme.id());
            assert!(y0.abs_diff(size.1 - 1 - y1) <= 2, "{} not centered", theme.id());

            // The card's edge is in the same place on a solid background as on a clear one.
            let mid = (y0 + y1) / 2;
            assert_eq!(pixel(&solid, x0 + 3, mid), pixel(&clear, x0 + 3, mid), "{}", theme.id());
            assert_eq!(pixel(&clear, x0 - 3, mid)[3], 0, "{}", theme.id());
            assert_eq!(pixel(&solid, x0 - 3, mid)[3], 255, "{}", theme.id());
        }
    }

    #[test]
    fn bundled_geist_mono_is_the_default_code_font() {
        let fonts = cached_font_system(None).expect("fonts load");
        // Geist Mono's cells are 600/1000 em wide; the platforms' default monospaced fonts
        // differ (Consolas 0.55, Menlo 0.602, DejaVu Sans Mono 0.602).
        let cell = fonts.metrics(Font::mono(14.0)).cell;
        assert!((cell - 8.4).abs() < 0.01, "cell {cell}");
        // The title faces load too.
        assert!(fonts.metrics(Font::new(SERIF, 20.0)).ascent > 0.0);
        assert!(fonts.measure(Font::new(SANS, 13.0), "main.rs") > 0.0);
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
}
