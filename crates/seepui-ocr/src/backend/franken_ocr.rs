//! Pure-Rust CPU VLM OCR backend integrating `franken_ocr` (`https://github.com/Dicklesworthstone/franken_ocr`).
//!
//! Invokes the pure-Rust `focr` / `franken_ocr` binary (Unlimited-OCR / Unlimited-OCR-2 / GOT-OCR2
//! `.focrq` quantized models) over `stdin` (`focr ocr - --json`, zero temp files) and maps the
//! versioned `OUTPUT_CONTRACT_VERSION = 1` JSON layout bounding boxes (`pages[].layout[].boxes`)
//! directly into [`OcrResult`] / [`OcrLine`].

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use seepui_core::{AppConfig, Rect, RgbaImage};
use serde::Deserialize;

use crate::engine::{ModelStatus, OcrBackendKind, OcrEngine, OcrError, OcrOptions, Result};
use crate::model::{OcrLine, OcrResult};

/// Pure-Rust VLM OCR backend backed by `franken_ocr` (`focr`).
#[derive(Debug, Default)]
pub struct FrankenOcr {
    pub default_model_dir: Option<PathBuf>,
}

impl FrankenOcr {
    /// Checks whether the `focr` / `franken_ocr` binary and optional `.focrq` weight file are available.
    pub fn probe_status(&self, configured_dir: Option<&Path>) -> ModelStatus {
        let model_dir = configured_dir
            .map(Path::to_path_buf)
            .or_else(|| self.default_model_dir.clone())
            .unwrap_or_else(AppConfig::default_ocr_model_dir);

        let bin = find_focr_binary(Some(&model_dir));
        let weight = find_focrq_model(&model_dir);

        match (bin, weight) {
            (Some(b), Some(w)) => ModelStatus {
                ready: true,
                detail: format!(
                    "{} + {}",
                    b.file_name().and_then(|n| n.to_str()).unwrap_or("focr"),
                    w.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("model.focrq")
                ),
            },
            (Some(b), None) => ModelStatus {
                ready: true,
                detail: format!(
                    "{} (default focr pull cache)",
                    b.file_name().and_then(|n| n.to_str()).unwrap_or("focr")
                ),
            },
            (None, Some(w)) => ModelStatus {
                ready: false,
                detail: format!(
                    "Found {} but `focr` binary is not installed in PATH",
                    w.file_name().and_then(|n| n.to_str()).unwrap_or("*.focrq")
                ),
            },
            (None, None) => ModelStatus {
                ready: false,
                detail: "Install `focr` (franken_ocr) and run `focr pull`".into(),
            },
        }
    }
}

impl OcrEngine for FrankenOcr {
    fn backend_kind(&self) -> OcrBackendKind {
        OcrBackendKind::FrankenOcr
    }

    fn recognize(&self, image: &RgbaImage, options: &OcrOptions) -> Result<OcrResult> {
        let model_dir = options
            .model_dir
            .clone()
            .or_else(|| self.default_model_dir.clone())
            .unwrap_or_else(AppConfig::default_ocr_model_dir);

        let bin = find_focr_binary(Some(&model_dir)).ok_or_else(|| {
            OcrError::BackendUnavailable(
                "franken_ocr (`focr`) binary not found in PATH or model directory; install from github.com/Dicklesworthstone/franken_ocr and run `focr pull`"
                    .into(),
            )
        })?;

        let png_bytes = image
            .encode_png()
            .map_err(|e| OcrError::InferenceFailed(format!("PNG encode failed: {e}")))?;

        let mut cmd = Command::new(&bin);
        cmd.arg("ocr");
        if let Some(model_path) = find_focrq_model(&model_dir) {
            cmd.arg("--model").arg(model_path);
        }
        cmd.arg("-")
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|e| {
            OcrError::InferenceFailed(format!("failed to launch `{}`: {e}", bin.display()))
        })?;

