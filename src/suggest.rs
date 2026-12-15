use serde_json::Value;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
};
use windows_core::PCWSTR;

/// Fetches live web search autocomplete terms via Windows WinHTTP (zero extra crates).
pub fn fetch_web_suggestions(query: &str, limit: usize) -> Vec<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.contains("://") {
        return Vec::new();
    }
    let encoded: String = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect();
    let path = format!("/complete/search?client=firefox&q={encoded}");
    match winhttp_get("suggestqueries.google.com", &path) {
        Ok(body) => parse_firefox_suggest_json(&body, limit),
        Err(_) => Vec::new(),
    }
}

pub fn parse_firefox_suggest_json(raw: &str, limit: usize) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array().and_then(|a| a.get(1)).and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(limit)
        .map(ToString::to_string)
        .collect()
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn winhttp_get(host: &str, path: &str) -> Result<String, String> {
    unsafe {
        let agent = to_wide("Bravo/0.2");
        let h_session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _ = WinHttpSetTimeouts(h_session, 1500, 1500, 1500, 2000);

        let host_w = to_wide(host);
        let h_connect = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), 443, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpConnect failed".into());
        }

        let verb_w = to_wide("GET");
        let path_w = to_wide(path);
        let h_request = WinHttpOpenRequest(
            h_connect,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_request.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpOpenRequest failed".into());
        }

        let mut out = Vec::new();
        let sent = WinHttpSendRequest(h_request, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_request, std::ptr::null_mut()).is_ok();
        if sent {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_request, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let to_read = avail.min(16384) as usize;
                let mut buf = vec![0u8; to_read];
                let mut read: u32 = 0;
                if WinHttpReadData(h_request, buf.as_mut_ptr() as _, to_read as u32, &mut read)
                    .is_err()
                    || read == 0
                {
                    break;
                }
                out.extend_from_slice(&buf[..read as usize]);
                if out.len() > 65536 {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(h_request);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);

        if sent {
            Ok(String::from_utf8_lossy(&out).into_owned())
        } else {
            Err("WinHttp request failed".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_firefox_suggest_payload() {
        let raw = r#"["arrow",["arrow symbol","arrow png","arrow down","arrow right"]]"#;
        let out = parse_firefox_suggest_json(raw, 3);
        assert_eq!(out, vec!["arrow symbol", "arrow png", "arrow down"]);
    }
}
