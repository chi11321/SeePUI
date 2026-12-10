//! Automatic pure-Rust OCR model downloader (zero Python / external curl required).
//!
//! Supports:
//! 1. **PP-OCRv6 Small ONNX** (`small_det` + `small_rec`, `inference.onnx` + `inference.yml`) for
//!    in-process `pure-onnx-ocr` (`tract`) inference across macOS, Windows, and Linux. Automatically
//!    falls back between `huggingface.co` and `hf-mirror.com` for reliable downloads globally.
//! 2. **FrankenOCR (`focr` v0.10.0)** standalone binary download from GitHub Releases + `focr pull`
//!    for `.focrq` quantized CPU VLM weights.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use seepui_core::AppConfig;

/// Which OCR model bundle to download automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrDownloadTarget {
    /// Official PaddlePaddle PP-OCRv6 Small ONNX (`det` + `rec`) for in-process `pure-onnx-ocr`.
    PureRustPpOcrV6Small,
    /// Standalone `focr` v0.10.0 binary + `focr pull` weights for FrankenOCR.
    FrankenOcr,
}

/// Real-time progress snapshot emitted during an automatic model download.
#[derive(Debug, Clone)]
pub struct OcrDownloadProgress {
    pub target: OcrDownloadTarget,
    pub label: String,
    pub file_index: usize,
    pub file_total: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

impl OcrDownloadProgress {
    /// Returns normalized fraction `0.0..=1.0` when `total_bytes` is known.
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total_bytes.filter(|&t| t > 0)?;
        Some((self.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0) as f32)
    }
}

struct ModelFileSpec {
    rel_path: &'static str,
    hf_repo: &'static str,
    hf_file: &'static str,
    label: &'static str,
}

const PPOCRV6_SMALL_FILES: [ModelFileSpec; 4] = [
    ModelFileSpec {
        rel_path: "small_det/inference.yml",
        hf_repo: "PaddlePaddle/PP-OCRv6_small_det_onnx",
        hf_file: "inference.yml",
        label: "PP-OCRv6 det config",
    },
    ModelFileSpec {
        rel_path: "small_det/inference.onnx",
        hf_repo: "PaddlePaddle/PP-OCRv6_small_det_onnx",
        hf_file: "inference.onnx",
        label: "PP-OCRv6 det model",
    },
    ModelFileSpec {
        rel_path: "small_rec/inference.yml",
        hf_repo: "PaddlePaddle/PP-OCRv6_small_rec_onnx",
        hf_file: "inference.yml",
        label: "PP-OCRv6 rec config",
    },
    ModelFileSpec {
        rel_path: "small_rec/inference.onnx",
        hf_repo: "PaddlePaddle/PP-OCRv6_small_rec_onnx",
        hf_file: "inference.onnx",
        label: "PP-OCRv6 rec model",
    },
];

const FRANKEN_OCR_RELEASE_TAG: &str = "v0.10.0";

/// Downloads the requested OCR model bundle into `model_dir` (or [`AppConfig::default_ocr_model_dir`]).
pub fn download_ocr_models<F>(
    target: OcrDownloadTarget,
    model_dir: Option<&Path>,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(OcrDownloadProgress),
{
    let dest_root = model_dir
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(AppConfig::default_ocr_model_dir);

    std::fs::create_dir_all(&dest_root).map_err(|e| {
        format!(
            "failed to create OCR model directory {}: {e}",
            dest_root.display()
        )
    })?;

    match target {
        OcrDownloadTarget::PureRustPpOcrV6Small => {
            download_ppocrv6_small(&dest_root, &mut on_progress)?;
        }
        OcrDownloadTarget::FrankenOcr => {
            download_franken_ocr(&dest_root, &mut on_progress)?;
        }
    }

    Ok(dest_root)
}

fn build_http_agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .max_redirects(8)
        .build();
    config.into()
}

fn download_url_to_file<F>(
    agent: &ureq::Agent,
    url: &str,
    dest: &Path,
    target: OcrDownloadTarget,
    label: &str,
    file_index: usize,
    file_total: usize,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(OcrDownloadProgress),
{
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }

    let mut response = agent
        .get(url)
        .header("User-Agent", "SeePUI/0.1")
        .call()
        .map_err(|e| format!("HTTP request failed for {url}: {e}"))?;

    let total_bytes = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    let part_path = dest.with_extension("part");
    let mut out = std::fs::File::create(&part_path)
        .map_err(|e| format!("failed to create {}: {e}", part_path.display()))?;

    let mut reader = response.body_mut().as_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = std::fs::remove_file(&part_path);
            format!("download stream error for {label}: {e}")
        })?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| {
            let _ = std::fs::remove_file(&part_path);
            format!("failed writing {}: {e}", part_path.display())
        })?;
        downloaded += n as u64;

        if last_emit.elapsed() >= Duration::from_millis(90) {
            on_progress(OcrDownloadProgress {
                target,
                label: label.to_owned(),
                file_index,
                file_total,
                downloaded_bytes: downloaded,
                total_bytes,
            });
            last_emit = Instant::now();
        }
    }

    out.flush()
        .map_err(|e| format!("failed flushing {}: {e}", part_path.display()))?;
    drop(out);

    if downloaded == 0 {
        let _ = std::fs::remove_file(&part_path);
        return Err(format!("downloaded empty file from {url}"));
    }

    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(&part_path, dest)
        .map_err(|e| format!("failed to finalize {}: {e}", dest.display()))?;

    on_progress(OcrDownloadProgress {
        target,
        label: label.to_owned(),
        file_index,
        file_total,
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.or(Some(downloaded)),
    });

    Ok(())
}

