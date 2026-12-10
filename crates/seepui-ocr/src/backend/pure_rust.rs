//! Pure-Rust in-process neural OCR engine (`pure-onnx-ocr` over `tract`) for Windows, Linux, and macOS.
//!
//! Runs multilingual PaddleOCR **PP-OCRv5** and **PP-OCRv6** (`tiny` / `small` / `medium`) ONNX
//! models directly in-process on CPU with zero C++, Python, or OpenCV dependencies.
//!
//! Supported model directory layouts (auto-detected):
//! 1. **PP-OCRv6 / PaddleOCR 3.x directories**: two subdirectories (e.g. `det/` + `rec/`, or
//!    `small_det/` + `small_rec/`) each containing `inference.onnx` + `inference.yml`.
//! 2. **PP-OCRv5 standalone files**: `*det*.onnx` + `*rec*.onnx` + dictionary (`*dict*.txt`,
//!    `*keys*.txt`, or `inference.yml`).

use std::path::{Path, PathBuf};
#[cfg(feature = "pure-rust-ocr")]
use std::sync::Mutex;
#[cfg(feature = "pure-rust-ocr")]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(feature = "pure-rust-ocr")]
use seepui_core::{Point, Quad, Rect};
use seepui_core::{AppConfig, RgbaImage};

use crate::engine::{ModelStatus, OcrBackendKind, OcrEngine, OcrError, OcrOptions, Result};
#[cfg(feature = "pure-rust-ocr")]
use crate::model::OcrLine;
use crate::model::OcrResult;

/// Resolved on-disk PaddleOCR ONNX model layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnnxModelLayout {
    /// PaddleOCR 3.x / PP-OCRv6 directories (`inference.onnx` + `inference.yml` in each).
    PaddleDirs { det_dir: PathBuf, rec_dir: PathBuf },
    /// Standalone ONNX files + character dictionary (`det.onnx`, `rec.onnx`, `dict.txt`).
    StandaloneFiles {
        det_onnx: PathBuf,
        rec_onnx: PathBuf,
        dict_path: PathBuf,
    },
}

#[cfg(feature = "pure-rust-ocr")]
struct CachedEngine {
    layout: OnnxModelLayout,
    engine: pure_onnx_ocr::OcrEngine,
}

/// Pure-Rust cross-platform neural OCR backend with lazy model loading and session caching.
pub struct PureRustOcr {
    pub default_model_dir: Option<PathBuf>,
    #[cfg(feature = "pure-rust-ocr")]
    cached: Mutex<Option<CachedEngine>>,
    #[cfg(feature = "pure-rust-ocr")]
    clear_after_current: AtomicBool,
}

impl std::fmt::Debug for PureRustOcr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PureRustOcr")
            .field("default_model_dir", &self.default_model_dir)
            .finish()
    }
}

impl Default for PureRustOcr {
    fn default() -> Self {
        Self {
            default_model_dir: None,
            #[cfg(feature = "pure-rust-ocr")]
            cached: Mutex::new(None),
            #[cfg(feature = "pure-rust-ocr")]
            clear_after_current: AtomicBool::new(false),
        }
    }
}

impl PureRustOcr {
    /// Releases any cached ONNX inference engine weights from memory without blocking the UI
    /// thread (if inference is currently running, marks the cache to drop right after completion).
    pub fn clear_cache(&self) {
        #[cfg(feature = "pure-rust-ocr")]
        match self.cached.try_lock() {
            Ok(mut guard) => {
                self.clear_after_current.store(false, Ordering::Release);
                *guard = None;
            }
            Err(_) => {
                self.clear_after_current.store(true, Ordering::Release);
            }
        }
    }

    /// Inspects `configured_dir` (or the OS default model folder) and reports model readiness.
    pub fn probe_status(&self, configured_dir: Option<&Path>) -> ModelStatus {
        let dir = configured_dir
            .map(Path::to_path_buf)
            .or_else(|| self.default_model_dir.clone())
            .unwrap_or_else(AppConfig::default_ocr_model_dir);

        if !dir.exists() {
            return ModelStatus {
                ready: false,
                detail: format!("Model directory not found: {}", dir.display()),
            };
        }

        match discover_onnx_layout(&dir) {
            Some(OnnxModelLayout::PaddleDirs { det_dir, rec_dir }) => ModelStatus {
                ready: true,
                detail: format!(
                    "PP-OCRv6 ({} + {})",
                    det_dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("det"),
                    rec_dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("rec")
                ),
            },
            Some(OnnxModelLayout::StandaloneFiles {
                det_onnx, rec_onnx, ..
            }) => ModelStatus {
                ready: true,
                detail: format!(
                    "PP-OCRv5 ({} + {})",
                    det_onnx
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("det.onnx"),
                    rec_onnx
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("rec.onnx")
                ),
            },
            None => ModelStatus {
                ready: false,
                detail: format!(
                    "Place PP-OCRv6 (det/ + rec/) or PP-OCRv5 (det.onnx + rec.onnx + dict.txt) in {}",
                    dir.display()
                ),
            },
        }
    }
}