        // Stream PNG bytes on a dedicated writer thread while draining stdout/stderr concurrently
        // so large responses never deadlock the pipe and `wait_with_output` always reaps the child.
        let stdin_writer = child.stdin.take().map(|mut stdin| {
            std::thread::spawn(move || {
                let res = stdin.write_all(&png_bytes);
                drop(stdin);
                res
            })
        });

        let output = match child.wait_with_output() {
            Ok(out) => out,
            Err(e) => {
                if let Some(handle) = stdin_writer {
                    let _ = handle.join();
                }
                return Err(OcrError::InferenceFailed(format!(
                    "failed waiting for focr process: {e}"
                )));
            }
        };
        if let Some(handle) = stdin_writer {
            if let Ok(Err(e)) = handle.join() {
                if output.status.success() {
                    return Err(OcrError::InferenceFailed(format!(
                        "failed to stream image to focr: {e}"
                    )));
                }
            }
        }

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr.trim();
            return Err(OcrError::InferenceFailed(if detail.is_empty() {
                format!("focr exited with status {}", output.status)
            } else {
                format!("focr error: {detail}")
            }));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_franken_json(&stdout, image.width(), image.height())
    }
}

/// Locates the `focr` or `franken_ocr` executable across all platforms (macOS, Windows, Linux).
pub fn find_focr_binary(extra_dir: Option<&Path>) -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("FOCR_BIN") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    let names: &[&str] = if cfg!(target_os = "windows") {
        &["focr.exe", "franken_ocr.exe"]
    } else {
        &["focr", "franken_ocr"]
    };

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = extra_dir {
        search_dirs.push(dir.to_path_buf());
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        search_dirs.extend(std::env::split_paths(&path_var));
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            search_dirs.push(h.join(".local").join("bin"));
            search_dirs.push(h.join(".cargo").join("bin"));
        }
        search_dirs.push(PathBuf::from("/opt/homebrew/bin"));
        search_dirs.push(PathBuf::from("/usr/local/bin"));
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let p = PathBuf::from(profile);
            search_dirs.push(p.join(".cargo").join("bin"));
            search_dirs.push(p.join(".local").join("bin"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let l = PathBuf::from(local);
            search_dirs.push(l.join("Programs").join("franken_ocr"));
            search_dirs.push(l.join("Programs").join("focr"));
        }
    }

    for dir in search_dirs {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Finds a quantized `.focrq` model file inside `model_dir` (preferring `unlimited-ocr-2` > `unlimited-ocr`).
pub fn find_focrq_model(model_dir: &Path) -> Option<PathBuf> {
    if model_dir.is_file()
        && model_dir
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("focrq"))
    {
        return Some(model_dir.to_path_buf());
    }
    let entries = std::fs::read_dir(model_dir).ok()?;
    let mut found: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|ent| ent.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("focrq"))
        })
        .collect();
    found.sort_by(|a, b| {
        let score = |p: &Path| {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if name.contains("unlimited-ocr-2") {
                0
            } else if name.contains("unlimited-ocr") {
                1
            } else {
                2
            }
        };
        score(a).cmp(&score(b)).then_with(|| a.cmp(b))
    });
    found.into_iter().next()
}

#[derive(Debug, Deserialize)]
struct FrankenDocumentJson {
    #[serde(default)]
    pages: Vec<FrankenPageJson>,
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    layout: Vec<FrankenSpanJson>,
}

#[derive(Debug, Deserialize)]
struct FrankenPageJson {
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    layout: Vec<FrankenSpanJson>,
}

#[derive(Debug, Deserialize)]
struct FrankenSpanJson {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    boxes: Vec<[f32; 4]>,
}

