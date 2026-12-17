//! Built-in code image themes: syntax colors with per-token overrides, plus the look of the
//! window card and the backdrop behind it.
//!
//! The Timbre and Folio themes come from the design systems of the same names; Timbre Night is
//! the default. GitHub Dark / Light and One Dark keep their classic syntax colors on a Folio-style
//! card over a quiet backdrop drawn from their own palette.

use seepui_core::RgbaColor;

/// Built-in code image themes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodeTheme {
    /// Timbre Night (default): warm near-black card over soft pastel orbs.
    #[default]
    TimbreDark,
    /// Timbre Paper: white card over pastel orbs.
    TimbreLight,
    /// Folio Ink: black card with a hairline border over a warm gradient mesh.
    FolioDark,
    /// Folio Paper: white card with a hairline border over a warm gradient mesh.
    FolioLight,
    /// GitHub Dark.
    GithubDark,
    /// GitHub Light.
    GithubLight,
    /// One Dark.
    OneDark,
}

impl CodeTheme {
    pub const ALL: [Self; 7] = [
        Self::TimbreDark,
        Self::TimbreLight,
        Self::FolioDark,
        Self::FolioLight,
        Self::GithubDark,
        Self::GithubLight,
        Self::OneDark,
    ];

    /// Stable identifier persisted in configuration.
    pub const fn id(self) -> &'static str {
        match self {
            Self::TimbreDark => "timbre-dark",
            Self::TimbreLight => "timbre-light",
            Self::FolioDark => "folio-dark",
            Self::FolioLight => "folio-light",
            Self::GithubDark => "github-dark",
            Self::GithubLight => "github-light",
            Self::OneDark => "one-dark",
        }
    }

    /// Human-readable theme name.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::TimbreDark => "Timbre Night",
            Self::TimbreLight => "Timbre Paper",
            Self::FolioDark => "Folio Ink",
            Self::FolioLight => "Folio Paper",
            Self::GithubDark => "GitHub Dark",
            Self::GithubLight => "GitHub Light",
            Self::OneDark => "One Dark",
        }
    }

    /// Parses a persisted theme id (falling back to the default, [`CodeTheme::TimbreDark`]).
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
    /// Macro invocations such as Rust's `println!`. Not overridable on its own: it follows the
    /// override of the slot it shares its color with (attribute, else keyword).
    pub macro_color: RgbaColor,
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
            CodeTheme::TimbreDark => Self {
                background: hex(0x1c1917),
                title_bar: hex(0x1c1917),
                title_text: hex(0xffffff),
                line_numbers: hex(0x57534e),
                text: hex(0xe7e5e4),
                keyword: hex(0xc8b8e0),
                type_color: hex(0xf4c5a8),
                constant: hex(0xe8b8c4),
                string: hex(0xa7e5d3),
                number: hex(0xe8b8c4),
                comment: hex(0x948d86),
                function: hex(0xa8c8e8),
                property: hex(0xa8c8e8),
                operator: hex(0xa8a29e),
                attribute: hex(0xf4c5a8),
                macro_color: hex(0xc8b8e0),
            },
            CodeTheme::TimbreLight => Self {
                background: hex(0xffffff),
                title_bar: hex(0xffffff),
                title_text: hex(0x0c0a09),
                line_numbers: hex(0xa8a29e),
                text: hex(0x292524),
                keyword: hex(0x6d4fb0),
                type_color: hex(0xa4552f),
                constant: hex(0xa33c5b),
                string: hex(0x2a7563),
                number: hex(0xa33c5b),
                comment: hex(0x777169),
                function: hex(0x2f6694),
                property: hex(0x2f6694),
                operator: hex(0x777169),
                attribute: hex(0xa4552f),
                macro_color: hex(0x6d4fb0),
            },
            CodeTheme::FolioDark => Self {
                background: hex(0x000000),
                title_bar: hex(0x000000),
                title_text: hex(0xffffff),
                line_numbers: hex(0x52525b),
                text: hex(0xf1f1f1),
                keyword: hex(0xff9365),
                type_color: hex(0xe7a1cf),
                constant: hex(0xffb86b),
                string: hex(0xffcfa8),
                number: hex(0xffb86b),
                comment: hex(0x8b8d96),
                function: hex(0xffe15b),
                property: hex(0xe7a1cf),
                operator: hex(0xa1a1aa),
                attribute: hex(0xe7a1cf),
                macro_color: hex(0xff9365),
            },
            CodeTheme::FolioLight => Self {
                background: hex(0xffffff),
                title_bar: hex(0xffffff),
                title_text: hex(0x000000),
                line_numbers: hex(0xa1a1aa),
                text: hex(0x111111),
                keyword: hex(0xc93b00),
                type_color: hex(0x8a3a6f),
                constant: hex(0xa8326e),
                string: hex(0x8a5a00),
                number: hex(0xa8326e),
                comment: hex(0x767881),
                function: hex(0x111111),
                property: hex(0x8a3a6f),
                operator: hex(0x555660),
                attribute: hex(0x8a3a6f),
                macro_color: hex(0xc93b00),
            },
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
                macro_color: RgbaColor::rgb(0xff, 0xa6, 0x57),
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
                macro_color: RgbaColor::rgb(0x95, 0x38, 0x00),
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
                macro_color: RgbaColor::rgb(0xd1, 0x9a, 0x66),
            },
        }
    }

    /// Applies `overrides` on top of this palette.
    ///
    /// A title bar drawn in the card's own color (the Timbre and Folio themes) follows an
    /// overridden background unless it is overridden too, and macros follow the slot they share
    /// their color with.
    pub fn with_overrides(mut self, overrides: &PaletteOverrides) -> Self {
        let title_bar_follows_background = self.title_bar == self.background;
        let macro_follows_attribute = self.macro_color == self.attribute;
        let macro_follows_keyword = self.macro_color == self.keyword;
        if let Some(c) = overrides.background {
            self.background = c;
            if title_bar_follows_background {
                self.title_bar = c;
            }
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
        if macro_follows_attribute {
            self.macro_color = self.attribute;
        } else if macro_follows_keyword {
            self.macro_color = self.keyword;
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

/// An opaque color from `0xRRGGBB`.
const fn hex(rgb: u32) -> RgbaColor {
    RgbaColor::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// A color from `0xRRGGBB` with straight alpha `a` (`0..=255`).
const fn hexa(rgb: u32, a: u8) -> RgbaColor {
    RgbaColor::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, a)
}

/// What fills the image around the card.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackgroundStyle {
    /// The theme's gradient mesh or orbs, with the card's shadow (default).
    #[default]
    Gradient,
    /// One flat color from the theme, with the card's shadow.
    Solid,
    /// Nothing: no margin and no shadow, only the card with transparent corners, so it pastes
    /// cleanly onto anything.
    Transparent,
}

impl BackgroundStyle {
    pub const ALL: [Self; 3] = [Self::Gradient, Self::Solid, Self::Transparent];

    /// Stable identifier persisted in configuration.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Gradient => "gradient",
            Self::Solid => "solid",
            Self::Transparent => "transparent",
        }
    }

    /// Parses a persisted id (falling back to [`BackgroundStyle::Gradient`]).
    pub fn parse(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .find(|style| style.id() == lower)
            .unwrap_or_default()
    }
}

