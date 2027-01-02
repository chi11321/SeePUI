use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Mainstream screenshot export/save formats supported across macOS, Windows, and Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenshotFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
    Bmp,
    Tiff,
}

impl ScreenshotFormat {
    pub const ALL: [Self; 5] = [Self::Png, Self::Jpeg, Self::Webp, Self::Bmp, Self::Tiff];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "jpeg" | "jpg" => Self::Jpeg,
            "webp" => Self::Webp,
            "bmp" => Self::Bmp,
            "tiff" | "tif" => Self::Tiff,
            _ => Self::Png,
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
        }
    }

    pub const fn dialog_filter(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Png => ("PNG", &["png"]),
            Self::Jpeg => ("JPEG", &["jpg", "jpeg"]),
            Self::Webp => ("WebP", &["webp"]),
            Self::Bmp => ("BMP", &["bmp"]),
            Self::Tiff => ("TIFF", &["tiff", "tif"]),
        }
    }

    /// Returns `true` when this format can preserve true 16-bit HDR (`cICP` Rec.2020 PQ) pixel data.
    pub const fn supports_hdr(self) -> bool {
        matches!(self, Self::Png)
    }
}

/// Action executed when clicking the system tray / menu bar icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayClickAction {
    #[default]
    OpenMenu,
    Capture,
    PinFromClipboard,
    CodeImageFromClipboard,
    OpenHistory,
    OpenSettings,
    OpenAbout,
    Quit,
}

impl TrayClickAction {
    pub const ALL: [Self; 8] = [
        Self::OpenMenu,
        Self::Capture,
        Self::PinFromClipboard,
        Self::CodeImageFromClipboard,
        Self::OpenHistory,
        Self::OpenSettings,
        Self::OpenAbout,
        Self::Quit,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenMenu => "open_menu",
            Self::Capture => "capture",
            Self::PinFromClipboard => "pin_from_clipboard",
            Self::CodeImageFromClipboard => "code_image_from_clipboard",
            Self::OpenHistory => "open_history",
            Self::OpenSettings => "open_settings",
            Self::OpenAbout => "open_about",
            Self::Quit => "quit",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "capture" => Self::Capture,
            "pin_from_clipboard" => Self::PinFromClipboard,
            "code_image_from_clipboard" => Self::CodeImageFromClipboard,
            "open_history" => Self::OpenHistory,
            "open_settings" => Self::OpenSettings,
            "open_about" => Self::OpenAbout,
            "quit" => Self::Quit,
            _ => Self::OpenMenu,
        }
    }
}

/// Customizable left- and right-click behaviors for the system tray / menu bar icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrayConfig {
    pub left_click: TrayClickAction,
    pub right_click: TrayClickAction,
}

/// Top-level persistent configuration for SeePUI (persisted as human-readable TOML).
///
/// Note: scalar fields are intentionally declared before nested table fields (`hotkeys`, `ocr`)
/// so `toml::to_string_pretty` always emits valid TOML without `ValueAfterTable` errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// UI language tag (`"system"`, `"zh-CN"`, `"en-US"`).
    pub language: String,
    /// Keep the app running in the background (tray/menu bar) when all windows close.
    pub stay_in_background: bool,
    /// Launch SeePUI silently at OS login (background capture service + tray icon, no main window).
    pub launch_at_login: bool,
    /// Open the Settings window when SeePUI is started by hand. Login autostart always stays in
    /// the tray, whatever this says.
    pub show_settings_on_launch: bool,
    /// Preferred image format when saving screenshots (`png`, `jpeg`, `webp`, `bmp`, `tiff`).
    pub image_format: ScreenshotFormat,
    /// JPEG compression quality (`50..=100`, default `92`) used when `image_format == Jpeg`.
    pub jpeg_quality: u8,
    /// Capture true HDR frames on HDR-capable displays (16-bit Rec.2020 PQ PNG with `cICP` + SDR tone-mapping).
    pub capture_hdr: bool,
    pub default_save_dir: Option<PathBuf>,
    pub copy_to_clipboard_on_finish: bool,
    pub hotkeys: HotkeyConfig,
    pub ocr: OcrConfig,
    pub toolbar: ToolbarConfig,
    pub code_image: CodeImageConfig,
    pub tray: TrayConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: "system".into(),
            stay_in_background: true,
            launch_at_login: false,
            show_settings_on_launch: true,
            image_format: ScreenshotFormat::Png,
            jpeg_quality: 92,
            capture_hdr: true,
            default_save_dir: None,
            copy_to_clipboard_on_finish: true,
            hotkeys: HotkeyConfig::default(),
            ocr: OcrConfig::default(),
            toolbar: ToolbarConfig::default(),
            code_image: CodeImageConfig::default(),
            tray: TrayConfig::default(),
        }
    }
}