/// Parses `franken_ocr` `--json` output (`pages[].layout[].boxes` + `markdown` fallback) into [`OcrResult`].
pub(crate) fn parse_franken_json(
    raw: &str,
    image_width: u32,
    image_height: u32,
) -> Result<OcrResult> {
    let trimmed = raw.trim();
    let json_slice = trimmed.find('{').map(|i| &trimmed[i..]).unwrap_or(trimmed);

    let doc: FrankenDocumentJson = serde_json::from_str(json_slice).map_err(|e| {
        OcrError::InferenceFailed(format!("failed to parse franken_ocr JSON output: {e}"))
    })?;

    let w_max = image_width.max(1) as f32;
    let h_max = image_height.max(1) as f32;
    let mut lines: Vec<OcrLine> = Vec::new();

    let spans: Vec<&FrankenSpanJson> = if !doc.pages.is_empty() {
        doc.pages.iter().flat_map(|p| p.layout.iter()).collect()
    } else {
        doc.layout.iter().collect()
    };

    for span in spans {
        let Some(text) = span
            .text
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        else {
            continue;
        };
        if let Some(bbox) = span.boxes.first() {
            let x1 = bbox[0].min(bbox[2]).clamp(0.0, w_max);
            let y1 = bbox[1].min(bbox[3]).clamp(0.0, h_max);
            let x2 = bbox[0].max(bbox[2]).clamp(0.0, w_max);
            let y2 = bbox[1].max(bbox[3]).clamp(0.0, h_max);
            let bw = (x2 - x1).max(1.0);
            let bh = (y2 - y1).max(1.0);
            let bounds = Rect::new(x1, y1, bw, bh);
            lines.push(OcrLine::from_rect(text, bounds, 0.95));
        }
    }

    // Fallback: if the model emitted Markdown without grounded `layout` spans, synthesize evenly
    // distributed line boxes across the selection so the user can still view and copy every line.
    if lines.is_empty() {
        let md_text: String = if !doc.pages.is_empty() {
            doc.pages
                .iter()
                .filter_map(|p| p.markdown.as_deref())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            doc.markdown.unwrap_or_default()
        };
        let raw_lines: Vec<&str> = md_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let count = raw_lines.len().max(1) as f32;
        let step_h = (h_max / count).max(14.0).min(h_max);
        for (idx, line_txt) in raw_lines.into_iter().enumerate() {
            let y = (idx as f32 * step_h).min((h_max - 1.0).max(0.0));
            let bh = step_h.min(h_max - y).max(1.0);
            let bounds = Rect::new(0.0, y, w_max, bh);
            lines.push(OcrLine::from_rect(line_txt, bounds, 0.90));
        }
    }

    Ok(OcrResult {
        image_width,
        image_height,
        backend: OcrBackendKind::FrankenOcr,
        lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_franken_ocr_layout_boxes() {
        let sample = r#"{
            "version": 1,
            "pages": [{
                "page": 1,
                "markdown": "Hello SeePUI\n纯Rust模型识别",
                "layout": [
                    { "label": "title", "boxes": [[20, 15, 240, 52]], "text": "Hello SeePUI" },
                    { "label": "text", "boxes": [[20, 64, 300, 98]], "text": "纯Rust模型识别" }
                ]
            }]
        }"#;
        let res = parse_franken_json(sample, 400, 200).expect("valid franken_ocr json");
        assert_eq!(res.backend, OcrBackendKind::FrankenOcr);
        assert_eq!(res.lines.len(), 2);
        assert_eq!(res.lines[0].text, "Hello SeePUI");
        assert_eq!(res.lines[0].bounds, Rect::new(20.0, 15.0, 220.0, 37.0));
        assert_eq!(res.lines[1].text, "纯Rust模型识别");
        assert_eq!(res.lines[1].bounds, Rect::new(20.0, 64.0, 280.0, 34.0));
    }

    #[test]
    fn parses_franken_ocr_markdown_fallback() {
        let sample = r#"{
            "pages": [{
                "page": 1,
                "markdown": "Line A\n\nLine B",
                "layout": []
            }]
        }"#;
        let res = parse_franken_json(sample, 320, 120).expect("markdown fallback");
        assert_eq!(res.lines.len(), 2);
        assert_eq!(res.lines[0].text, "Line A");
        assert_eq!(res.lines[1].text, "Line B");
    }
}
