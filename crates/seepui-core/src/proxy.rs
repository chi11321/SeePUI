//! Environment-variable HTTP proxy resolution (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`).

/// Resolves an HTTP proxy URL from standard environment variables for `target_url`, respecting
/// `NO_PROXY` / `no_proxy`.
///
/// Trailing slashes are stripped so callers can pass the result straight to `minreq::Proxy::new`.
pub fn resolve_http_proxy(target_url: &str) -> Option<String> {
    let get = |key: &str| std::env::var(key).ok();
    resolve_http_proxy_with(target_url, get)
}

fn resolve_http_proxy_with<F>(target_url: &str, mut env: F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    let host = extract_host(target_url);
    let no_proxy = env("NO_PROXY")
        .or_else(|| env("no_proxy"))
        .unwrap_or_default();
    if let Some(host) = host
        && host_matches_no_proxy(host, &no_proxy)
    {
        return None;
    }

    let is_https = target_url
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"));
    let keys: &[&str] = if is_https {
        &[
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
            "HTTP_PROXY",
            "http_proxy",
        ]
    } else {
        &["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
    };

    for key in keys {
        if let Some(raw) = env(key) {
            let trimmed = raw.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn extract_host(url: &str) -> Option<&str> {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = after_scheme.split('/').next()?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if host_port.starts_with('[') {
        host_port.split(']').next().map(|s| &s[1..])
    } else {
        host_port.split(':').next()
    }
    .filter(|h| !h.is_empty())
}

fn host_matches_no_proxy(host: &str, no_proxy: &str) -> bool {
    let host_lower = host.to_ascii_lowercase();
    for entry in no_proxy.split(',') {
        let rule = entry.trim().to_ascii_lowercase();
        if rule.is_empty() {
            continue;
        }
        if rule == "*" {
            return true;
        }
        let rule_host = rule.split(':').next().unwrap_or(&rule);
        let stripped = rule_host.trim_start_matches('.');
        if stripped.is_empty() {
            continue;
        }
        if host_lower == stripped
            || (host_lower.len() > stripped.len()
                && host_lower.ends_with(stripped)
                && host_lower.as_bytes()[host_lower.len() - stripped.len() - 1] == b'.')
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_https_and_http_proxies_with_trailing_slash_trimmed() {
        let proxy = resolve_http_proxy_with("https://api.github.com/repos/x/y", |k| match k {
            "HTTPS_PROXY" => Some("http://127.0.0.1:7890/".into()),
            _ => None,
        });
        assert_eq!(proxy.as_deref(), Some("http://127.0.0.1:7890"));

        let fallback = resolve_http_proxy_with("https://huggingface.co/file", |k| match k {
            "all_proxy" => Some("http://proxy.local:8080".into()),
            _ => None,
        });
        assert_eq!(fallback.as_deref(), Some("http://proxy.local:8080"));
    }

    #[test]
    fn respects_no_proxy_rules() {
        let env = |k: &str| match k {
            "HTTPS_PROXY" => Some("http://127.0.0.1:7890".into()),
            "NO_PROXY" => Some("localhost, .github.com, example.org".into()),
            _ => None,
        };
        assert_eq!(
            resolve_http_proxy_with("https://api.github.com/releases", env),
            None
        );
        assert_eq!(
            resolve_http_proxy_with("https://example.org/test", env),
            None
        );
        assert_eq!(
            resolve_http_proxy_with("https://notexample.org/test", env).as_deref(),
            Some("http://127.0.0.1:7890")
        );
    }
}
