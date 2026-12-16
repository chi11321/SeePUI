//! OCR backend implementations, cached multi-engine router, and OS-aware dispatch.

#[cfg(target_os = "macos")]
pub mod apple_vision;
#[cfg(all(feature = "franken-ocr", not(feature = "without_ocr_engine")))]
pub mod franken_ocr;
#[cfg(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")))]
pub mod pure_rust;
#[cfg(target_os = "windows")]
pub mod windows_ocr;
#[cfg(all(not(target_os = "windows"), test))]
mod windows_ocr;

use std::path::Path;

use seepui_core::RgbaImage;

use crate::engine::{
    ModelStatus, OcrBackendKind, OcrBackendPreference, OcrEngine, OcrOptions, Result,
};
use crate::model::OcrResult;

/// Returns Apple Vision on macOS, Windows OCR on Windows, and the available local engine on Linux.
pub fn default_engine() -> Box<dyn OcrEngine> {
    #[cfg(target_os = "macos")]
    {
        Box::new(apple_vision::AppleVisionOcr::default())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows_ocr::WindowsOcr)
    }
    #[cfg(all(
        not(any(target_os = "macos", target_os = "windows")),
        feature = "pure-rust-ocr",
        not(feature = "without_ocr_engine")
    ))]
    {
        Box::new(pure_rust::PureRustOcr::default())
    }
    #[cfg(all(
        not(any(target_os = "macos", target_os = "windows")),
        not(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine"))),
        feature = "franken-ocr",
        not(feature = "without_ocr_engine")
    ))]
    {
        Box::new(franken_ocr::FrankenOcr::default())
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")),
        all(feature = "franken-ocr", not(feature = "without_ocr_engine"))
    )))]
    {
        Box::new(UnavailableOcr)
    }
}

/// Placeholder engine used when a build has no OCR backend compiled in.
#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")),
    all(feature = "franken-ocr", not(feature = "without_ocr_engine"))
)))]
#[derive(Debug, Default)]
struct UnavailableOcr;

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")),
    all(feature = "franken-ocr", not(feature = "without_ocr_engine"))
)))]
impl OcrEngine for UnavailableOcr {
    fn backend_kind(&self) -> OcrBackendKind {
        OcrBackendKind::PureRustModel
    }

    fn recognize(&self, _image: &RgbaImage, _options: &OcrOptions) -> Result<OcrResult> {
        Err(crate::engine::OcrError::BackendUnavailable(
            "this build was compiled without OCR engines".into(),
        ))
    }
}

