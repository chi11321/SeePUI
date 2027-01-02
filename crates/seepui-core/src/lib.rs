//! Shared core data structures, geometry primitives, image buffers, and configuration for SeePUI.

pub mod color;
pub mod config;
pub mod error;
pub mod geometry;
pub mod hdr;
pub mod history;
pub mod image;
pub mod proxy;

pub use color::RgbaColor;
pub use config::{
    AppConfig, CodeImageColors, CodeImageConfig, HotkeyConfig, OcrConfig, ScreenshotFormat,
    ToolHotkeyConfig, ToolbarConfig, ToolbarItem, TrayClickAction, TrayConfig,
};
pub use error::{CoreError, Result};
pub use geometry::{NormalizedRect, Point, Quad, Rect, Size};
pub use hdr::HdrImage;
pub use history::{HistoryAction, HistoryEntry, HistoryStore, MAX_HISTORY_ENTRIES};
pub use image::RgbaImage;
pub use proxy::resolve_http_proxy;