/// The bundled typeface a piece of the card's text is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardFace {
    /// Geist, the sans serif of the Folio design system.
    Sans,
    /// Newsreader, the light serif of Timbre's headings.
    Serif,
}

/// The window title in the card's title bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleStyle {
    pub face: CardFace,
    /// Size in logical pixels.
    pub size: f32,
    /// Weight from 100 to 900.
    pub weight: u16,
}

/// The pill on the right of the title bar that names the language.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeStyle {
    pub background: RgbaColor,
    pub foreground: RgbaColor,
    /// Size in logical pixels (always set in [`CardFace::Sans`]).
    pub size: f32,
    /// Weight from 100 to 900.
    pub weight: u16,
    /// Shown in capitals, as Timbre's labels are.
    pub uppercase: bool,
    /// Extra space after each character, in logical pixels.
    pub tracking: f32,
}

/// One soft shadow under the card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// How far down it is moved, in logical pixels.
    pub offset_y: f32,
    /// How far it spreads, in logical pixels.
    pub blur: f32,
    pub color: RgbaColor,
}

/// Vertical position of a [`Glow`]'s center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GlowY {
    /// A fraction of the image height from the top.
    Fraction(f32),
    /// Logical pixels up from the bottom edge.
    FromBottom(f32),
}

/// A circle of color fading out to its edge, laid over the backdrop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glow {
    /// Center as a fraction of the image width.
    pub x: f32,
    pub y: GlowY,
    /// Radius in logical pixels where it has faded out.
    pub radius: f32,
    /// Color at the center (straight alpha).
    pub color: RgbaColor,
}