impl AppConfig {
    /// Returns the OS-native configuration directory for SeePUI across macOS, Windows, and Linux.
    pub fn default_config_dir() -> PathBuf {
        #[cfg(target_os = "macos")]
        {
            if let Ok(home) = std::env::var("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("SeePUI");
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                return PathBuf::from(appdata).join("SeePUI");
            }
            if let Ok(profile) = std::env::var("USERPROFILE") {
                return PathBuf::from(profile)
                    .join("AppData")
                    .join("Roaming")
                    .join("SeePUI");
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
                if !xdg.trim().is_empty() {
                    return PathBuf::from(xdg).join("seepui");
                }
            }
            if let Ok(home) = std::env::var("HOME") {
                return PathBuf::from(home).join(".config").join("seepui");
            }
        }
        PathBuf::from(".")
    }

    /// Returns a sensible existing user folder (Pictures -> Desktop -> Home) for file-manager fallbacks.
    pub fn default_user_pictures_dir() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)?;
        for sub in ["Pictures", "Desktop"] {
            let candidate = home.join(sub);
            if candidate.exists() {
                return Some(candidate);
            }
        }
        home.exists().then_some(home)
    }

    /// Returns the default TOML configuration path for the current user across all platforms.
    pub fn default_path() -> PathBuf {
        let dir = Self::default_config_dir();
        if dir == Path::new(".") {
            PathBuf::from("seepui.config.toml")
        } else {
            dir.join("config.toml")
        }
    }

    /// Returns the standard OS-native directory for storing local Pure-Rust OCR models.
    pub fn default_ocr_model_dir() -> PathBuf {
        #[cfg(target_os = "macos")]
        {
            if let Ok(home) = std::env::var("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("SeePUI")
                    .join("models")
                    .join("ocr");
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                return PathBuf::from(local)
                    .join("SeePUI")
                    .join("models")
                    .join("ocr");
            }
            if let Ok(profile) = std::env::var("USERPROFILE") {
                return PathBuf::from(profile)
                    .join("AppData")
                    .join("Local")
                    .join("SeePUI")
                    .join("models")
                    .join("ocr");
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
                if !xdg.trim().is_empty() {
                    return PathBuf::from(xdg).join("seepui").join("models").join("ocr");
                }
            }
            if let Ok(home) = std::env::var("HOME") {
                return PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("seepui")
                    .join("models")
                    .join("ocr");
            }
        }
        PathBuf::from("models").join("ocr")
    }

    pub fn load_from(path: impl AsRef<Path>) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        toml::from_str(&content)
            .map_err(|e| CoreError::Config(format!("failed to parse config TOML: {e}")))
    }

    /// Loads TOML config from `path`, automatically migrating a legacy `config.json` sibling once
    /// if `path` does not yet exist, or falling back to defaults.
    ///
    /// A loaded config is brought up to date with [`AppConfig::migrate`], and saved back when
    /// that changed it.
    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        if let Ok(mut cfg) = Self::load_from(path) {
            if cfg.migrate() {
                let _ = cfg.save_to(path);
            }
            return cfg;
        }
        let legacy_json = path.with_extension("json");
        if legacy_json != path
            && let Ok(content) = std::fs::read_to_string(&legacy_json)
                && let Ok(mut cfg) = serde_json::from_str::<Self>(&content) {
                    cfg.migrate();
                    let _ = cfg.save_to(path);
                    return cfg;
                }
        Self::default()
    }

    /// Brings a config written by an older SeePUI up to date, once. Returns whether anything
    /// changed.
    ///
    /// Code image theme revision 1 made Timbre Night the default theme. A config still on the
    /// old default, GitHub Dark with no color overrides, never chose its theme, so it moves to
    /// the new default; any other choice is kept. Either way the revision is recorded, so a
    /// later deliberate pick of GitHub Dark stays.
    pub fn migrate(&mut self) -> bool {
        let code_image = &mut self.code_image;
        if code_image.theme_revision >= CODE_IMAGE_THEME_REVISION {
            return false;
        }
        if code_image.theme_revision < 1
            && code_image.theme.trim().eq_ignore_ascii_case("github-dark")
            && code_image.colors == CodeImageColors::default()
        {
            code_image.theme = DEFAULT_CODE_IMAGE_THEME.into();
        }
        code_image.theme_revision = CODE_IMAGE_THEME_REVISION;
        true
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        let encoded = toml::to_string_pretty(self)
            .map_err(|e| CoreError::Config(format!("failed to serialize config TOML: {e}")))?;
        std::fs::write(path, encoded)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    /// Single unified capture shortcut: hover to highlight windows, click to pick, or drag freely.
    #[serde(alias = "capture_region")]
    pub capture: String,
    /// Immediately capture the active monitor's full screen directly into editing mode with the
    /// toolbar ready.
    pub capture_fullscreen: String,
    /// Pin the current clipboard image onto the screen.
    pub pin_clipboard: String,
    /// Turn clipboard text into a syntax-highlighted code image.
    pub code_image: String,
    /// In-overlay shortcuts for post-capture annotation tools and actions.
    pub tools: ToolHotkeyConfig,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            capture: "CmdOrCtrl+Shift+A".into(),
            capture_fullscreen: "CmdOrCtrl+Alt+F".into(),
            pin_clipboard: "CmdOrCtrl+Shift+P".into(),
            code_image: "CmdOrCtrl+Alt+C".into(),
            tools: ToolHotkeyConfig::default(),
        }
    }
}

