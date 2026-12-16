//! Built-in syntax color themes (GitHub Dark by default) and per-token color overrides.

use seepui_core::RgbaColor;

/// Built-in code image color themes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodeTheme {
    /// GitHub Dark (default).
    #[default]
    GithubDark,
    /// GitHub Light.
    GithubLight,
    /// One Dark.
    OneDark,
}

impl CodeTheme {
    pub const ALL: [Self; 3] = [Self::GithubDark, Self::GithubLight, Self::OneDark];

    /// Stable identifier persisted in configuration.
    pub const fn id(self) -> &'static str {
        match self {
            Self::GithubDark => "github-dark",
            Self::GithubLight => "github-light",
            Self::OneDark => "one-dark",
        }
    }

    /// Human-readable theme name.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::GithubDark => "GitHub Dark",
            Self::GithubLight => "GitHub Light",
            Self::OneDark => "One Dark",
        }
    }

    /// Parses a persisted theme id (falling back to [`CodeTheme::GithubDark`]).
    pub fn parse(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .find(|theme| theme.id() == lower)
            .unwrap_or_default()
    }
}

/// Fully resolved colors used to render one code image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub background: RgbaColor,
    pub title_bar: RgbaColor,
    pub title_text: RgbaColor,
    pub line_numbers: RgbaColor,
    pub text: RgbaColor,
    pub keyword: RgbaColor,
    pub type_color: RgbaColor,
    pub constant: RgbaColor,
    pub string: RgbaColor,
    pub number: RgbaColor,
    pub comment: RgbaColor,
    pub function: RgbaColor,
    pub property: RgbaColor,
    pub operator: RgbaColor,
    pub attribute: RgbaColor,
}

/// Optional per-slot color overrides on top of a built-in [`Palette`].
/// `None` fields inherit the selected theme's color.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaletteOverrides {
    pub background: Option<RgbaColor>,
    pub title_bar: Option<RgbaColor>,
    pub text: Option<RgbaColor>,
    pub keyword: Option<RgbaColor>,
    pub type_color: Option<RgbaColor>,
    pub constant: Option<RgbaColor>,
    pub string: Option<RgbaColor>,
    pub number: Option<RgbaColor>,
    pub comment: Option<RgbaColor>,
    pub function: Option<RgbaColor>,
    pub property: Option<RgbaColor>,
    pub operator: Option<RgbaColor>,
    pub attribute: Option<RgbaColor>,
}

impl Palette {
    /// Returns the built-in palette for `theme`.
    pub const fn for_theme(theme: CodeTheme) -> Self {
        match theme {
            CodeTheme::GithubDark => Self {
                background: RgbaColor::rgb(0x0d, 0x11, 0x17),
                title_bar: RgbaColor::rgb(0x16, 0x1b, 0x22),
                title_text: RgbaColor::rgb(0x8b, 0x94, 0x9e),
                line_numbers: RgbaColor::rgb(0x6e, 0x76, 0x81),
                text: RgbaColor::rgb(0xc9, 0xd1, 0xd9),
                keyword: RgbaColor::rgb(0xff, 0x7b, 0x72),
                type_color: RgbaColor::rgb(0xff, 0xa6, 0x57),
                constant: RgbaColor::rgb(0x79, 0xc0, 0xff),
                string: RgbaColor::rgb(0xa5, 0xd6, 0xff),
                number: RgbaColor::rgb(0x79, 0xc0, 0xff),
                comment: RgbaColor::rgb(0x8b, 0x94, 0x9e),
                function: RgbaColor::rgb(0xd2, 0xa8, 0xff),
                property: RgbaColor::rgb(0x79, 0xc0, 0xff),
                operator: RgbaColor::rgb(0xff, 0x7b, 0x72),
                attribute: RgbaColor::rgb(0xff, 0xa6, 0x57),
            },
            CodeTheme::GithubLight => Self {
                background: RgbaColor::rgb(0xff, 0xff, 0xff),
                title_bar: RgbaColor::rgb(0xf6, 0xf8, 0xfa),
                title_text: RgbaColor::rgb(0x57, 0x60, 0x6a),
                line_numbers: RgbaColor::rgb(0x8c, 0x95, 0x9f),
                text: RgbaColor::rgb(0x24, 0x29, 0x2f),
                keyword: RgbaColor::rgb(0xcf, 0x22, 0x2e),
                type_color: RgbaColor::rgb(0x95, 0x38, 0x00),
                constant: RgbaColor::rgb(0x05, 0x50, 0xae),
                string: RgbaColor::rgb(0x0a, 0x30, 0x69),
                number: RgbaColor::rgb(0x05, 0x50, 0xae),
                comment: RgbaColor::rgb(0x6e, 0x77, 0x81),
                function: RgbaColor::rgb(0x82, 0x50, 0xdf),
                property: RgbaColor::rgb(0x05, 0x50, 0xae),
                operator: RgbaColor::rgb(0xcf, 0x22, 0x2e),
                attribute: RgbaColor::rgb(0x95, 0x38, 0x00),
            },
            CodeTheme::OneDark => Self {
                background: RgbaColor::rgb(0x24, 0x29, 0x33),
                title_bar: RgbaColor::rgb(0x1c, 0x20, 0x29),
                title_text: RgbaColor::rgb(0x8b, 0x93, 0xa1),
                line_numbers: RgbaColor::rgb(0x5a, 0x62, 0x70),
                text: RgbaColor::rgb(0xab, 0xb2, 0xbf),
                keyword: RgbaColor::rgb(0xc6, 0x78, 0xdd),
                type_color: RgbaColor::rgb(0xe5, 0xc0, 0x7b),
                constant: RgbaColor::rgb(0xd1, 0x9a, 0x66),
                string: RgbaColor::rgb(0x98, 0xc3, 0x79),
                number: RgbaColor::rgb(0xd1, 0x9a, 0x66),
                comment: RgbaColor::rgb(0x6b, 0x72, 0x80),
                function: RgbaColor::rgb(0x61, 0xaf, 0xef),
                property: RgbaColor::rgb(0xe0, 0x6c, 0x75),
                operator: RgbaColor::rgb(0x56, 0xb6, 0xc2),
                attribute: RgbaColor::rgb(0xd1, 0x9a, 0x66),
            },
        }
    }

