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
        return trimmed.to_string();
    }

    // Treat single-token inputs with a dot (or localhost[:port]) as URLs.
    let no_spaces = !trimmed.contains(char::is_whitespace);
    let looks_like_host = trimmed.starts_with("localhost")
        || trimmed.starts_with("127.0.0.1")
        || (trimmed.contains('.') && !trimmed.starts_with('.') && !trimmed.ends_with('.'));

    if no_spaces && looks_like_host {
        let candidate = format!("https://{trimmed}");
        if Url::parse(&candidate).is_ok() {
            return candidate;
        }
    }

    let encoded: String = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect();
    format!("https://search.brave.com/search?q={encoded}")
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
    fn extracts_host() {
        assert_eq!(
            extract_host("https://Ads.DoubleClick.Net/pagead/js"),
            Some("ads.doubleclick.net".to_string())
        );
        assert_eq!(extract_host("bravo://newtab"), Some("newtab".to_string()));
    }
}