/// Customizable shortcuts active inside the post-capture editing overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolHotkeyConfig {
    pub rect: String,
    pub line: String,
    pub ellipse: String,
    pub arrow: String,
    pub brush: String,
    pub highlighter: String,
    pub mosaic: String,
    pub text: String,
    pub watermark: String,
    pub eraser: String,
    pub ocr: String,
    pub scroll: String,
    pub pin: String,
    pub save: String,
}

impl Default for ToolHotkeyConfig {
    fn default() -> Self {
        Self {
            rect: "1".into(),
            line: "2".into(),
            ellipse: "3".into(),
            arrow: "4".into(),
            brush: "5".into(),
            highlighter: "6".into(),
            mosaic: "7".into(),
            text: "8".into(),
            watermark: "9".into(),
            eraser: "E".into(),
            ocr: "O".into(),
            scroll: "L".into(),
            pin: "P".into(),
            save: "CmdOrCtrl+S".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OcrConfig {
    /// Preferred OCR backend (`"auto"`, `"apple_vision"`, `"windows_ocr"`, `"pure_rust"`, `"franken_ocr"`).
    pub backend: String,
    /// Automatically run OCR silently after locking a capture selection so double-clicking text selects it directly.
    pub silent_ocr: bool,
    /// Directory containing local ONNX (PP-OCRv5/v6) or FrankenOCR (`.focrq`) model files.
    pub model_dir: Option<PathBuf>,
    /// Preferred recognition languages in BCP-47 form (e.g., `["zh-Hans", "en-US"]`).
    pub languages: Vec<String>,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            backend: "auto".into(),
            silent_ocr: false,
            model_dir: None,
            languages: vec!["zh-Hans".into(), "en-US".into()],
        }
    }
}

/// Every item that can appear in the capture editing toolbar, in the default order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolbarItem {
    Rectangle,
    Line,
    Ellipse,
    Arrow,
    Brush,
    Highlighter,
    Mosaic,
    Text,
    Watermark,
    Eraser,
    Undo,
    Redo,
    Scroll,
    Ocr,
    Save,
    Pin,
    Close,
    Confirm,
}

impl ToolbarItem {
    /// Every toolbar item in the default enabled order.
    pub const ALL: [Self; 18] = [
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
        Self::Undo,
        Self::Redo,
        Self::Scroll,
        Self::Ocr,
        Self::Save,
        Self::Pin,
        Self::Close,
        Self::Confirm,
    ];