/// Stateful cross-platform OCR router that caches loaded neural models across calls and
/// dynamically dispatches according to user preference (`auto` / `apple_vision` / `windows_ocr` / `pure_rust` / `franken_ocr`).
#[derive(Debug, Default)]
pub struct OcrRouter {
    #[cfg(target_os = "macos")]
    apple: apple_vision::AppleVisionOcr,
    #[cfg(target_os = "windows")]
    windows: windows_ocr::WindowsOcr,
    #[cfg(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")))]
    pure_rust: pure_rust::PureRustOcr,
    #[cfg(all(feature = "franken-ocr", not(feature = "without_ocr_engine")))]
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
            #[cfg(target_os = "windows")]
            windows: windows_ocr::WindowsOcr,
            #[cfg(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")))]
            pure_rust: pure_rust::PureRustOcr::default(),
            #[cfg(all(feature = "franken-ocr", not(feature = "without_ocr_engine")))]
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
        #[cfg(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")))]
        self.pure_rust.clear_cache();
    }

    /// Returns live model readiness for the selected backend preference.
    pub fn probe_status(
        &self,
        preference: OcrBackendPreference,
        model_dir: Option<&Path>,
    ) -> ModelStatus {
        match preference.effective() {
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
            OcrBackendPreference::WindowsOcr => self.probe_windows(),
            OcrBackendPreference::PureRustModel => self.probe_pure_rust(model_dir),
            OcrBackendPreference::FrankenOcr => self.probe_franken(model_dir),
            OcrBackendPreference::Auto => {
                #[cfg(target_os = "macos")]
                {
                    let _ = model_dir;
                    ModelStatus {
                        ready: true,
                        detail: "Apple Vision (built-in)".into(),
                    }
                }
                #[cfg(target_os = "windows")]
                {
                    let win = self.probe_windows();
                    if win.ready {
                        return win;
                    }
                    let onnx = self.probe_pure_rust(model_dir);
                    if onnx.ready {
                        return onnx;
                    }
                    let focr = self.probe_franken(model_dir);
                    if focr.ready {
                        return focr;
                    }
                    win
                }
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                {
                    let onnx = self.probe_pure_rust(model_dir);
                    if onnx.ready {
                        return onnx;
                    }
                    let focr = self.probe_franken(model_dir);
                    if focr.ready {
                        return focr;
                    }
                    onnx
                }
            }
        }
    }

    fn probe_windows(&self) -> ModelStatus {
        #[cfg(target_os = "windows")]
        {
            self.windows.probe_status()
        }
        #[cfg(not(target_os = "windows"))]
        {
            ModelStatus {
                ready: false,
                detail: "Windows OCR is only available on Windows".into(),
            }
        }
    }

    fn probe_pure_rust(&self, model_dir: Option<&Path>) -> ModelStatus {
        #[cfg(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")))]
        {
            self.pure_rust.probe_status(model_dir)
        }
        #[cfg(not(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine"))))]
        {
            let _ = model_dir;
            ModelStatus {
                ready: false,
                detail: "Pure-Rust ONNX OCR is not included in this build".into(),
            }
        }
    }

    fn probe_franken(&self, model_dir: Option<&Path>) -> ModelStatus {
        #[cfg(all(feature = "franken-ocr", not(feature = "without_ocr_engine")))]
        {
            self.franken.probe_status(model_dir)
        }
        #[cfg(not(all(feature = "franken-ocr", not(feature = "without_ocr_engine"))))]
        {
            let _ = model_dir;
            ModelStatus {
                ready: false,
                detail: "FrankenOCR is not included in this build".into(),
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
        match preference.effective() {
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
                        "Apple Vision is only available on macOS".into(),
                    ))
                }
            }
            OcrBackendPreference::WindowsOcr => self.recognize_windows(image, options),
            OcrBackendPreference::PureRustModel => self.recognize_pure_rust(image, options),
            OcrBackendPreference::FrankenOcr => self.recognize_franken(image, options),
            OcrBackendPreference::Auto => {
                #[cfg(target_os = "macos")]
                {
                    let res = self.apple.recognize(image, options)?;
                    Ok((OcrBackendKind::AppleVision, res))
                }
                #[cfg(target_os = "windows")]
                {
                    match self.recognize_windows(image, options) {
                        Ok(res) => Ok(res),
                        Err(win_err) => {
                            if self.probe_pure_rust(options.model_dir.as_deref()).ready {
                                return self.recognize_pure_rust(image, options);
                            }
                            if self.probe_franken(options.model_dir.as_deref()).ready {
                                return self.recognize_franken(image, options);
                            }
                            Err(win_err)
                        }
                    }
                }
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                {
                    // On Linux: prefer cached Pure-Rust ONNX models if present, then FrankenOCR (`focr`).
                    if self
                        .probe_pure_rust(options.model_dir.as_deref())
                        .ready
                    {
                        return self.recognize_pure_rust(image, options);
                    }
                    if self
                        .probe_franken(options.model_dir.as_deref())
                        .ready
                    {
                        return self.recognize_franken(image, options);
                    }
                    // Neither configured yet: surface a clear actionable error.
                    self.recognize_pure_rust(image, options)
                }
            }
        }
    }

    fn recognize_windows(
        &self,
        image: &RgbaImage,
        options: &OcrOptions,
    ) -> Result<(OcrBackendKind, OcrResult)> {
        #[cfg(target_os = "windows")]
        {
            let res = self.windows.recognize(image, options)?;
            Ok((OcrBackendKind::WindowsOcr, res))
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (image, options);
            Err(crate::engine::OcrError::BackendUnavailable(
                "Windows OCR is only available on Windows".into(),
            ))
        }
    }

    fn recognize_pure_rust(
        &self,
        image: &RgbaImage,
        options: &OcrOptions,
    ) -> Result<(OcrBackendKind, OcrResult)> {
        #[cfg(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine")))]
        {
            let res = self.pure_rust.recognize(image, options)?;
            Ok((OcrBackendKind::PureRustModel, res))
        }
        #[cfg(not(all(feature = "pure-rust-ocr", not(feature = "without_ocr_engine"))))]
        {
            let _ = (image, options);
            Err(crate::engine::OcrError::BackendUnavailable(
                "Pure-Rust ONNX OCR is not included in this build".into(),
            ))
        }
    }

    fn recognize_franken(
        &self,
        image: &RgbaImage,
        options: &OcrOptions,
    ) -> Result<(OcrBackendKind, OcrResult)> {
        #[cfg(all(feature = "franken-ocr", not(feature = "without_ocr_engine")))]
        {
            let res = self.franken.recognize(image, options)?;
            Ok((OcrBackendKind::FrankenOcr, res))
        }
        #[cfg(not(all(feature = "franken-ocr", not(feature = "without_ocr_engine"))))]
        {
            let _ = (image, options);
            Err(crate::engine::OcrError::BackendUnavailable(
                "FrankenOCR is not included in this build".into(),
            ))
        }
    }
}