fn download_ppocrv6_small<F>(dest_root: &Path, on_progress: &mut F) -> Result<(), String>
where
    F: FnMut(OcrDownloadProgress),
{
    let agent = build_http_agent();
    let mirrors = ["https://huggingface.co", "https://hf-mirror.com"];
    let total_files = PPOCRV6_SMALL_FILES.len();

    for (idx, spec) in PPOCRV6_SMALL_FILES.iter().enumerate() {
        let dest = dest_root.join(spec.rel_path);
        // Skip already-downloaded non-empty files so resumed downloads are instant.
        if dest
            .metadata()
            .map(|m| m.is_file() && m.len() > 256)
            .unwrap_or(false)
        {
            let size = dest.metadata().map(|m| m.len()).unwrap_or(0);
            on_progress(OcrDownloadProgress {
                target: OcrDownloadTarget::PureRustPpOcrV6Small,
                label: spec.label.to_owned(),
                file_index: idx + 1,
                file_total: total_files,
                downloaded_bytes: size,
                total_bytes: Some(size),
            });
            continue;
        }

        let mut last_err = String::new();
        let mut succeeded = false;
        for host in mirrors {
            let url = format!("{host}/{}/resolve/main/{}", spec.hf_repo, spec.hf_file);
            match download_url_to_file(
                &agent,
                &url,
                &dest,
                OcrDownloadTarget::PureRustPpOcrV6Small,
                spec.label,
                idx + 1,
                total_files,
                on_progress,
            ) {
                Ok(()) => {
                    succeeded = true;
                    break;
                }
                Err(err) => {
                    last_err = err;
                }
            }
        }
        if !succeeded {
            return Err(format!("failed to download {}: {last_err}", spec.label));
        }
    }

    Ok(())
}

fn franken_ocr_release_asset() -> Option<&'static str> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some("focr-aarch64-apple-darwin-neon-sdot-i8mm")
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        Some("focr-x86_64-apple-darwin")
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        Some("focr-x86_64-pc-windows-msvc.exe")
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        Some("focr-aarch64-pc-windows-msvc.exe")
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some("focr-x86_64-unknown-linux-gnu")
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        Some("focr-aarch64-unknown-linux-gnu")
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
    )))]
    {
        None
    }
}

fn download_franken_ocr<F>(dest_root: &Path, on_progress: &mut F) -> Result<(), String>
where
    F: FnMut(OcrDownloadProgress),
{
    let bin_name = if cfg!(target_os = "windows") {
        "focr.exe"
    } else {
        "focr"
    };
    let local_bin = dest_root.join(bin_name);

    if !local_bin.is_file() {
        let asset = franken_ocr_release_asset().ok_or_else(|| {
            "unsupported OS/architecture for prebuilt FrankenOCR binary".to_owned()
        })?;
        let url = format!(
            "https://github.com/Dicklesworthstone/franken_ocr/releases/download/{FRANKEN_OCR_RELEASE_TAG}/{asset}"
        );
        let agent = build_http_agent();
        download_url_to_file(
            &agent,
            &url,
            &local_bin,
            OcrDownloadTarget::FrankenOcr,
            "FrankenOCR (focr)",
            1,
            2,
            on_progress,
        )?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&local_bin, perms)
                .map_err(|e| format!("failed to chmod focr binary: {e}"))?;
        }
    }

    on_progress(OcrDownloadProgress {
        target: OcrDownloadTarget::FrankenOcr,
        label: "focr pull".to_owned(),
        file_index: 2,
        file_total: 2,
        downloaded_bytes: 0,
        total_bytes: None,
    });

    let mut cmd = Command::new(&local_bin);
    cmd.arg("pull");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("failed to run `focr pull`: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "`focr pull` failed ({}): {}",
            output.status,
            stderr.trim()
        ));
    }

    on_progress(OcrDownloadProgress {
        target: OcrDownloadTarget::FrankenOcr,
        label: "FrankenOCR ready".to_owned(),
        file_index: 2,
        file_total: 2,
        downloaded_bytes: 1,
        total_bytes: Some(1),
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ppocrv6_small_spec_matches_pure_rust_discovery_layout() {
        let rels: Vec<&str> = PPOCRV6_SMALL_FILES.iter().map(|f| f.rel_path).collect();
        assert!(rels.contains(&"small_det/inference.onnx"));
        assert!(rels.contains(&"small_det/inference.yml"));
        assert!(rels.contains(&"small_rec/inference.onnx"));
        assert!(rels.contains(&"small_rec/inference.yml"));
    }

    #[test]
    fn http_agent_uses_native_tls_provider() {
        let agent = build_http_agent();
        assert_eq!(
            agent.config().tls_config().provider(),
            ureq::tls::TlsProvider::NativeTls
        );
    }

    #[test]
    fn progress_fraction_clamps_cleanly() {
        let p = OcrDownloadProgress {
            target: OcrDownloadTarget::PureRustPpOcrV6Small,
            label: "test".into(),
            file_index: 1,
            file_total: 4,
            downloaded_bytes: 50,
            total_bytes: Some(100),
        };
        assert_eq!(p.fraction(), Some(0.5));
    }
}