    /// Stable identifier used in persisted configuration.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Line => "line",
            Self::Ellipse => "ellipse",
            Self::Arrow => "arrow",
            Self::Brush => "brush",
            Self::Highlighter => "highlighter",
            Self::Mosaic => "mosaic",
            Self::Text => "text",
            Self::Watermark => "watermark",
            Self::Eraser => "eraser",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Scroll => "scroll",
            Self::Ocr => "ocr",
            Self::Save => "save",
            Self::Pin => "pin",
            Self::Close => "close",
            Self::Confirm => "confirm",
        }
    }

    /// Parses a persisted item id.
    pub fn parse_id(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|item| item.id() == lower)
    }

    /// Whether this item is an annotation drawing tool.
    pub const fn is_drawing(self) -> bool {
        matches!(
            self,
            Self::Rectangle
                | Self::Line
                | Self::Ellipse
                | Self::Arrow
                | Self::Brush
                | Self::Highlighter
                | Self::Mosaic
                | Self::Text
                | Self::Watermark
                | Self::Eraser
        )
    }

    /// Visual grouping used to insert separators between adjacent groups.
    pub const fn group(self) -> u8 {
        if self.is_drawing() {
            0
        } else if matches!(self, Self::Undo | Self::Redo) {
            1
        } else {
            2
        }
    }
}

/// Customizable capture editing toolbar: enabled items, their order, and icon size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarConfig {
    /// Enabled toolbar items in display order. An empty list makes captures copy straight to the
    /// clipboard without opening the editing overlay.
    pub items: Vec<ToolbarItem>,
    /// Icon size in logical pixels (`10..=28`, default `16`).
    pub icon_size: u8,
}

impl Default for ToolbarConfig {
    fn default() -> Self {
        Self {
            items: ToolbarItem::ALL.to_vec(),
            icon_size: 16,
        }
    }
}

impl ToolbarConfig {
    /// Clamped icon size in logical pixels.
    pub fn icon_px(&self) -> f32 {
        f32::from(self.icon_size.clamp(10, 28))
    }

    /// Whether no toolbar items are enabled (captures copy directly to the clipboard).
    pub fn is_disabled(&self) -> bool {
        self.items.is_empty()
    }
}


/// The code image theme new configs start with.
pub const DEFAULT_CODE_IMAGE_THEME: &str = "timbre-dark";

/// The latest revision of the code image theme defaults; see [`AppConfig::migrate`].
pub const CODE_IMAGE_THEME_REVISION: u32 = 1;

/// Styling of the generated code image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeImageConfig {
    /// Whether the rendered code image shows a line-number gutter (off by default).
    pub line_numbers: bool,
    /// Built-in theme id (`"timbre-dark"`, `"timbre-light"`, `"folio-dark"`, `"folio-light"`,
    /// `"github-dark"`, `"github-light"`, `"one-dark"`).
    pub theme: String,
    /// What fills the image around the card: `"gradient"`, `"solid"` or `"transparent"`.
    pub background: String,
    /// Monospaced font family name (empty = the bundled Geist Mono).
    pub font_family: String,
    /// Optional per-token color overrides (hex strings like `"#FF7B72"`).
    pub colors: CodeImageColors,
    /// The theme-defaults revision this config was last migrated to. A config written before
    /// the field existed reads as 0 (not the current revision a new config gets), which is how
    /// [`AppConfig::migrate`] tells it apart.
    #[serde(default)]
    pub theme_revision: u32,
}

impl Default for CodeImageConfig {
    fn default() -> Self {
        Self {
            line_numbers: false,
            theme: DEFAULT_CODE_IMAGE_THEME.into(),
            background: "gradient".into(),
            font_family: String::new(),
            colors: CodeImageColors::default(),
            theme_revision: CODE_IMAGE_THEME_REVISION,
        }
    }
}

