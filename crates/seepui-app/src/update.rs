//! Update checking, GitHub proxy mirror benchmarking, verified downloading, and self-updating.

mod installer;
mod mirror;
mod sha256;
#[cfg(any(target_os = "windows", test))]
mod zip_extract;

use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub use installer::{UpdateTarget, handle_post_update_startup};
use sha256::{Sha256, format_hex, parse_sha256_digest};

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/chi11321/SeePUI/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/chi11321/SeePUI/releases/latest";
const DOWNLOAD_TIMEOUT_SECS: u64 = 1_800;

/// Matched release binary asset for the current OS, CPU architecture, and OCR feature variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    pub sha256: Option<[u8; 32]>,
}

/// Information about the newest published release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Original GitHub tag, e.g. `v0.2.0`.
    pub tag: String,
    /// Version without a leading `v`, e.g. `0.2.0`.
    pub version: String,
    /// Browser URL of the release page.
    pub url: String,
    /// Matched downloadable asset for this platform & build variant, if present.
    pub asset: Option<ReleaseAsset>,
}

/// Progress messages emitted by the background self-update worker thread.
#[derive(Debug, Clone)]
pub enum UpdateWorkerMessage {
    Downloading {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    Installing,
    ReadyToRestart {
        version: String,
    },
    Cancelled,
    Failed(String),
}

/// Returns the expected GitHub Release asset filename for this platform, architecture, and build
/// variant (`with OCR` vs `-without-ocr`), matching `.github/workflows/release.yml`.
pub fn current_asset_name(tag: &str) -> Option<String> {
    let suffix = if cfg!(any(feature = "pure-rust-ocr", feature = "franken-ocr")) {
        ""
    } else {
        "-without-ocr"
    };
    asset_name_for(tag, std::env::consts::OS, std::env::consts::ARCH, suffix)
}

fn asset_name_for(tag: &str, os: &str, arch: &str, suffix: &str) -> Option<String> {
    let (os_part, ext) = match os {
        "macos" => ("macos", "dmg"),
        "linux" => ("linux", "AppImage"),
        "windows" => ("windows", "zip"),
        _ => return None,
    };
    let arch_part = match arch {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        _ => return None,
    };
    Some(format!("SeePUI-{tag}-{os_part}-{arch_part}{suffix}.{ext}"))
}

/// Fetches the latest release from GitHub (blocking; call from a worker thread).
pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    let mut req = minreq::get(LATEST_RELEASE_API)
        .with_header("User-Agent", concat!("SeePUI/", env!("CARGO_PKG_VERSION")))
        .with_header("Accept", "application/vnd.github+json")
        .with_timeout(15)
        .with_max_redirects(5);
    if let Some(proxy_url) = seepui_core::resolve_http_proxy(LATEST_RELEASE_API)
        && let Ok(proxy) = minreq::Proxy::new(proxy_url)
    {
        req = req.with_proxy(proxy);
    }
    let response = req.send().map_err(|e| e.to_string())?;
    if !(200..300).contains(&response.status_code) {
        return Err(format!("HTTP {}", response.status_code));
    }
    let body = response.as_str().map_err(|e| e.to_string())?;
    parse_release(body)
}

fn parse_release(body: &str) -> Result<ReleaseInfo, String> {
    parse_release_for_asset(body, current_asset_name)
}

fn parse_release_for_asset<F>(body: &str, asset_name_fn: F) -> Result<ReleaseInfo, String>
where
    F: FnOnce(&str) -> Option<String>,
{
    let json: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing tag_name".to_string())?
        .to_string();
    let url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(RELEASES_PAGE)
        .to_string();

    let expected_name = asset_name_fn(&tag);
    let asset = expected_name.and_then(|want| {
        json.get("assets")?.as_array()?.iter().find_map(|item| {
            let name = item.get("name")?.as_str()?;
            if name != want {
                return None;
            }
            let download_url = item.get("browser_download_url")?.as_str()?.to_string();
            let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            let sha256 = item
                .get("digest")
                .and_then(|v| v.as_str())
                .and_then(parse_sha256_digest);
            Some(ReleaseAsset {
                name: name.to_string(),
                download_url,
                size,
                sha256,
            })
        })
    });

    Ok(ReleaseInfo {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        tag,
        url,
        asset,
    })
}