/// The lowest layer of a gradient backdrop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BackdropBase {
    Solid(RgbaColor),
    /// A linear gradient at `angle` degrees clockwise from pointing up (CSS convention), over
    /// `stops` given as (color, position from 0 to 1).
    Linear {
        angle: f32,
        stops: &'static [(RgbaColor, f32)],
    },
}

/// What a theme draws behind the card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Backdrop {
    /// The flat color of [`BackgroundStyle::Solid`].
    pub solid: RgbaColor,
    /// The base layer of [`BackgroundStyle::Gradient`].
    pub base: BackdropBase,
    /// Glows over the base, in painting order (the first is lowest).
    pub glows: &'static [Glow],
}

/// The look of the window card and its backdrop. Unlike [`Palette`], none of it can be
/// overridden: the card's own fill and title bar take the palette's background and title bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardStyle {
    /// Corner radius in logical pixels.
    pub radius: f32,
    /// One-pixel border drawn inside the card's edge.
    pub border: RgbaColor,
    /// Line under the title bar, if any.
    pub divider: Option<RgbaColor>,
    /// Shadows under the card, lowest first. Not drawn on a transparent background.
    pub shadows: &'static [Shadow],
    /// The three window dots on the left of the title bar.
    pub dots: RgbaColor,
    pub title: TitleStyle,
    pub badge: BadgeStyle,
    pub backdrop: Backdrop,
}

const FOLIO_TITLE: TitleStyle = TitleStyle {
    face: CardFace::Sans,
    size: 13.0,
    weight: 500,
};

const TIMBRE_TITLE: TitleStyle = TitleStyle {
    face: CardFace::Serif,
    size: 20.0,
    weight: 300,
};

const fn folio_badge(background: RgbaColor, foreground: RgbaColor) -> BadgeStyle {
    BadgeStyle {
        background,
        foreground,
        size: 12.0,
        weight: 500,
        uppercase: false,
        tracking: 0.0,
    }
}

const fn timbre_badge(background: RgbaColor, foreground: RgbaColor) -> BadgeStyle {
    BadgeStyle {
        background,
        foreground,
        size: 11.0,
        weight: 600,
        uppercase: true,
        tracking: 0.96,
    }
}

/// Folio's warm mesh, the same under Paper and Ink: a yellow-to-orange wash with a yellow glow
/// top left, burnt orange bottom right and plum bottom left.
const FOLIO_MESH_STOPS: [(RgbaColor, f32); 2] = [(hex(0xffea8f), 0.0), (hex(0xff9365), 1.0)];
const FOLIO_MESH_GLOWS: [Glow; 3] = [
    Glow {
        x: 0.08,
        y: GlowY::FromBottom(20.0),
        radius: 220.0,
        color: hexa(0x8a3a6f, 115),
    },
    Glow {
        x: 0.88,
        y: GlowY::FromBottom(60.0),
        radius: 300.0,
        color: hexa(0xc93b00, 140),
    },
    Glow {
        x: 0.16,
        y: GlowY::Fraction(0.18),
        radius: 240.0,
        color: hexa(0xffe15b, 242),
    },
];

/// Timbre's pastel orbs: mint top left, peach top right, lilac bottom right, sky bottom left,
/// at full strength on Paper and dimmed on Night.
const fn timbre_orbs(alpha: u8) -> [Glow; 4] {
    [
        Glow {
            x: 0.06,
            y: GlowY::FromBottom(10.0),
            radius: 220.0,
            color: hexa(0xa8c8e8, alpha),
        },
        Glow {
            x: 0.84,
            y: GlowY::FromBottom(30.0),
            radius: 280.0,
            color: hexa(0xc8b8e0, alpha),
        },
        Glow {
            x: 0.90,
            y: GlowY::Fraction(0.12),
            radius: 240.0,
            color: hexa(0xf4c5a8, alpha),
        },
        Glow {
            x: 0.14,
            y: GlowY::Fraction(0.16),
            radius: 260.0,
            color: hexa(0xa7e5d3, alpha),
        },
    ]
}
const TIMBRE_ORBS_LIGHT: [Glow; 4] = timbre_orbs(242);
const TIMBRE_ORBS_DARK: [Glow; 4] = timbre_orbs(89);

