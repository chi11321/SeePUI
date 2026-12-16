use std::path::PathBuf;

use seepui_core::RgbaImage;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::OcrResult;

pub type Result<T> = std::result::Result<T, OcrError>;

/// Whether the Pure-Rust ONNX OCR engine is compiled into this build.
pub const PURE_RUST_OCR_ENABLED: bool = cfg!(all(
    feature = "pure-rust-ocr",
    not(feature = "without_ocr_engine")
));

/// Whether the FrankenOCR (`focr`) engine is compiled into this build.
pub const FRANKEN_OCR_ENABLED: bool = cfg!(all(
    feature = "franken-ocr",
    not(feature = "without_ocr_engine")
));

/// Whether this build has any OCR engine: Apple Vision on macOS, Windows OCR on Windows,
/// or a compiled local engine (Pure-Rust ONNX / FrankenOCR).
pub const OCR_AVAILABLE: bool = cfg!(any(target_os = "macos", target_os = "windows"))
    || PURE_RUST_OCR_ENABLED
    || FRANKEN_OCR_ENABLED;

#[derive(Debug, Error)]
pub enum OcrError {
    #[error("OCR backend unavailable: {0}")]
    BackendUnavailable(String),
    #[error("OCR model missing at {0}")]
    ModelMissing(PathBuf),
    #[error("OCR inference failed: {0}")]
    InferenceFailed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OcrBackendKind {
    /// macOS native Vision framework (`VNRecognizeTextRequest`).
    AppleVision,
    /// Windows 10/11 native WinRT OCR (`Windows.Media.Ocr`).
    WindowsOcr,
    /// In-process pure-Rust ONNX neural OCR (`pure-onnx-ocr` over `tract` for PaddleOCR PP-OCRv5/v6).
    PureRustModel,
    /// Pure-Rust CPU VLM OCR via `franken_ocr` (`focr` + `.focrq` models such as Unlimited-OCR).
    FrankenOcr,
}

impl OcrBackendKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::AppleVision => "Apple Vision",
            Self::WindowsOcr => "Windows OCR",
            Self::PureRustModel => "Pure-Rust ONNX",
            Self::FrankenOcr => "FrankenOCR",
        }
    }
}

/// User-selected OCR backend preference stored in `AppConfig::ocr.backend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrBackendPreference {
    Auto,
    AppleVision,
    WindowsOcr,
    PureRustModel,
    FrankenOcr,
}

impl OcrBackendPreference {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "apple_vision" | "apple" => Self::AppleVision,
            "windows_ocr" | "windows" | "winrt" => Self::WindowsOcr,
            "pure_rust" | "onnx" | "paddle" => Self::PureRustModel,
            "franken_ocr" | "franken" | "focr" => Self::FrankenOcr,
            _ => Self::Auto,
        }
    }

    /// Preference with engines compiled out of this build falling back to `Auto`.
    pub const fn effective(self) -> Self {
        match self {
            Self::PureRustModel if !PURE_RUST_OCR_ENABLED => Self::Auto,
            Self::FrankenOcr if !FRANKEN_OCR_ENABLED => Self::Auto,
            other => other,
        }
    }
}

/// Readiness diagnostic for a local model-based OCR engine (displayed in Settings -> OCR).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelStatus {
    pub ready: bool,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct OcrOptions {
    /// BCP-47 language hints (e.g. `["zh-Hans", "en-US"]`).
    pub languages: Vec<String>,
    /// Use high-accuracy mode when supported by the backend.
    pub accurate: bool,
    /// Optional model directory for local Pure-Rust ONNX or FrankenOCR `.focrq` weights.
    pub model_dir: Option<PathBuf>,
}

impl Default for OcrOptions {
    fn default() -> Self {
        Self {
            languages: vec!["zh-Hans".into(), "en-US".into()],
            accurate: true,
            model_dir: None,
        }
    }
}

/// Pluggable OCR engine interface.
pub trait OcrEngine: Send + Sync {
    fn backend_kind(&self) -> OcrBackendKind;
    fn recognize(&self, image: &RgbaImage, options: &OcrOptions) -> Result<OcrResult>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_preference_matches_compiled_engines() {
        match OcrBackendPreference::PureRustModel.effective() {
            OcrBackendPreference::PureRustModel => assert!(PURE_RUST_OCR_ENABLED),
            OcrBackendPreference::Auto => assert!(!PURE_RUST_OCR_ENABLED),
            other => panic!("unexpected fallback: {other:?}"),
        }
        match OcrBackendPreference::FrankenOcr.effective() {
            OcrBackendPreference::FrankenOcr => assert!(FRANKEN_OCR_ENABLED),
            OcrBackendPreference::Auto => assert!(!FRANKEN_OCR_ENABLED),
            other => panic!("unexpected fallback: {other:?}"),
        }
        // Apple Vision, Windows OCR, and Auto keep their preference.
        assert_eq!(
            OcrBackendPreference::AppleVision.effective(),
            OcrBackendPreference::AppleVision
        );
        assert_eq!(
            OcrBackendPreference::WindowsOcr.effective(),
            OcrBackendPreference::WindowsOcr
        );
        assert_eq!(
            OcrBackendPreference::Auto.effective(),
            OcrBackendPreference::Auto
        );
        let any_local = PURE_RUST_OCR_ENABLED || FRANKEN_OCR_ENABLED;
        assert_eq!(
            OCR_AVAILABLE,
            cfg!(any(target_os = "macos", target_os = "windows")) || any_local
        );
    }

    #[test]
    fn parses_engine_names() {
        assert_eq!(
            OcrBackendPreference::parse("pure_rust"),
            OcrBackendPreference::PureRustModel
        );
        assert_eq!(
            OcrBackendPreference::parse("franken_ocr"),
            OcrBackendPreference::FrankenOcr
        );
        assert_eq!(
            OcrBackendPreference::parse("apple_vision"),
            OcrBackendPreference::AppleVision
        );
        assert_eq!(
            OcrBackendPreference::parse("windows_ocr"),
            OcrBackendPreference::WindowsOcr
        );
        assert_eq!(OcrBackendPreference::parse(""), OcrBackendPreference::Auto);
    }
}