/// Benchmarks GitHub direct + proxy mirrors, downloads & SHA-256 verifies `asset`, installs it
/// atomically over the current installation, and spawns the detached restart helper.
pub fn download_and_install<F>(
    release: &ReleaseInfo,
    cancelled: Arc<AtomicBool>,
    mut on_message: F,
) where
    F: FnMut(UpdateWorkerMessage),
{
    let Some(asset) = release.asset.as_ref() else {
        on_message(UpdateWorkerMessage::Failed(
            "no matching release package for this platform".into(),
        ));
        return;
    };
    let Some(target) = UpdateTarget::detect() else {
        on_message(UpdateWorkerMessage::Failed(
            "in-place update is unavailable for this installation".into(),
        ));
        return;
    };

    on_message(UpdateWorkerMessage::Downloading {
        downloaded_bytes: 0,
        total_bytes: (asset.size > 0).then_some(asset.size),
    });
    let mirrors = match mirror::benchmark_mirrors(&asset.download_url, asset.size, &cancelled) {
        Ok(m) => m,
        Err(_) if cancelled.load(Ordering::Relaxed) => {
            on_message(UpdateWorkerMessage::Cancelled);
            return;
        }
        Err(e) => {
            on_message(UpdateWorkerMessage::Failed(e));
            return;
        }
    };

    let mut staged = match target.stage_file() {
        Ok(f) => f,
        Err(e) => {
            on_message(UpdateWorkerMessage::Failed(e));
            return;
        }
    };

    let mut last_err = String::from("all download mirrors failed");
    let mut downloaded_ok = false;

    for candidate in &mirrors {
        if cancelled.load(Ordering::Relaxed) {
            on_message(UpdateWorkerMessage::Cancelled);
            return;
        }

        // Truncate and rewind staging file before each mirror attempt.
        if let Err(e) = staged
            .as_file_mut()
            .set_len(0)
            .and_then(|()| staged.as_file_mut().seek(SeekFrom::Start(0)))
        {
            on_message(UpdateWorkerMessage::Failed(format!(
                "failed to reset staging file: {e}"
            )));
            return;
        }

        on_message(UpdateWorkerMessage::Downloading {
            downloaded_bytes: 0,
            total_bytes: (asset.size > 0).then_some(asset.size),
        });

        match stream_and_verify_from_url(
            &candidate.url,
            asset,
            staged.as_file_mut(),
            &cancelled,
            &mut on_message,
        ) {
            Ok(()) => {
                downloaded_ok = true;
                break;
            }
            Err(DownloadError::Cancelled) => {
                on_message(UpdateWorkerMessage::Cancelled);
                return;
            }
            Err(DownloadError::Failed(err)) => {
                last_err = format!("{} ({err})", candidate.name);
            }
        }
    }

    if !downloaded_ok {
        on_message(UpdateWorkerMessage::Failed(last_err));
        return;
    }

    on_message(UpdateWorkerMessage::Installing);
    match target.install_and_spawn_restart(staged) {
        Ok(()) => on_message(UpdateWorkerMessage::ReadyToRestart {
            version: release.version.clone(),
        }),
        Err(err) => on_message(UpdateWorkerMessage::Failed(err)),
    }
}

enum DownloadError {
    Cancelled,
    Failed(String),
}