const TIMBRE_SHADOWS_LIGHT: [Shadow; 2] = [
    Shadow {
        offset_y: 4.0,
        blur: 16.0,
        color: hexa(0x000000, 10),
    },
    Shadow {
        offset_y: 16.0,
        blur: 40.0,
        color: hexa(0x0c0a09, 15),
    },
];
const TIMBRE_SHADOWS_DARK: [Shadow; 1] = [Shadow {
    offset_y: 16.0,
    blur: 48.0,
    color: hexa(0x000000, 115),
}];
const CLASSIC_SHADOWS_LIGHT: [Shadow; 2] = [
    Shadow {
        offset_y: 4.0,
        blur: 16.0,
        color: hexa(0x000000, 10),
    },
    Shadow {
        offset_y: 16.0,
        blur: 40.0,
        color: hexa(0x000000, 20),
    },
];
const CLASSIC_SHADOWS_DARK: [Shadow; 1] = [Shadow {
    offset_y: 16.0,
    blur: 48.0,
    color: hexa(0x000000, 115),
}];

const GITHUB_DARK_STOPS: [(RgbaColor, f32); 2] = [(hex(0x262c36), 0.0), (hex(0x161b22), 1.0)];
const GITHUB_LIGHT_STOPS: [(RgbaColor, f32); 2] = [(hex(0xf6f8fa), 0.0), (hex(0xe1e4e8), 1.0)];
const ONE_DARK_STOPS: [(RgbaColor, f32); 2] = [(hex(0x2f3542), 0.0), (hex(0x1e222a), 1.0)];

/// A classic theme's card: Folio's layout in the theme's own colors, over a quiet linear
/// gradient from its palette.
const fn classic_card(
    dark: bool,
    title_text: RgbaColor,
    solid: RgbaColor,
    stops: &'static [(RgbaColor, f32)],
) -> CardStyle {
    let (border, divider, dots, badge_bg) = if dark {
        (
            hexa(0xffffff, 26),
            hexa(0xffffff, 15),
            hexa(0xffffff, 46),
            hexa(0xffffff, 20),
        )
    } else {
        (
            hexa(0x000000, 20),
            hexa(0x000000, 18),
            hexa(0x000000, 38),
            hexa(0x000000, 13),
        )
    };
    CardStyle {
        radius: 10.0,
        border,
        divider: Some(divider),
        shadows: if dark {
            &CLASSIC_SHADOWS_DARK as &[Shadow]
        } else {
            &CLASSIC_SHADOWS_LIGHT
        },
        dots,
        title: FOLIO_TITLE,
        badge: folio_badge(badge_bg, title_text),
        backdrop: Backdrop {
            solid,
            base: BackdropBase::Linear {
                angle: 160.0,
                stops,
            },
            glows: &[],
        },
    }
}