/// Auto-discovers either a PP-OCRv6 (`det/` + `rec/` dirs) or PP-OCRv5 (`det.onnx` + `rec.onnx` + `dict.txt`)
/// layout inside `root`.
pub fn discover_onnx_layout(root: &Path) -> Option<OnnxModelLayout> {
    if !root.is_dir() {
        return None;
    }

    let mut det_dir: Option<PathBuf> = None;
    let mut rec_dir: Option<PathBuf> = None;
    let mut det_onnx: Option<PathBuf> = None;
    let mut rec_onnx: Option<PathBuf> = None;
    let mut dict_path: Option<PathBuf> = None;

    if let Ok(entries) = std::fs::read_dir(root) {
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|x| x.path())).collect();
        paths.sort();

        for path in paths {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            if path.is_dir() {
                if path.join("inference.onnx").is_file() {
                    if name.contains("det") && det_dir.is_none() {
                        det_dir = Some(path);
                    } else if name.contains("rec") && rec_dir.is_none() {
                        rec_dir = Some(path);
                    }
                }
            } else if path.is_file() {
                if name.ends_with(".onnx") {
                    if name.contains("det") && det_onnx.is_none() {
                        det_onnx = Some(path);
                    } else if name.contains("rec") && rec_onnx.is_none() {
                        rec_onnx = Some(path);
                    }
                } else if (name.ends_with(".txt")
                    && (name.contains("dict") || name.contains("keys") || name.contains("vocab")))
                    || name == "inference.yml"
                    || name == "inference.yaml"
                {
                    if dict_path.is_none() {
                        dict_path = Some(path);
                    }
                }
            }
        }
    }

    if let (Some(det), Some(rec)) = (det_dir, rec_dir) {
        return Some(OnnxModelLayout::PaddleDirs {
            det_dir: det,
            rec_dir: rec,
        });
    }

    if let (Some(det), Some(rec), Some(dict)) = (det_onnx, rec_onnx, dict_path) {
        return Some(OnnxModelLayout::StandaloneFiles {
            det_onnx: det,
            rec_onnx: rec,
            dict_path: dict,
        });
    }

    None
}

impl OcrEngine for PureRustOcr {
    fn backend_kind(&self) -> OcrBackendKind {
        OcrBackendKind::PureRustModel
    }

