use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Environment, ICoreWebView2_2, ICoreWebView2_4, ICoreWebView2_8,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
};
use webview2_com::{take_pwstr, DownloadStartingEventHandler, WebResourceRequestedEventHandler};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
};
use windows_core::{Interface, PCWSTR, PWSTR};
use wry::{WebView, WebViewExtWindows};

use crate::shield::Shield;
use crate::vault::ImportedCookie;
use crate::UserEvent;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Raises a child WebView2 host HWND to the top of its parent's Win32 z-order.
pub fn bring_to_top(webview: &WebView) {
    unsafe {
        let mut hwnd = HWND::default();
        if webview.controller().ParentWindow(&mut hwnd).is_ok() && !hwnd.0.is_null() {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

/// Hooks WebView2's WebResourceRequested event to block ad/tracker subresources in Rust.
/// Returns fast empty 200 OK responses so players (like YouTube) fail-fast without retry stalls.
pub fn attach_shield_hook(
    webview: &WebView,
    shield: Arc<Shield>,
    proxy: EventLoopProxy<UserEvent>,
) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let Ok(core2) = core.cast::<ICoreWebView2_2>() else {
            return;
        };
        let Ok(env): Result<ICoreWebView2Environment, _> = core2.Environment() else {
            return;
        };

        let star: Vec<u16> = "*\0".encode_utf16().collect();
        let _ = core.AddWebResourceRequestedFilter(
            PCWSTR(star.as_ptr()),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        );

        let last_notify = Arc::new(AtomicU64::new(0));
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let Ok(req) = args.Request() else {
                return Ok(());
            };
            let mut uri_pwstr = PWSTR::null();
            if req.Uri(&mut uri_pwstr).is_err() {
                return Ok(());
            }
            let uri = take_pwstr(uri_pwstr);
            // Fast-path pass-through for video chunks, thumbnails, and internal pages.
            if uri.contains("googlevideo.com")
                || uri.contains("ytimg.com")
                || uri.contains("ggpht.com")
                || uri.contains("bravo.localhost")
            {
                return Ok(());
            }
            if shield.should_block(&uri) {
                let reason: Vec<u16> = "OK\0".encode_utf16().collect();
                let headers: Vec<u16> =
                    "Content-Type: text/plain\r\nAccess-Control-Allow-Origin: *\0"
                        .encode_utf16()
                        .collect();
                if let Ok(resp) = env.CreateWebResourceResponse(
                    None,
                    200,
                    PCWSTR(reason.as_ptr()),
                    PCWSTR(headers.as_ptr()),
                ) {
                    let _ = args.SetResponse(&resp);
                }
                let t = now_ms();
                let prev = last_notify.load(Ordering::Relaxed);
                if t.saturating_sub(prev) >= 500
                    && last_notify
                        .compare_exchange(prev, t, Ordering::Relaxed, Ordering::Relaxed)
                        .is_ok()
                {
                    let _ = proxy.send_event(UserEvent::ShieldBlocked);
                }
            }
            Ok(())
        }));

        let mut token = 0i64;
        let _ = core.add_WebResourceRequested(&handler, &mut token);
    }
}

/// Hooks WebView2's DownloadStarting event so Bravo records download history for bravo://downloads.
pub fn attach_download_hook(webview: &WebView, proxy: EventLoopProxy<UserEvent>) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let Ok(core4) = core.cast::<ICoreWebView2_4>() else {
            return;
        };
        let handler = DownloadStartingEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut path_pwstr = PWSTR::null();
            let path = if args.ResultFilePath(&mut path_pwstr).is_ok() {
                take_pwstr(path_pwstr)
            } else {
                String::new()
            };
            let (url, total_bytes) = if let Ok(op) = args.DownloadOperation() {
                let mut uri_pwstr = PWSTR::null();
                let u = if op.Uri(&mut uri_pwstr).is_ok() {
                    take_pwstr(uri_pwstr)
                } else {
                    String::new()
                };
                let mut bytes: i64 = 0;
                let _ = op.TotalBytesToReceive(&mut bytes);
                (u, bytes)
            } else {
                (String::new(), 0)
            };
            let filename = std::path::Path::new(&path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("download")
                .to_string();
            let _ = proxy.send_event(UserEvent::DownloadStarted {
                filename,
                url,
                path,
                total_bytes,
            });
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core4.add_DownloadStarting(&handler, &mut token);
    }
}

/// Returns true if the WebView2 tab is currently playing audio (exempt from auto-sleep).
pub fn is_playing_audio(webview: &WebView) -> bool {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return false;
        };
        let Ok(core8) = core.cast::<ICoreWebView2_8>() else {
            return false;
        };
        let mut playing = windows_core::BOOL(0);
        if core8.IsDocumentPlayingAudio(&mut playing).is_ok() {
            playing.as_bool()
        } else {
            false
        }
    }
}

/// Injects user-exported cookies into WebView2's shared CookieManager so Bravo stays signed in.
pub fn import_cookies_into_webview(
    webview: &WebView,
    cookies: &[ImportedCookie],
) -> Result<usize, String> {
    unsafe {
        let core = webview
            .controller()
            .CoreWebView2()
            .map_err(|e| format!("CoreWebView2 unavailable: {e}"))?;
        let core2 = core
            .cast::<ICoreWebView2_2>()
            .map_err(|e| format!("ICoreWebView2_2 unavailable: {e}"))?;
        let manager = core2
            .CookieManager()
            .map_err(|e| format!("CookieManager unavailable: {e}"))?;

        let mut added = 0;
        for c in cookies {
            if c.name.is_empty() || c.domain.is_empty() {
                continue;
            }
            let name_w: Vec<u16> = c.name.encode_utf16().chain(std::iter::once(0)).collect();
            let val_w: Vec<u16> = c.value.encode_utf16().chain(std::iter::once(0)).collect();
            let dom_w: Vec<u16> = c.domain.encode_utf16().chain(std::iter::once(0)).collect();
            let path = if c.path.is_empty() { "/" } else { &c.path };
            let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

            if let Ok(cookie) = manager.CreateCookie(
                PCWSTR(name_w.as_ptr()),
                PCWSTR(val_w.as_ptr()),
                PCWSTR(dom_w.as_ptr()),
                PCWSTR(path_w.as_ptr()),
            ) {
                let _ = cookie.SetIsSecure(c.secure);
                let _ = cookie.SetIsHttpOnly(c.http_only);
                if let Some(exp) = c.expiration {
                    if exp > 0.0 {
                        let _ = cookie.SetExpires(exp);
                    }
                }
                if manager.AddOrUpdateCookie(&cookie).is_ok() {
                    added += 1;
                }
            }
        }
        Ok(added)
    }
}

/// Sets native WebView2 zoom factor (1.0 = 100%).
pub fn set_zoom_factor(webview: &WebView, factor: f64) {
    unsafe {
        let _ = webview.controller().SetZoomFactor(factor);
    }
}

/// Clears all cookies from WebView2's shared CookieManager.
pub fn clear_all_cookies(webview: &WebView) -> Result<(), String> {
    unsafe {
        let core = webview
            .controller()
            .CoreWebView2()
            .map_err(|e| format!("CoreWebView2 unavailable: {e}"))?;
        let core2 = core
            .cast::<ICoreWebView2_2>()
            .map_err(|e| format!("ICoreWebView2_2 unavailable: {e}"))?;
        let manager = core2
            .CookieManager()
            .map_err(|e| format!("CookieManager unavailable: {e}"))?;
        manager
            .DeleteAllCookies()
            .map_err(|e| format!("DeleteAllCookies failed: {e}"))
    }
}
