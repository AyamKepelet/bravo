use url::Url;

pub const NEWTAB_URL: &str = "bravo://newtab";
pub const DOWNLOADS_URL: &str = "bravo://downloads";
pub const EXTENSIONS_URL: &str = "bravo://extensions";

/// Turns raw address-bar input into a navigable URL (or Brave Search query).
pub fn resolve_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == NEWTAB_URL {
        return NEWTAB_URL.to_string();
    }
    if trimmed == DOWNLOADS_URL || trimmed == EXTENSIONS_URL {
        return trimmed.to_string();
    }

    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("file://")
    {
        return strip_tracking_params(trimmed);
    }

    // Treat single-token inputs with a dot (or localhost[:port]) as URLs.
    let no_spaces = !trimmed.contains(char::is_whitespace);
    let looks_like_host = trimmed.starts_with("localhost")
        || trimmed.starts_with("127.0.0.1")
        || (trimmed.contains('.') && !trimmed.starts_with('.') && !trimmed.ends_with('.'));

    if no_spaces && looks_like_host {
        let candidate = format!("https://{trimmed}");
        if Url::parse(&candidate).is_ok() {
            return strip_tracking_params(&candidate);
        }
    }

    let encoded: String = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect();
    format!("https://search.brave.com/search?q={encoded}")
}

/// Strips common ad/campaign tracking query parameters while leaving functional params intact.
pub fn strip_tracking_params(raw: &str) -> String {
    let Ok(mut parsed) = Url::parse(raw) else {
        return raw.to_string();
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return raw.to_string();
    }
    let Some(_) = parsed.query() else {
        return raw.to_string();
    };
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| {
            let lower = k.to_ascii_lowercase();
            !(lower.starts_with("utm_")
                || matches!(
                    lower.as_str(),
                    "fbclid" | "gclid" | "dclid" | "msclkid" | "mc_cid" | "mc_eid"
                ))
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in kept {
            ser.append_pair(&k, &v);
        }
        parsed.set_query(Some(&ser.finish()));
    }
    parsed.into()
}

/// Extracts the lowercase host from a URL string, if present.
pub fn extract_host(raw: &str) -> Option<String> {
    Url::parse(raw)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_urls_and_searches() {
        assert_eq!(resolve_input(""), NEWTAB_URL);
        assert_eq!(resolve_input("example.com"), "https://example.com");
        assert_eq!(resolve_input("https://rust-lang.org"), "https://rust-lang.org");
        assert_eq!(resolve_input("localhost:3000"), "https://localhost:3000");
        assert_eq!(
            resolve_input("rust webview2 tutorial"),
            "https://search.brave.com/search?q=rust+webview2+tutorial"
        );
    }

    #[test]
    fn strips_tracking_params_preserving_real_params() {
        assert_eq!(
            strip_tracking_params("https://example.com/watch?v=abc&utm_source=x&fbclid=123"),
            "https://example.com/watch?v=abc"
        );
        assert_eq!(
            strip_tracking_params("https://example.com/page?utm_medium=social"),
            "https://example.com/page"
        );
        assert_eq!(
            resolve_input("example.com/watch?v=abc&utm_source=x&fbclid=123"),
            "https://example.com/watch?v=abc"
        );
    }

    #[test]
    fn extracts_host() {
        assert_eq!(
            extract_host("https://Ads.DoubleClick.Net/pagead/js"),
            Some("ads.doubleclick.net".to_string())
        );
        assert_eq!(extract_host("bravo://newtab"), Some("newtab".to_string()));
    }
}
