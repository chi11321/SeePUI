//! Cross-platform OCR abstraction: macOS Apple Vision, Pure-Rust ONNX (PP-OCRv5/v6 via `tract`),
//! FrankenOCR (`.focrq` CPU VLM models), automatic model download, and interactive text selection.

pub mod backend;
pub mod download;
pub mod engine;
pub mod model;
pub mod selection;

#[cfg(target_os = "macos")]
pub use backend::apple_vision::{APPLE_VISION_WORKER_ARG, run_apple_vision_ocr_worker};
pub use backend::{OcrRouter, default_engine};
pub use download::{OcrDownloadProgress, OcrDownloadTarget, download_ocr_models};
pub use engine::{
    FRANKEN_OCR_ENABLED, ModelStatus, OCR_AVAILABLE, PURE_RUST_OCR_ENABLED, OcrBackendKind,
    OcrBackendPreference, OcrEngine, OcrError, OcrOptions, Result,
};
pub use model::{OcrLine, OcrResult, OcrWord};
pub use selection::{OcrSelection, SelectionAnchor};