    fn recognize(&self, image: &RgbaImage, options: &OcrOptions) -> Result<OcrResult> {
        let model_dir = options
            .model_dir
            .clone()
            .or_else(|| self.default_model_dir.clone())
            .unwrap_or_else(AppConfig::default_ocr_model_dir);

        if !model_dir.exists() {
            return Err(OcrError::ModelMissing(model_dir));
        }

        let layout = discover_onnx_layout(&model_dir)
            .ok_or_else(|| OcrError::ModelMissing(model_dir.clone()))?;

        #[cfg(feature = "pure-rust-ocr")]
        {
            let png_bytes = image
                .encode_sdr_png()
                .map_err(|e| OcrError::InferenceFailed(format!("PNG encode failed: {e}")))?;

            let mut guard = self
                .cached
                .lock()
                .map_err(|_| OcrError::InferenceFailed("OCR engine lock poisoned".into()))?;
            self.clear_after_current.store(false, Ordering::Release);

            let need_reload = guard.as_ref().is_none_or(|cached| cached.layout != layout);

            if need_reload {
                let builder = match &layout {
                    OnnxModelLayout::PaddleDirs { det_dir, rec_dir } => {
                        pure_onnx_ocr::OcrEngineBuilder::new()
                            .det_model_dir(det_dir)
                            .rec_model_dir(rec_dir)
                    }
                    OnnxModelLayout::StandaloneFiles {
                        det_onnx,
                        rec_onnx,
                        dict_path,
                    } => pure_onnx_ocr::OcrEngineBuilder::new()
                        .det_model_path(det_onnx)
                        .rec_model_path(rec_onnx)
                        .dictionary_path(dict_path),
                };
                let engine = builder.build().map_err(|e| {
                    OcrError::InferenceFailed(format!("failed to load Pure-Rust ONNX model: {e}"))
                })?;
                *guard = Some(CachedEngine {
                    layout: layout.clone(),
                    engine,
                });
            }

            let run_result = guard
                .as_ref()
                .expect("just initialized")
                .engine
                .run_from_bytes(&png_bytes)
                .map_err(|e| {
                    OcrError::InferenceFailed(format!("Pure-Rust ONNX inference failed: {e}"))
                });
            if self.clear_after_current.swap(false, Ordering::AcqRel) {
                *guard = None;
            }
            drop(guard);
            let raw_results = run_result?;

            let w_max = image.width().max(1) as f32;
            let h_max = image.height().max(1) as f32;
            let mut lines = Vec::with_capacity(raw_results.len());

            for item in raw_results {
                let text = item.text.trim();
                if text.is_empty() {
                    continue;
                }
                let coords: Vec<Point> = item
                    .bounding_box
                    .exterior()
                    .0
                    .iter()
                    .take(4)
                    .map(|c| {
                        Point::new(
                            (c.x as f32).clamp(0.0, w_max),
                            (c.y as f32).clamp(0.0, h_max),
                        )
                    })
                    .collect();

                let quad = if coords.len() == 4 {
                    Quad {
                        top_left: coords[0],
                        top_right: coords[1],
                        bottom_right: coords[2],
                        bottom_left: coords[3],
                    }
                } else {
                    Quad::from_rect(Rect::new(0.0, 0.0, w_max, h_max))
                };

                let pts = [
                    quad.top_left,
                    quad.top_right,
                    quad.bottom_right,
                    quad.bottom_left,
                ];
                let min_x = pts.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
                let min_y = pts.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
                let max_x = pts.iter().map(|p| p.x).fold(0.0_f32, f32::max);
                let max_y = pts.iter().map(|p| p.y).fold(0.0_f32, f32::max);
                let bounds = Rect::new(
                    min_x,
                    min_y,
                    (max_x - min_x).max(1.0),
                    (max_y - min_y).max(1.0),
                );

                let mut line = OcrLine::from_rect(text, bounds, item.confidence);
                line.quad = quad;
                lines.push(line);
            }

            // Sort top-to-bottom, then left-to-right using strict total-order row grouping.
            crate::model::sort_lines_reading_order(&mut lines);

            Ok(OcrResult {
                image_width: image.width(),
                image_height: image.height(),
                backend: OcrBackendKind::PureRustModel,
                lines,
            })
        }
        #[cfg(not(feature = "pure-rust-ocr"))]
        {
            let _ = (image, layout);
            Err(OcrError::BackendUnavailable(
                "enable the `pure-rust-ocr` Cargo feature to run local PaddleOCR ONNX models"
                    .into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_ppocrv6_dir_layout() {
        let tmp = std::env::temp_dir().join(format!("seepui_ocr_v6_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("small_det")).unwrap();
        std::fs::create_dir_all(tmp.join("small_rec")).unwrap();
        std::fs::write(tmp.join("small_det/inference.onnx"), b"").unwrap();
        std::fs::write(tmp.join("small_rec/inference.onnx"), b"").unwrap();

        let found = discover_onnx_layout(&tmp);
        assert_eq!(
            found,
            Some(OnnxModelLayout::PaddleDirs {
                det_dir: tmp.join("small_det"),
                rec_dir: tmp.join("small_rec"),
            })
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn discovers_ppocrv5_standalone_layout() {
        let tmp = std::env::temp_dir().join(format!("seepui_ocr_v5_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("det.onnx"), b"").unwrap();
        std::fs::write(tmp.join("rec.onnx"), b"").unwrap();
        std::fs::write(tmp.join("ppocrv5_dict.txt"), b"a\nb\n").unwrap();

        let found = discover_onnx_layout(&tmp);
        assert_eq!(
            found,
            Some(OnnxModelLayout::StandaloneFiles {
                det_onnx: tmp.join("det.onnx"),
                rec_onnx: tmp.join("rec.onnx"),
                dict_path: tmp.join("ppocrv5_dict.txt"),
            })
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