impl CodeTheme {
    /// Returns the look of the card and backdrop for this theme.
    pub const fn card_style(self) -> CardStyle {
        match self {
            Self::TimbreDark => CardStyle {
                radius: 16.0,
                border: hex(0x292524),
                divider: None,
                shadows: &TIMBRE_SHADOWS_DARK,
                dots: hex(0x44403c),
                title: TIMBRE_TITLE,
                badge: timbre_badge(hex(0x292524), hex(0xe7e5e4)),
                backdrop: Backdrop {
                    solid: hex(0x0c0a09),
                    base: BackdropBase::Solid(hex(0x0c0a09)),
                    glows: &TIMBRE_ORBS_DARK,
                },
            },
            Self::TimbreLight => CardStyle {
                radius: 16.0,
                border: hex(0xe7e5e4),
                divider: None,
                shadows: &TIMBRE_SHADOWS_LIGHT,
                dots: hex(0xe7e5e4),
                title: TIMBRE_TITLE,
                badge: timbre_badge(hex(0xf0efed), hex(0x0c0a09)),
                backdrop: Backdrop {
                    solid: hex(0xf5f5f5),
                    base: BackdropBase::Solid(hex(0xf5f5f5)),
                    glows: &TIMBRE_ORBS_LIGHT,
                },
            },
            Self::FolioDark => CardStyle {
                radius: 6.0,
                border: hexa(0xffffff, 36),
                divider: Some(hexa(0xffffff, 31)),
                shadows: &[],
                dots: hex(0x3f3f46),
                title: FOLIO_TITLE,
                badge: folio_badge(hex(0x1f1f1f), hex(0xe5e5e5)),
                backdrop: Backdrop {
                    solid: hex(0x141414),
                    base: BackdropBase::Linear {
                        angle: 135.0,
                        stops: &FOLIO_MESH_STOPS,
                    },
                    glows: &FOLIO_MESH_GLOWS,
                },
            },
            Self::FolioLight => CardStyle {
                radius: 6.0,
                border: hex(0xe5e7eb),
                divider: Some(hex(0xe5e7eb)),
                shadows: &[],
                dots: hex(0xd4d4d8),
                title: FOLIO_TITLE,
                badge: folio_badge(hex(0xf1f1f1), hex(0x333333)),
                backdrop: Backdrop {
                    solid: hex(0xf1f1f1),
                    base: BackdropBase::Linear {
                        angle: 135.0,
                        stops: &FOLIO_MESH_STOPS,
                    },
                    glows: &FOLIO_MESH_GLOWS,
                },
            },
            Self::GithubDark => classic_card(
                true,
                RgbaColor::rgb(0x8b, 0x94, 0x9e),
                hex(0x161b22),
                &GITHUB_DARK_STOPS,
            ),
            Self::GithubLight => classic_card(
                false,
                RgbaColor::rgb(0x57, 0x60, 0x6a),
                hex(0xeef1f4),
                &GITHUB_LIGHT_STOPS,
            ),
            Self::OneDark => classic_card(
                true,
                RgbaColor::rgb(0x8b, 0x93, 0xa1),
                hex(0x1e222a),
                &ONE_DARK_STOPS,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_is_timbre_night_and_every_id_round_trips() {
        assert_eq!(CodeTheme::default(), CodeTheme::TimbreDark);
        assert_eq!(CodeTheme::parse("github-dark"), CodeTheme::GithubDark);
        assert_eq!(CodeTheme::parse("GITHUB-LIGHT"), CodeTheme::GithubLight);
        assert_eq!(CodeTheme::parse("unknown"), CodeTheme::TimbreDark);
        for theme in CodeTheme::ALL {
            assert_eq!(CodeTheme::parse(theme.id()), theme);
        }
        assert_eq!(BackgroundStyle::default(), BackgroundStyle::Gradient);
        for style in BackgroundStyle::ALL {
            assert_eq!(BackgroundStyle::parse(style.id()), style);
        }
        assert_eq!(BackgroundStyle::parse("nope"), BackgroundStyle::Gradient);
    }

    #[test]
    fn light_and_dark_variants_match_their_names() {
        for theme in CodeTheme::ALL {
            let dark = matches!(
                theme,
                CodeTheme::TimbreDark
                    | CodeTheme::FolioDark
                    | CodeTheme::GithubDark
                    | CodeTheme::OneDark
            );
            assert_eq!(Palette::for_theme(theme).is_dark(), dark, "{}", theme.id());
        }
    }

    #[test]
    fn title_bar_and_macros_follow_the_colors_they_share() {
        let timbre = Palette::for_theme(CodeTheme::TimbreLight);
        let merged = timbre.with_overrides(&PaletteOverrides {
            background: Some(RgbaColor::rgb(1, 2, 3)),
            keyword: Some(RgbaColor::rgb(4, 5, 6)),
            ..Default::default()
        });
        assert_eq!(merged.title_bar, RgbaColor::rgb(1, 2, 3));
        assert_eq!(merged.macro_color, RgbaColor::rgb(4, 5, 6));

        // GitHub's title bar has its own color and its macros use the attribute color.
        let github = Palette::for_theme(CodeTheme::GithubDark);
        let merged = github.with_overrides(&PaletteOverrides {
            background: Some(RgbaColor::rgb(1, 2, 3)),
            attribute: Some(RgbaColor::rgb(7, 8, 9)),
            ..Default::default()
        });
        assert_eq!(merged.title_bar, github.title_bar);
        assert_eq!(merged.macro_color, RgbaColor::rgb(7, 8, 9));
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