/// Per-token color overrides for the code image. Empty strings inherit the theme color.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeImageColors {
    pub background: String,
    pub title_bar: String,
    pub text: String,
    pub keyword: String,
    pub type_color: String,
    pub constant: String,
    pub string: String,
    pub number: String,
    pub comment: String,
    pub function: String,
    pub property: String,
    pub operator: String,
    pub attribute: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_round_trip_and_legacy_json_migration() {
        let base = std::env::temp_dir().join(format!("seepui-toml-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let toml_path = base.join("config.toml");
        let mut cfg = AppConfig {
            language: "zh-CN".into(),
            launch_at_login: true,
            show_settings_on_launch: true,
            image_format: ScreenshotFormat::Webp,
            jpeg_quality: 85,
            capture_hdr: true,
            default_save_dir: Some(PathBuf::from("/tmp/screenshots")),
            ..AppConfig::default()
        };
        cfg.hotkeys.capture = String::new();
        cfg.hotkeys.tools.rect = "R".into();
        cfg.hotkeys.tools.ocr = String::new();
        cfg.ocr.backend = "pure_rust".into();
        cfg.ocr.silent_ocr = true;
        cfg.ocr.model_dir = Some(PathBuf::from("/tmp/ocr-models"));

        cfg.save_to(&toml_path).unwrap();
        let loaded = AppConfig::load_from(&toml_path).unwrap();
        assert_eq!(loaded, cfg);
        assert_eq!(loaded.image_format, ScreenshotFormat::Webp);
        assert_eq!(loaded.jpeg_quality, 85);
        assert!(loaded.capture_hdr);
        assert!(loaded.hotkeys.capture.is_empty());
        assert!(loaded.hotkeys.tools.ocr.is_empty());
        assert!(loaded.ocr.silent_ocr);

        // Verify transparent migration from legacy config.json -> config.toml.
        let _ = std::fs::remove_file(&toml_path);
        let json_path = base.join("config.json");
        std::fs::write(&json_path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
        let migrated = AppConfig::load_or_default(&toml_path);
        assert_eq!(migrated, cfg);
        assert!(toml_path.exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn code_image_config_defaults_to_timbre_night_and_round_trips() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.code_image.theme, "timbre-dark");
        assert_eq!(cfg.code_image.background, "gradient");
        assert_eq!(cfg.code_image.theme_revision, CODE_IMAGE_THEME_REVISION);
        assert!(!cfg.code_image.line_numbers);
        assert!(cfg.code_image.font_family.is_empty());
        assert_eq!(cfg.hotkeys.code_image, "CmdOrCtrl+Alt+C");

        // Old config files without a `[code_image]` table still load with defaults.
        let old: AppConfig = toml::from_str("language = \"en-US\"\n").unwrap();
        assert_eq!(old.code_image, CodeImageConfig::default());

        // Custom values round-trip through TOML.
        let mut cfg = AppConfig::default();
        cfg.code_image.theme = "github-light".into();
        cfg.code_image.background = "transparent".into();
        cfg.code_image.line_numbers = true;
        cfg.code_image.font_family = "JetBrains Mono".into();
        cfg.code_image.colors.keyword = "#FF7B72".into();
        let encoded = toml::to_string_pretty(&cfg).unwrap();
        let decoded: AppConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, cfg);
    }

    #[test]
    fn untouched_github_dark_moves_to_the_new_default_once() {
        // Written before `theme_revision` existed: the field reads as 0, not the current value.
        let mut old: AppConfig =
            toml::from_str("[code_image]\ntheme = \"github-dark\"\nline_numbers = true\n")
                .unwrap();
        assert_eq!(old.code_image.theme_revision, 0);
        assert!(old.migrate());
        assert_eq!(old.code_image.theme, DEFAULT_CODE_IMAGE_THEME);
        assert_eq!(old.code_image.theme_revision, CODE_IMAGE_THEME_REVISION);
        assert!(old.code_image.line_numbers);
        assert_eq!(old.code_image.background, "gradient");
        assert!(!old.migrate(), "migrates only once");

        // Picking GitHub Dark again after migrating sticks.
        old.code_image.theme = "github-dark".into();
        let reloaded: AppConfig = toml::from_str(&toml::to_string_pretty(&old).unwrap()).unwrap();
        let mut reloaded = reloaded;
        assert!(!reloaded.migrate());
        assert_eq!(reloaded.code_image.theme, "github-dark");
    }

    #[test]
    fn chosen_themes_and_overridden_colors_survive_migration() {
        let mut light: AppConfig =
            toml::from_str("[code_image]\ntheme = \"github-light\"\n").unwrap();
        assert!(light.migrate());
        assert_eq!(light.code_image.theme, "github-light");
        assert_eq!(light.code_image.theme_revision, CODE_IMAGE_THEME_REVISION);

        let mut tuned: AppConfig = toml::from_str(
            "[code_image]\ntheme = \"github-dark\"\n[code_image.colors]\nkeyword = \"#FF0000\"\n",
        )
        .unwrap();
        assert!(tuned.migrate());
        assert_eq!(tuned.code_image.theme, "github-dark");

        // A config without a `[code_image]` table never chose anything: it gets the new default
        // and is already current.
        let mut bare: AppConfig = toml::from_str("language = \"en-US\"\n").unwrap();
        assert_eq!(bare.code_image, CodeImageConfig::default());
        assert!(!bare.migrate());
    }

    #[test]
    fn loading_an_old_file_migrates_and_saves_it() {
        let base = std::env::temp_dir().join(format!("seepui-migrate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("config.toml");
        std::fs::write(&path, "[code_image]\ntheme = \"github-dark\"\n").unwrap();

        let cfg = AppConfig::load_or_default(&path);
        assert_eq!(cfg.code_image.theme, DEFAULT_CODE_IMAGE_THEME);
        let saved = AppConfig::load_from(&path).unwrap();
        assert_eq!(saved.code_image.theme, DEFAULT_CODE_IMAGE_THEME);
        assert_eq!(saved.code_image.theme_revision, CODE_IMAGE_THEME_REVISION);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn show_settings_on_launch_defaults_on_and_old_files_still_load() {
        assert!(AppConfig::default().show_settings_on_launch);

        // A config written before the field existed keeps its values and gets the default.
        let old: AppConfig = toml::from_str(
            "language = \"zh-CN\"\nstay_in_background = true\nlaunch_at_login = true\n",
        )
        .unwrap();
        assert_eq!(old.language, "zh-CN");
        assert!(old.launch_at_login);
        assert!(old.show_settings_on_launch);
    }

    #[test]
    fn tray_config_round_trips_and_old_configs_default_to_open_menu() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.tray.left_click, TrayClickAction::OpenMenu);
        assert_eq!(cfg.tray.right_click, TrayClickAction::OpenMenu);

        // Old config files without `[tray]` get the defaults.
        let old: AppConfig = toml::from_str("language = \"en-US\"\n").unwrap();
        assert_eq!(old.tray, TrayConfig::default());

        for action in TrayClickAction::ALL {
            assert_eq!(TrayClickAction::parse(action.as_str()), action);
        }
        assert_eq!(TrayClickAction::parse("unknown"), TrayClickAction::OpenMenu);

        let mut cfg = AppConfig::default();
        cfg.tray.left_click = TrayClickAction::Capture;
        cfg.tray.right_click = TrayClickAction::OpenSettings;
        let encoded = toml::to_string_pretty(&cfg).unwrap();
        let decoded: AppConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, cfg);
    }

    #[test]
    fn toolbar_config_round_trips_and_old_configs_default_to_all_items() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.toolbar.items, ToolbarItem::ALL.to_vec());
        assert_eq!(cfg.toolbar.icon_size, 16);
        assert!(!cfg.toolbar.is_disabled());

        // Old config files without `[toolbar]` get the defaults.
        let old: AppConfig = toml::from_str("language = \"en-US\"\n").unwrap();
        assert_eq!(old.toolbar, ToolbarConfig::default());

        let mut cfg = AppConfig::default();
        cfg.toolbar.items = vec![ToolbarItem::Rectangle, ToolbarItem::Save];
        cfg.toolbar.icon_size = 22;
        let encoded = toml::to_string_pretty(&cfg).unwrap();
        let decoded: AppConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, cfg);
        assert!(ToolbarItem::ALL.iter().all(|i| ToolbarItem::parse_id(i.id()) == Some(*i)));

        // Empty list means "no toolbar" (captures go straight to the clipboard).
        cfg.toolbar.items.clear();
        assert!(cfg.toolbar.is_disabled());
        // Icon size is clamped into the supported range.
        cfg.toolbar.icon_size = 1;
        assert_eq!(cfg.toolbar.icon_px(), 10.0);
        cfg.toolbar.icon_size = 255;
        assert_eq!(cfg.toolbar.icon_px(), 28.0);
    }

    #[test]
    fn screenshot_format_round_trips_and_metadata() {
        for fmt in ScreenshotFormat::ALL {
            assert_eq!(ScreenshotFormat::parse(fmt.as_str()), fmt);
            assert!(!fmt.extension().is_empty());
            assert!(!fmt.label().is_empty());
            assert!(!fmt.dialog_filter().1.is_empty());
        }
        assert_eq!(ScreenshotFormat::parse("jpg"), ScreenshotFormat::Jpeg);
        assert_eq!(ScreenshotFormat::parse("tif"), ScreenshotFormat::Tiff);
        assert_eq!(ScreenshotFormat::parse("unknown"), ScreenshotFormat::Png);
        assert!(ScreenshotFormat::Png.supports_hdr());
        assert!(!ScreenshotFormat::Jpeg.supports_hdr());
    }
}
