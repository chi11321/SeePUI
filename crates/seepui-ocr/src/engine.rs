use std::path::PathBuf;

use seepui_core::RgbaImage;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::OcrResult;

pub type Result<T> = std::result::Result<T, OcrError>;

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
    /// In-process pure-Rust ONNX neural OCR (`pure-onnx-ocr` over `tract` for PaddleOCR PP-OCRv5/v6).
    PureRustModel,
    /// Pure-Rust CPU VLM OCR via `franken_ocr` (`focr` + `.focrq` models such as Unlimited-OCR).
    FrankenOcr,
}

impl OcrBackendKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::AppleVision => "Apple Vision",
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
    PureRustModel,
    FrankenOcr,
}

impl OcrBackendPreference {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "apple_vision" | "apple" => Self::AppleVision,
            "pure_rust" | "onnx" | "paddle" => Self::PureRustModel,
            "franken_ocr" | "franken" | "focr" => Self::FrankenOcr,
            _ => Self::Auto,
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