    /// Applies `overrides` on top of this palette.
    pub fn with_overrides(mut self, overrides: &PaletteOverrides) -> Self {
        if let Some(c) = overrides.background {
            self.background = c;
        }
        if let Some(c) = overrides.title_bar {
            self.title_bar = c;
        }
        if let Some(c) = overrides.text {
            self.text = c;
        }
        if let Some(c) = overrides.keyword {
            self.keyword = c;
        }
        if let Some(c) = overrides.type_color {
            self.type_color = c;
        }
        if let Some(c) = overrides.constant {
            self.constant = c;
        }
        if let Some(c) = overrides.string {
            self.string = c;
        }
        if let Some(c) = overrides.number {
            self.number = c;
        }
        if let Some(c) = overrides.comment {
            self.comment = c;
        }
        if let Some(c) = overrides.function {
            self.function = c;
        }
        if let Some(c) = overrides.property {
            self.property = c;
        }
        if let Some(c) = overrides.operator {
            self.operator = c;
        }
        if let Some(c) = overrides.attribute {
            self.attribute = c;
        }
        self
    }

    /// Whether the palette background is dark (drives border/divider contrast).
    pub fn is_dark(&self) -> bool {
        self.background.relative_luminance() < 0.5
    }

    /// Format `color` as `#RRGGBB` (uppercase).
    pub fn hex_string(color: RgbaColor) -> String {
        format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
    }

    /// Parses `#RGB`, `#RRGGBB` or bare `RRGGBB` into an opaque [`RgbaColor`].
    pub fn parse_hex(raw: &str) -> Option<RgbaColor> {
        let s = raw.trim().trim_start_matches('#');
        if !s.is_ascii() {
            return None;
        }
        match s.len() {
            3 => {
                let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
                Some(RgbaColor::rgb(r, g, b))
            }
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                Some(RgbaColor::rgb(r, g, b))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_is_github_dark() {
        assert_eq!(CodeTheme::default(), CodeTheme::GithubDark);
        assert_eq!(CodeTheme::parse("github-dark"), CodeTheme::GithubDark);
        assert_eq!(CodeTheme::parse("GITHUB-LIGHT"), CodeTheme::GithubLight);
        assert_eq!(CodeTheme::parse("unknown"), CodeTheme::GithubDark);
    }

    #[test]
    fn parses_hex_colors_and_applies_overrides() {
        assert_eq!(
            Palette::parse_hex("#ff7b72"),
            Some(RgbaColor::rgb(255, 123, 114))
        );
        assert_eq!(
            Palette::parse_hex("0d1117"),
            Some(RgbaColor::rgb(13, 17, 23))
        );
        assert_eq!(
            Palette::parse_hex("#abc"),
            Some(RgbaColor::rgb(0xaa, 0xbb, 0xcc))
        );
        assert_eq!(Palette::parse_hex("nope"), None);
        assert_eq!(Palette::parse_hex("你好"), None);

        let base = Palette::for_theme(CodeTheme::GithubDark);
        let overrides = PaletteOverrides {
            keyword: Some(RgbaColor::rgb(1, 2, 3)),
            ..Default::default()
        };
        let merged = base.with_overrides(&overrides);
        assert_eq!(merged.keyword, RgbaColor::rgb(1, 2, 3));
        assert_eq!(merged.text, base.text);
    }
}
