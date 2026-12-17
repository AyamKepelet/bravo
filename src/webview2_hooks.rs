use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Environment, ICoreWebView2_19, ICoreWebView2_2, ICoreWebView2_3, ICoreWebView2_4,
    ICoreWebView2_8, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
};
use webview2_com::{
    take_pwstr, ContainsFullScreenElementChangedEventHandler, DownloadStartingEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, SourceChangedEventHandler, TrySuspendCompletedHandler,
    WebResourceRequestedEventHandler,
};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
};
use windows_core::{Interface, PCWSTR, PWSTR};
use wry::{WebView, WebViewExtWindows};

use crate::shield::Shield;
use crate::vault::ImportedCookie;
use crate::UserEvent;

/// Tuned WebView2 Chromium args: instant media autoplay, shared renderer per site, no background bloat.
pub const BRAVO_WEBVIEW_ARGS: &str = "--autoplay-policy=no-user-gesture-required --process-per-site --disable-background-networking --disable-sync --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --enable-features=RemoveRedirectionBitmap";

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

/// Tells WebView2's V8/Blink to target low memory usage (or normal when active).
pub fn set_low_memory_mode(webview: &WebView, low: bool) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let Ok(core19) = core.cast::<ICoreWebView2_19>() else {
            return;
        };
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        let _ = core19.SetMemoryUsageTargetLevel(level);
    }
}

/// Suspends a hidden WebView2 (0% CPU + trimmed RAM) while preserving scroll/form state.
pub fn suspend_webview(webview: &WebView) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let Ok(core3) = core.cast::<ICoreWebView2_3>() else {
            return;
        };
        let handler = TrySuspendCompletedHandler::create(Box::new(|_hr, _ok| Ok(())));
        let _ = core3.TrySuspend(&handler);
    }
}

/// Resumes a previously suspended WebView2 immediately when shown again.
pub fn resume_webview(webview: &WebView) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let Ok(core3) = core.cast::<ICoreWebView2_3>() else {
            return;
        };
        let _ = core3.Resume();
    }
}

/// Opens target="_blank" / Ctrl+Click links as new Bravo tabs while preserving sized OAuth popups.
pub fn attach_new_window_hook(webview: &WebView, proxy: EventLoopProxy<UserEvent>) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let handler = NewWindowRequestedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            // Let explicit-size popups (e.g. Google Sign-In OAuth dialogs) open natively.
            if let Ok(features) = args.WindowFeatures() {
                let mut has_size = windows_core::BOOL(0);
                if features.HasSize(&mut has_size).is_ok() && has_size.as_bool() {
                    return Ok(());
                }
            }
            let mut uri_pwstr = PWSTR::null();
            if args.Uri(&mut uri_pwstr).is_ok() {
                let uri = take_pwstr(uri_pwstr);
                if uri.starts_with("https://") || uri.starts_with("http://") {
                    let _ = args.SetHandled(true);
                    let _ = proxy.send_event(UserEvent::OpenUrlInNewTab(uri));
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_NewWindowRequested(&handler, &mut token);
    }
}

/// Tracks real page load start/completion for the Chrome Bar loading indicator.
pub fn attach_loading_hooks(webview: &WebView, tab_id: u64, proxy: EventLoopProxy<UserEvent>) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let p_start = proxy.clone();
        let start_handler =
            NavigationStartingEventHandler::create(Box::new(move |_sender, _args| {
                let _ = p_start.send_event(UserEvent::TabLoading {
                    id: tab_id,
                    loading: true,
                });
                Ok(())
            }));
        let mut t1 = 0i64;
        let _ = core.add_NavigationStarting(&start_handler, &mut t1);

        let p_done = proxy;
        let done_handler =
            NavigationCompletedEventHandler::create(Box::new(move |_sender, _args| {
                let _ = p_done.send_event(UserEvent::TabLoading {
                    id: tab_id,
                    loading: false,
                });
                Ok(())
            }));
        let mut t2 = 0i64;
        let _ = core.add_NavigationCompleted(&done_handler, &mut t2);
    }
}

/// Tracks SPA/history.pushState URL changes (YouTube, GitHub, etc.) that don't fire NavigationStarting.
pub fn attach_source_changed_hook(webview: &WebView, tab_id: u64, proxy: EventLoopProxy<UserEvent>) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let handler = SourceChangedEventHandler::create(Box::new(move |sender, _args| {
            if let Some(wv) = sender {
                let mut uri_pwstr = PWSTR::null();
                if wv.Source(&mut uri_pwstr).is_ok() {
                    let url = take_pwstr(uri_pwstr);
                    if !url.is_empty() {
                        let _ = proxy.send_event(UserEvent::TabUrl { id: tab_id, url });
                    }
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_SourceChanged(&handler, &mut token);
    }
}

/// Hooks HTML5 element fullscreen (e.g. YouTube video fullscreen) so Bravo expands the window & hides Chrome UI.
pub fn attach_fullscreen_hook(webview: &WebView, tab_id: u64, proxy: EventLoopProxy<UserEvent>) {
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let handler =
            ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _args| {
                if let Some(wv) = sender {
                    let mut is_full = windows_core::BOOL(0);
                    if wv.ContainsFullScreenElement(&mut is_full).is_ok() {
                        let _ = proxy.send_event(UserEvent::PageFullscreen {
                            id: tab_id,
                            fullscreen: is_full.as_bool(),
                        });
                    }
                }
                Ok(())
            }));
        let mut token = 0i64;
        let _ = core.add_ContainsFullScreenElementChanged(&handler, &mut token);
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

/// Returns true if the WebView2 tab is currently playing audio (exempt from auto-sleep & suspend).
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

/// Sums real Windows working-set RAM (in MB) for bravo.exe and all descendant WebView2 processes.
pub fn measure_bravo_ram_mb() -> u64 {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return 0;
        };
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                children
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push(entry.th32ProcessID);
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);

        let root_pid = std::process::id();
        let mut stack = vec![root_pid];
        let mut seen = HashSet::new();
        let mut total_bytes: u64 = 0;

        while let Some(pid) = stack.pop() {
            if !seen.insert(pid) {
                continue;
            }
            if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut counters = PROCESS_MEMORY_COUNTERS {
                    cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                    ..Default::default()
                };
                if GetProcessMemoryInfo(
                    handle,
                    &mut counters,
                    std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                )
                .is_ok()
                {
                    total_bytes += counters.WorkingSetSize as u64;
                }
                let _ = CloseHandle(handle);
            }
            if let Some(kids) = children.get(&pid) {
                stack.extend(kids.iter().copied());
            }
        }
        total_bytes / (1024 * 1024)
    }
}

/// Removes leftover `bravo_private_<pid>` temp directories whose owning process has exited.
pub fn cleanup_stale_private_dirs() {
    let mut alive_pids = HashSet::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    alive_pids.insert(entry.th32ProcessID);
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
    }
    let self_pid = std::process::id();
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Some(pid_str) = name_str.strip_prefix("bravo_private_") else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        if pid != self_pid && !alive_pids.contains(&pid) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}