fn stream_and_verify_from_url<F>(
    url: &str,
    asset: &ReleaseAsset,
    out: &mut std::fs::File,
    cancelled: &AtomicBool,
    on_message: &mut F,
) -> Result<(), DownloadError>
where
    F: FnMut(UpdateWorkerMessage),
{
    let mut req = minreq::get(url)
        .with_header("User-Agent", concat!("SeePUI/", env!("CARGO_PKG_VERSION")))
        .with_timeout(DOWNLOAD_TIMEOUT_SECS)
        .with_max_redirects(8);
    if let Some(proxy_url) = seepui_core::resolve_http_proxy(url)
        && let Ok(proxy) = minreq::Proxy::new(proxy_url)
    {
        req = req.with_proxy(proxy);
    }

    let mut resp = req
        .send_lazy()
        .map_err(|e| DownloadError::Failed(e.to_string()))?;
    if !(200..300).contains(&resp.status_code) {
        return Err(DownloadError::Failed(format!("HTTP {}", resp.status_code)));
    }
    if let Some((_, ct)) = resp
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        && ct.to_ascii_lowercase().contains("text/html")
    {
        return Err(DownloadError::Failed("unexpected HTML response".into()));
    }

    let header_len = resp
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<u64>().ok());
    let total_bytes = if asset.size > 0 {
        Some(asset.size)
    } else {
        header_len
    };

    let mut buf = vec![0u8; 64 * 1024];
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        let n = resp
            .read(&mut buf)
            .map_err(|e| DownloadError::Failed(format!("read error: {e}")))?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        out.write_all(chunk)
            .map_err(|e| DownloadError::Failed(format!("disk write error: {e}")))?;
        hasher.update(chunk);
        downloaded += n as u64;

        if last_emit.elapsed() >= Duration::from_millis(90) {
            on_message(UpdateWorkerMessage::Downloading {
                downloaded_bytes: downloaded,
                total_bytes,
            });
            last_emit = Instant::now();
        }
    }

    out.flush()
        .map_err(|e| DownloadError::Failed(format!("disk flush error: {e}")))?;

    if downloaded == 0 {
        return Err(DownloadError::Failed("downloaded empty file".into()));
    }
    if asset.size > 0 && downloaded != asset.size {
        return Err(DownloadError::Failed(format!(
            "size mismatch (expected {}, got {downloaded})",
            asset.size
        )));
    }
    if let Some(expected_sha) = asset.sha256 {
        let actual = hasher.finalize();
        if actual != expected_sha {
            return Err(DownloadError::Failed(format!(
                "SHA-256 mismatch (got {})",
                &format_hex(&actual)[..12]
            )));
        }
    }

    on_message(UpdateWorkerMessage::Downloading {
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.or(Some(downloaded)),
    });
    Ok(())
}

fn parse_version(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next()?;
    let parts: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty())
}

/// Returns true when `latest` is strictly newer than `current` (numeric dotted comparison).
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.0.2", "0.0.1"));
        assert!(is_newer("v0.1.0", "0.0.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.0.1", "0.0.1"));
        assert!(!is_newer("0.0.1", "0.0.2"));
        assert!(!is_newer("garbage", "0.0.1"));
        assert!(!is_newer("0.0.1", "0.0.1.0"));
    }

    #[test]
    fn builds_release_asset_names_matching_ci() {
        assert_eq!(
            asset_name_for("v0.2.0", "macos", "aarch64", "").as_deref(),
            Some("SeePUI-v0.2.0-macos-aarch64.dmg")
        );
        assert_eq!(
            asset_name_for("v0.2.0", "linux", "x86_64", "-without-ocr").as_deref(),
            Some("SeePUI-v0.2.0-linux-x86_64-without-ocr.AppImage")
        );
        assert_eq!(
            asset_name_for("v0.2.0", "windows", "x86_64", "").as_deref(),
            Some("SeePUI-v0.2.0-windows-x86_64.zip")
        );
    }

    #[test]
    fn parses_release_json_with_asset_and_digest() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/chi11321/SeePUI/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "SeePUI-v0.2.0-macos-aarch64.dmg",
                    "size": 12345678,
                    "digest": "sha256:577c6b99a43f7cc4bdab5750cafc4d06728c816932081dafa27d9bfe0c42b048",
                    "browser_download_url": "https://github.com/chi11321/SeePUI/releases/download/v0.2.0/SeePUI-v0.2.0-macos-aarch64.dmg"
                }
            ]
        }"#;
        let r = parse_release_for_asset(json, |tag| {
            asset_name_for(tag, "macos", "aarch64", "")
        })
        .unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.tag, "v0.2.0");
        let asset = r.asset.expect("matched asset");
        assert_eq!(asset.size, 12345678);
        assert!(asset.sha256.is_some());
        assert!(asset.download_url.ends_with(".dmg"));
        assert!(parse_release("{}").is_err());
    }
}
