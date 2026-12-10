//! OCR backend implementations, cached multi-engine router, and OS-aware dispatch.

#[cfg(target_os = "macos")]
pub mod apple_vision;
pub mod franken_ocr;
pub mod pure_rust;

use std::path::Path;

use seepui_core::RgbaImage;

use crate::engine::{
    ModelStatus, OcrBackendKind, OcrBackendPreference, OcrEngine, OcrOptions, Result,
};
use crate::model::OcrResult;

/// Returns Apple Vision on macOS and the Pure-Rust ONNX model engine on Windows/Linux.
pub fn default_engine() -> Box<dyn OcrEngine> {
    #[cfg(target_os = "macos")]
    {
        Box::new(apple_vision::AppleVisionOcr::default())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Box::new(pure_rust::PureRustOcr::default())
    }
}

/// Stateful cross-platform OCR router that caches loaded neural models across calls and
/// dynamically dispatches according to user preference (`auto` / `apple_vision` / `pure_rust` / `franken_ocr`).
#[derive(Debug, Default)]
pub struct OcrRouter {
    #[cfg(target_os = "macos")]
    apple: apple_vision::AppleVisionOcr,
    pure_rust: pure_rust::PureRustOcr,
    franken: franken_ocr::FrankenOcr,
}

impl OcrRouter {
    /// Creates an OCR router that runs macOS Apple Vision inside a short-lived isolated helper
    /// subprocess (`--apple-vision-ocr-worker`) so `Vision.framework`/`Espresso` never pollute the
    /// main GUI app's permanent RSS.
    pub fn with_apple_vision_subprocess() -> Self {
        Self {
            #[cfg(target_os = "macos")]
            apple: apple_vision::AppleVisionOcr::new_subprocess(),
            pure_rust: pure_rust::PureRustOcr::default(),
            franken: franken_ocr::FrankenOcr::default(),
        }
    }

    /// Shuts down the macOS Apple Vision helper subprocess (non-blocking if a request is in-flight).
    pub fn shutdown_apple_vision_worker(&self) {
        #[cfg(target_os = "macos")]
        self.apple.shutdown_worker();
    }

    /// Drops any in-memory cached ONNX model weights and shuts down the macOS Vision helper
    /// subprocess (e.g. when switching backends, finishing capture, or after idle timeout).
    pub fn clear_cached_models(&self) {
        #[cfg(target_os = "macos")]
        self.apple.shutdown_worker();
        self.pure_rust.clear_cache();
    }

    /// Returns live model readiness for the selected backend preference.
    pub fn probe_status(
        &self,
        preference: OcrBackendPreference,
        model_dir: Option<&Path>,
    ) -> ModelStatus {
        match preference {
            OcrBackendPreference::AppleVision => {
                #[cfg(target_os = "macos")]
                {
                    ModelStatus {
                        ready: true,
                        detail: "Apple Vision (macOS built-in)".into(),
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    ModelStatus {
                        ready: false,
                        detail: "Apple Vision is only available on macOS".into(),
                    }
                }
            }
            OcrBackendPreference::PureRustModel => self.pure_rust.probe_status(model_dir),
            OcrBackendPreference::FrankenOcr => self.franken.probe_status(model_dir),
            OcrBackendPreference::Auto => {
                #[cfg(target_os = "macos")]
                {
                    let _ = model_dir;
                    ModelStatus {
                        ready: true,
                        detail: "Apple Vision (built-in)".into(),
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    let onnx = self.pure_rust.probe_status(model_dir);
                    if onnx.ready {
                        return onnx;
                    }
                    let focr = self.franken.probe_status(model_dir);
                    if focr.ready {
                        return focr;
                    }
                    onnx
                }
            }
        }
    }

    /// Runs OCR using `preference` and returns both the recognized lines and the actual backend used.
    pub fn recognize(
        &self,
        preference: OcrBackendPreference,
        image: &RgbaImage,
        options: &OcrOptions,
    ) -> Result<(OcrBackendKind, OcrResult)> {
        match preference {
            OcrBackendPreference::AppleVision => {
                #[cfg(target_os = "macos")]
                {
                    let res = self.apple.recognize(image, options)?;
                    Ok((OcrBackendKind::AppleVision, res))
                }
                #[cfg(not(target_os = "macos"))]
                {
                    let _ = (image, options);
                    Err(crate::engine::OcrError::BackendUnavailable(
                        "Apple Vision is only available on macOS; switch OCR engine to Pure-Rust ONNX or FrankenOCR"
                            .into(),
                    ))
                }
            }
            OcrBackendPreference::PureRustModel => {
                let res = self.pure_rust.recognize(image, options)?;
                Ok((OcrBackendKind::PureRustModel, res))
            }
            OcrBackendPreference::FrankenOcr => {
                let res = self.franken.recognize(image, options)?;
                Ok((OcrBackendKind::FrankenOcr, res))
            }
            OcrBackendPreference::Auto => {
                #[cfg(target_os = "macos")]
                {
                    let res = self.apple.recognize(image, options)?;
                    Ok((OcrBackendKind::AppleVision, res))
                }
                #[cfg(not(target_os = "macos"))]
                {
                    // On Windows & Linux: prefer cached Pure-Rust ONNX models if present, then FrankenOCR (`focr`).
                    if self
                        .pure_rust
                        .probe_status(options.model_dir.as_deref())
                        .ready
                    {
                        let res = self.pure_rust.recognize(image, options)?;
                        return Ok((OcrBackendKind::PureRustModel, res));
                    }
                    if self
                        .franken
                        .probe_status(options.model_dir.as_deref())
                        .ready
                    {
                        let res = self.franken.recognize(image, options)?;
                        return Ok((OcrBackendKind::FrankenOcr, res));
                    }
                    // Neither configured yet: surface a clear actionable error via PureRustOcr.
                    let res = self.pure_rust.recognize(image, options)?;
                    Ok((OcrBackendKind::PureRustModel, res))
                }
            }
        }
    }
}
