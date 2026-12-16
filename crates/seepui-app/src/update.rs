//! Update checking against the latest GitHub Release.

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/chi11321/SeePUI/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/chi11321/SeePUI/releases/latest";

/// Information about the newest published release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Version without a leading `v`, e.g. `0.0.2`.
    pub version: String,
    /// Browser URL of the release page.
    pub url: String,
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
    let json: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing tag_name".to_string())?;
    let url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    Ok(ReleaseInfo {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        url,
    })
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
    fn parses_release_json() {
        let r = parse_release(r#"{"tag_name":"v0.0.2","html_url":"https://github.com/x/y/releases/tag/v0.0.2"}"#)
            .unwrap();
        assert_eq!(r.version, "0.0.2");
        assert!(r.url.ends_with("v0.0.2"));
        assert!(parse_release("{}").is_err());
    }
}
