#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod brave_import;
mod page_scripts;
mod profile;
mod shield;
mod suggest;
mod url_util;
mod vault;
mod webview2_hooks;

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Fullscreen, Icon, Window, WindowBuilder};
use wry::dpi::{LogicalPosition as WryPos, LogicalSize as WrySize};
use wry::{Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

use crate::profile::{Bookmark, HistoryEntry, Profile, SavedTab, Suggestion, TabGroup};
use crate::shield::Shield;
use crate::url_util::{
    extract_host, resolve_input, strip_tracking_params, DOWNLOADS_URL, EXTENSIONS_URL, NEWTAB_URL,
};

const CHROME_HEIGHT: f64 = 114.0;
const SIDEBAR_RAIL_W: f64 = 48.0;
const SIDEBAR_PANEL_W: f64 = 316.0;
const AI_PANEL_W: f64 = 390.0;
const SLEEP_TICK_SECS: u64 = 15;

const CHROME_HTML: &str = include_str!("chrome_ui.html");
const SIDEBAR_HTML: &str = include_str!("sidebar_ui.html");
const POPUP_HTML: &str = include_str!("popup_ui.html");
const NEWTAB_HTML: &str = include_str!("newtab.html");
const DOWNLOADS_HTML: &str = include_str!("downloads.html");
const EXTENSIONS_HTML: &str = include_str!("extensions.html");
const BRAVO_LOGO_PNG: &[u8] = include_bytes!("../assets/bravo-logo.png");
const BRAVO_ICON_RGBA: &[u8] = include_bytes!("../assets/bravo-64.rgba");
const BRAVO_LOGO_B64: &str = include_str!("../assets/bravo-32.b64");

#[derive(Debug)]
enum UserEvent {
    ChromeCmd(ChromeCmd),
    TabTitle { id: u64, title: String },
    TabUrl { id: u64, url: String },
    TabFavicon { id: u64, url: String },
    TabLoading { id: u64, loading: bool },
    PageFullscreen { id: u64, fullscreen: bool },
    OpenUrlInNewTab(String),
    TabShortcut(String),
    InternalAction { tab_id: u64, action: String },
    WebSuggestions { seq: u64, items: Vec<String> },
    DownloadStarted { filename: String, url: String, path: String, total_bytes: i64 },
    SleepTick,
    ShieldBlocked,
    ExitRequested,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum ChromeCmd {
    Ready,
    NewTab,
    NewWindow,
    NewPrivateWindow,
    SelectTab { id: u64 },
    CloseTab { id: u64 },
    CloseActiveTab,
    NextTab,
    TogglePin { id: u64 },
    SleepInactive,
    CreateGroup { name: String, color: String, tab_id: Option<u64> },
    ToggleGroupCollapse { id: u64 },
    UpdateGroup { id: u64, name: String, color: String },
    AssignTabGroup { tab_id: u64, group_id: Option<u64> },
    SleepGroup { id: u64 },
    DeleteGroup { id: u64 },
    Navigate { input: String },
    Back,
    Forward,
    Reload,
    ToggleBookmark,
    ToggleShield,
    ToggleAutoSleep,
    SetSleepTimeout { secs: u64 },
    ToggleReader,
    ToggleAiPanel,
    OpenInternal { url: String },
    ImportBrave,
    ImportLogins,
    FillLogin,
    Suggest { query: String },
    HighlightSuggestion { index: i32 },
    OpenPopup { kind: String, group_id: Option<u64> },
    ClosePopup { #[serde(default)] only_kind: Option<String> },
    SetSidebar { visible: bool },
    OpenSidebarPanel { panel: String },
    SetAccent { accent: String },
    ZoomDelta { delta: i32 },
    ZoomReset,
    ToggleFullscreen,
    PrintPage,
    FindInPage,
    ClearBrowsingData,
    ExitApp,
}

#[derive(Serialize)]
struct UiTab {
    id: u64,
    title: String,
    url: String,
    favicon: String,
    active: bool,
    sleeping: bool,
    pinned: bool,
    group_id: Option<u64>,
}

#[derive(Serialize)]
struct UiState {
    tabs: Vec<UiTab>,
    groups: Vec<TabGroup>,
    active_url: String,
    bookmarked: bool,
    has_saved_login: bool,
    shield_enabled: bool,
    auto_sleep_enabled: bool,
    sleep_timeout_secs: u64,
    ai_panel_open: bool,
    active_loading: bool,
    ram_mb: u64,
    blocked_count: u64,
    bookmarks: Vec<Bookmark>,
    history: Vec<HistoryEntry>,
    sidebar_visible: bool,
    sidebar_panel: String,
    accent: String,
    zoom_pct: i32,
    is_private: bool,
    active_count: usize,
    sleeping_count: usize,
    status: String,
    popup_kind: String,
    popup_group_id: Option<u64>,
    suggestions: Vec<Suggestion>,
}

struct Tab {
    id: u64,
    url: String,
    title: String,
    favicon: String,
    pinned: bool,
    loading: bool,
    suspended: bool,
    group_id: Option<u64>,
    last_active: Instant,
    webview: Option<WebView>, // None == Sleeping Tab
}

impl Tab {
    fn is_sleeping(&self) -> bool {
        self.webview.is_none()
    }
}

struct BrowserState {
    tabs: Vec<Tab>,
    groups: Vec<TabGroup>,
    active_id: u64,
    next_id: u64,
    next_group_id: u64,
    sidebar_visible: bool,
    sidebar_panel: String,
    accent: String,
    zoom_pct: i32,
    is_private: bool,
    auto_sleep_enabled: bool,
    sleep_timeout_secs: u64,
    ai_panel_open: bool,
    ai_suspended: bool,
    ai_webview: Option<WebView>,
    page_fullscreen: bool,
    pre_fullscreen_window_fs: bool,
    status: String,
    popup_kind: String, // "" | "menu" | "group" | "extensions" | "suggestions"
    popup_group_id: Option<u64>,
    suggest_seq: Arc<AtomicU64>,
    local_suggestions: Vec<Suggestion>,
    suggestions: Vec<Suggestion>,
}

impl BrowserState {
    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == self.active_id)
    }

    fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == self.active_id)
    }

    fn sidebar_width(&self) -> f64 {
        if !self.sidebar_visible {
            0.0
        } else if self.sidebar_panel.is_empty() {
            SIDEBAR_RAIL_W
        } else {
            SIDEBAR_PANEL_W
        }
    }
}

fn accent_hex(name: &str) -> &'static str {
    match name {
        "cyan" => "#00E5FF",
        "violet" => "#A855F7",
        "lime" => "#84CC16",
        "amber" => "#F59E0B",
        _ => "#FA1E4E",
    }
}

fn render_newtab_html(bookmarks: &[Bookmark], accent: &str, is_private: bool) -> String {
    let cards = if bookmarks.is_empty() {
        r#"<div class="empty">No bookmarks yet. Click the star in the address bar or open Bookmarks in the left rail to import from Brave.</div>"#
            .to_string()
    } else {
        bookmarks
            .iter()
            .take(18)
            .map(|b| {
                let url = escape_html(&b.url);
                let title_raw = if b.title.is_empty() { &b.url } else { &b.title };
                let title = escape_html(title_raw);
                let host = extract_host(&b.url).unwrap_or_default();
                let initial = host
                    .trim_start_matches("www.")
                    .chars()
                    .next()
                    .or_else(|| title_raw.chars().next())
                    .unwrap_or('B')
                    .to_ascii_uppercase();
                let origin = url::Url::parse(&b.url)
                    .ok()
                    .map(|u| u.origin().ascii_serialization())
                    .filter(|o| o != "null");
                match origin {
                    Some(orig) => {
                        let orig_esc = escape_html(&orig);
                        format!(
                            r#"<a class="tile" href="{url}" title="{url}"><span class="tile-icon"><span class="tile-letter">{initial}</span><img src="{orig_esc}/favicon.ico" alt="" width="28" height="28" onerror="this.remove()"></span><span class="tile-name">{title}</span></a>"#
                        )
                    }
                    None => format!(
                        r#"<a class="tile" href="{url}" title="{url}"><span class="tile-icon"><span class="tile-letter">{initial}</span></span><span class="tile-name">{title}</span></a>"#
                    ),
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let badge = if is_private { "Private Window" } else { "Speed Dial" };
    NEWTAB_HTML
        .replace("{{BOOKMARKS}}", &cards)
        .replace("{{ACCENT}}", accent_hex(accent))
        .replace("{{BADGE}}", badge)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Escapes characters that could break out of an inline HTML `<script>` block.
fn escape_json_for_script(json: &str) -> String {
    json.replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

/// Generates an unguessable per-tab token seeded by OS entropy via std's RandomState.
fn generate_ipc_token(tab_id: u64) -> String {
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u64(tab_id);
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(tab_id ^ 0x9e37_79b9_7f4a_7c15);
    format!("{:016x}{:016x}", h1.finish(), h2.finish())
}

/// Top Chrome Bar spans full window width at y = 0..CHROME_HEIGHT. Never overlaps Sidebar or Tab.
fn chrome_rect(window: &Window) -> Rect {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    Rect {
        position: WryPos::new(0.0, 0.0).into(),
        size: WrySize::new(size.width.max(1.0), CHROME_HEIGHT).into(),
    }
}

/// Left Sidebar sits strictly below Chrome Bar at y = CHROME_HEIGHT..win_h. Never overlaps Chrome or Tab.
fn sidebar_rect(window: &Window, state: &BrowserState) -> Rect {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    Rect {
        position: WryPos::new(0.0, CHROME_HEIGHT).into(),
        size: WrySize::new(
            state.sidebar_width().max(1.0),
            (size.height - CHROME_HEIGHT).max(1.0),
        )
        .into(),
    }
}

fn internal_to_http(url: &str) -> String {
    match url {
        NEWTAB_URL => "http://bravo.localhost/newtab".to_string(),
        DOWNLOADS_URL => "http://bravo.localhost/downloads".to_string(),
        EXTENSIONS_URL => "http://bravo.localhost/extensions".to_string(),
        other => other.to_string(),
    }
}

fn http_to_internal(url: &str) -> String {
    if url.starts_with("http://bravo.localhost/newtab") {
        NEWTAB_URL.to_string()
    } else if url.starts_with("http://bravo.localhost/downloads") {
        DOWNLOADS_URL.to_string()
    } else if url.starts_with("http://bravo.localhost/extensions") {
        EXTENSIONS_URL.to_string()
    } else {
        url.to_string()
    }
}

fn ai_panel_width(window: &Window) -> f64 {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    AI_PANEL_W.min((size.width * 0.45).max(260.0))
}

/// Active Tab sits strictly between Sidebar (left) and optional AI Panel (right), below Chrome Bar.
fn tab_rect(window: &Window, state: &BrowserState) -> Rect {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    let left = state.sidebar_width();
    let right_panel = if state.ai_panel_open {
        ai_panel_width(window)
    } else {
        0.0
    };
    Rect {
        position: WryPos::new(left, CHROME_HEIGHT).into(),
        size: WrySize::new(
            (size.width - left - right_panel).max(1.0),
            (size.height - CHROME_HEIGHT).max(1.0),
        )
        .into(),
    }
}

/// Right-side AI Assistant Side Panel (Ask Gemini), docked cleanly on the right edge.
fn ai_panel_rect(window: &Window) -> Rect {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    let w = ai_panel_width(window);
    Rect {
        position: WryPos::new((size.width - w).max(0.0), CHROME_HEIGHT).into(),
        size: WrySize::new(w, (size.height - CHROME_HEIGHT).max(1.0)).into(),
    }
}

/// Exact-sized floating Popup rect (Menu, Group Manager, Extensions, or URL Autocomplete) raised to HWND_TOP.
fn popup_rect(window: &Window, state: &BrowserState) -> Rect {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    match state.popup_kind.as_str() {
        "menu" => {
            let w = 310.0_f64.min(size.width - 16.0).max(220.0);
            let h = 520.0_f64.min(size.height - 96.0).max(220.0);
            let x = (size.width - w - 10.0).max(8.0);
            Rect {
                position: WryPos::new(x, 86.0).into(),
                size: WrySize::new(w, h).into(),
            }
        }
        "extensions" => {
            let w = 310.0_f64.min(size.width - 16.0).max(220.0);
            let h = 264.0_f64.min(size.height - 96.0).max(180.0);
            let x = (size.width - w - 92.0).max(8.0);
            Rect {
                position: WryPos::new(x, 86.0).into(),
                size: WrySize::new(w, h).into(),
            }
        }
        "group" => {
            let w = 336.0_f64.min(size.width - 24.0).max(240.0);
            let h = 360.0_f64.min(size.height - 60.0).max(220.0);
            let x = (size.width - w - 16.0).max(12.0);
            Rect {
                position: WryPos::new(x, 42.0).into(),
                size: WrySize::new(w, h).into(),
            }
        }
        "suggestions" => {
            let w = (size.width - 280.0).clamp(360.0, 740.0);
            let rows = state.suggestions.len().clamp(1, 8) as f64;
            let h = (rows * 40.0 + 12.0).min(size.height - 100.0);
            Rect {
                position: WryPos::new(124.0, 82.0).into(),
                size: WrySize::new(w, h).into(),
            }
        }
        _ => Rect {
            position: WryPos::new(0.0, 0.0).into(),
            size: WrySize::new(1.0, 1.0).into(),
        },
    }
}

fn full_window_rect(window: &Window) -> Rect {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    Rect {
        position: WryPos::new(0.0, 0.0).into(),
        size: WrySize::new(size.width.max(1.0), size.height.max(1.0)).into(),
    }
}

fn exit_page_fullscreen(window: &Window, state: &mut BrowserState) {
    if !state.page_fullscreen {
        return;
    }
    state.page_fullscreen = false;
    if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
        let _ = wv.evaluate_script(
            "if (document.fullscreenElement && document.exitFullscreen) { document.exitFullscreen().catch(() => {}); }",
        );
    }
    if !state.pre_fullscreen_window_fs {
        window.set_fullscreen(None);
    }
}

fn sync_layout(
    window: &Window,
    chrome: &WebView,
    sidebar: &WebView,
    popup: &WebView,
    state: &mut BrowserState,
) {
    let page_fs = state.page_fullscreen;
    let _ = chrome.set_visible(!page_fs);
    if !page_fs {
        let _ = chrome.set_bounds(chrome_rect(window));
    }
    let show_sidebar = !page_fs && state.sidebar_visible;
    let _ = sidebar.set_visible(show_sidebar);
    if show_sidebar {
        let _ = sidebar.set_bounds(sidebar_rect(window, state));
    }

    let rect = if page_fs {
        full_window_rect(window)
    } else {
        tab_rect(window, state)
    };
    let active_id = state.active_id;
    let zoom = (state.zoom_pct as f64) / 100.0;
    for tab in &mut state.tabs {
        if let Some(wv) = &tab.webview {
            let is_active = tab.id == active_id;
            let _ = wv.set_visible(is_active);
            if is_active {
                if tab.suspended {
                    webview2_hooks::resume_webview(wv);
                    webview2_hooks::set_low_memory_mode(wv, false);
                    tab.suspended = false;
                }
                let _ = wv.set_bounds(rect);
                webview2_hooks::set_zoom_factor(wv, zoom);
            } else if !tab.suspended
                && !tab.pinned
                && !tab.loading
                && !webview2_hooks::is_playing_audio(wv)
            {
                webview2_hooks::set_low_memory_mode(wv, true);
                webview2_hooks::suspend_webview(wv);
                tab.suspended = true;
            }
        }
    }

    if let Some(ai_wv) = &state.ai_webview {
        let show_ai = !page_fs && state.ai_panel_open;
        let _ = ai_wv.set_visible(show_ai);
        if show_ai {
            if state.ai_suspended {
                webview2_hooks::resume_webview(ai_wv);
                webview2_hooks::set_low_memory_mode(ai_wv, false);
                state.ai_suspended = false;
            }
            let _ = ai_wv.set_bounds(ai_panel_rect(window));
        } else if !state.ai_suspended {
            webview2_hooks::set_low_memory_mode(ai_wv, true);
            webview2_hooks::suspend_webview(ai_wv);
            state.ai_suspended = true;
        }
    }

    let popup_open = !page_fs && !state.popup_kind.is_empty();
    let _ = popup.set_visible(popup_open);
    if popup_open {
        let _ = popup.set_bounds(popup_rect(window, state));
        webview2_hooks::bring_to_top(popup);
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_tab_webview(
    window: &Window,
    web_context: &mut WebContext,
    tab_id: u64,
    url: &str,
    rect: Rect,
    zoom_pct: i32,
    shield: Arc<Shield>,
    profile: Arc<Mutex<Profile>>,
    proxy: EventLoopProxy<UserEvent>,
) -> Result<WebView, String> {
    let proxy_title = proxy.clone();
    let proxy_nav = proxy.clone();
    let proxy_ipc = proxy.clone();
    let shield_nav = shield.clone();
    let shield_ipc = shield.clone();
    let ipc_token = generate_ipc_token(tab_id);
    let init_script = page_scripts::build_tab_init_script(shield.is_enabled(), &ipc_token);

    let shield_proto = shield.clone();
    let builder = WebViewBuilder::with_web_context(web_context)
        .with_additional_browser_args(webview2_hooks::BRAVO_WEBVIEW_ARGS)
        .with_bounds(rect)
        .with_initialization_script(&init_script)
        .with_custom_protocol("bravo".into(), move |_wv_id, req| {
            let path = req.uri().path();
            if path == "/logo.png" {
                return wry::http::Response::builder()
                    .header("Content-Type", "image/png")
                    .body(std::borrow::Cow::Borrowed(BRAVO_LOGO_PNG))
                    .unwrap();
            }
            let html = if path == "/downloads" {
                let (downloads, accent) = profile
                    .lock()
                    .map(|p| (p.list_downloads(120), p.accent_color()))
                    .unwrap_or_else(|_| (Vec::new(), "crimson".to_string()));
                let json = serde_json::to_string(&downloads).unwrap_or_else(|_| "[]".to_string());
                DOWNLOADS_HTML
                    .replace("{{DOWNLOADS_JSON}}", &escape_json_for_script(&json))
                    .replace("{{ACCENT}}", accent_hex(&accent))
            } else if path == "/extensions" {
                let (accent, auto_sleep, sleep_mins) = profile
                    .lock()
                    .map(|p| {
                        (
                            p.accent_color(),
                            p.auto_sleep_enabled(),
                            (p.sleep_timeout_secs() / 60).max(1),
                        )
                    })
                    .unwrap_or_else(|_| ("crimson".to_string(), true, 5));
                EXTENSIONS_HTML
                    .replace("{{ACCENT}}", accent_hex(&accent))
                    .replace(
                        "{{SHIELD_ENABLED}}",
                        if shield_proto.is_enabled() { "true" } else { "false" },
                    )
                    .replace(
                        "{{AUTO_SLEEP_ENABLED}}",
                        if auto_sleep { "true" } else { "false" },
                    )
                    .replace("{{SLEEP_MINUTES}}", &sleep_mins.to_string())
            } else {
                let (bms, accent, is_private) = profile
                    .lock()
                    .map(|p| (p.list_bookmarks(24), p.accent_color(), p.is_private))
                    .unwrap_or_else(|_| (Vec::new(), "crimson".to_string(), false));
                render_newtab_html(&bms, &accent, is_private)
            };
            wry::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .body(std::borrow::Cow::Owned(html.into_bytes()))
                .unwrap()
        })
        .with_document_title_changed_handler(move |title| {
            let _ = proxy_title.send_event(UserEvent::TabTitle { id: tab_id, title });
        })
        .with_navigation_handler(move |nav_url| {
            if shield_nav.should_block(&nav_url) {
                let _ = proxy_nav.send_event(UserEvent::ShieldBlocked);
                return false;
            }
            let _ = proxy_nav.send_event(UserEvent::TabUrl {
                id: tab_id,
                url: nav_url,
            });
            true
        })
        .with_ipc_handler(move |req| {
            let body = req.body();
            if let Some(rest) = body.strip_prefix("shortcut:") {
                if let Some((tok, action)) = rest.split_once(':') {
                    if tok == ipc_token {
                        let _ = proxy_ipc.send_event(UserEvent::TabShortcut(action.to_string()));
                    }
                }
            } else if body == "shield:yt_blocked" {
                shield_ipc.record_blocked();
                let _ = proxy_ipc.send_event(UserEvent::ShieldBlocked);
            } else if let Some(icon) = body.strip_prefix("favicon:") {
                if (icon.starts_with("https://")
                    || icon.starts_with("http://")
                    || icon.starts_with("data:image/"))
                    && icon.len() <= 65536
                {
                    let _ = proxy_ipc.send_event(UserEvent::TabFavicon {
                        id: tab_id,
                        url: icon.to_string(),
                    });
                }
            } else if let Some(action) = body.strip_prefix("internal:") {
                let _ = proxy_ipc.send_event(UserEvent::InternalAction {
                    tab_id,
                    action: action.to_string(),
                });
            }
        });

    let target_url = internal_to_http(url);
    let builder = builder.with_url(&target_url);

    let webview = builder
        .build_as_child(window)
        .map_err(|e| format!("failed to create tab webview: {e}"))?;
    webview2_hooks::attach_shield_hook(&webview, shield, proxy.clone());
    webview2_hooks::attach_download_hook(&webview, proxy.clone());
    webview2_hooks::attach_new_window_hook(&webview, proxy.clone());
    webview2_hooks::attach_source_changed_hook(&webview, tab_id, proxy.clone());
    webview2_hooks::attach_fullscreen_hook(&webview, tab_id, proxy.clone());
    webview2_hooks::attach_loading_hooks(&webview, tab_id, proxy);
    webview2_hooks::set_zoom_factor(&webview, (zoom_pct as f64) / 100.0);
    Ok(webview)
}

fn sync_extensions_tabs(state: &BrowserState, shield: &Shield) {
    let js = format!(
        "window.__bravoExtensionsSync && window.__bravoExtensionsSync({}, {}, {});",
        if shield.is_enabled() { "true" } else { "false" },
        if state.auto_sleep_enabled { "true" } else { "false" },
        (state.sleep_timeout_secs / 60).max(1)
    );
    for tab in &state.tabs {
        if tab.url == EXTENSIONS_URL {
            if let Some(wv) = &tab.webview {
                let _ = wv.evaluate_script(&js);
            }
        }
    }
}

fn push_shield_count_only(chrome: &WebView, sidebar: &WebView, shield: &Shield) {
    let count = shield.blocked_count();
    let enabled = shield.is_enabled();
    let js = format!(
        "window.__bravoShieldCount && window.__bravoShieldCount({count}, {});",
        if enabled { "true" } else { "false" }
    );
    let _ = chrome.evaluate_script(&js);
    let _ = sidebar.evaluate_script(&js);
}

fn push_ui_state(
    chrome: &WebView,
    sidebar: &WebView,
    popup: &WebView,
    state: &BrowserState,
    profile: &Arc<Mutex<Profile>>,
    shield: &Shield,
) {
    let active_url = state
        .active_tab()
        .map(|t| t.url.clone())
        .unwrap_or_else(|| NEWTAB_URL.to_string());

    let active_host = extract_host(&active_url);
    let (bookmarked, has_saved_login, bookmarks, history) = profile
        .lock()
        .map(|p| {
            let has_login = active_host
                .as_deref()
                .map(|h| p.has_credential_for_host(h))
                .unwrap_or(false);
            (
                p.is_bookmarked(&active_url),
                has_login,
                p.list_bookmarks(40),
                p.list_history(40),
            )
        })
        .unwrap_or((false, false, Vec::new(), Vec::new()));

    let sleeping_count = state.tabs.iter().filter(|t| t.is_sleeping()).count();
    let active_count = state.tabs.len().saturating_sub(sleeping_count);
    let active_loading = state.active_tab().map(|t| t.loading).unwrap_or(false);
    let ram_mb = if state.sidebar_visible && state.sidebar_panel == "gx" {
        webview2_hooks::measure_bravo_ram_mb()
    } else {
        0
    };

    let ui = UiState {
        tabs: state
            .tabs
            .iter()
            .map(|t| UiTab {
                id: t.id,
                title: t.title.clone(),
                url: t.url.clone(),
                favicon: t.favicon.clone(),
                active: t.id == state.active_id,
                sleeping: t.is_sleeping(),
                pinned: t.pinned,
                group_id: t.group_id,
            })
            .collect(),
        groups: state.groups.clone(),
        active_url,
        bookmarked,
        has_saved_login,
        shield_enabled: shield.is_enabled(),
        auto_sleep_enabled: state.auto_sleep_enabled,
        sleep_timeout_secs: state.sleep_timeout_secs,
        ai_panel_open: state.ai_panel_open,
        active_loading,
        ram_mb,
        blocked_count: shield.blocked_count(),
        bookmarks,
        history,
        sidebar_visible: state.sidebar_visible,
        sidebar_panel: state.sidebar_panel.clone(),
        accent: state.accent.clone(),
        zoom_pct: state.zoom_pct,
        is_private: state.is_private,
        active_count,
        sleeping_count,
        status: state.status.clone(),
        popup_kind: state.popup_kind.clone(),
        popup_group_id: state.popup_group_id,
        suggestions: state.suggestions.clone(),
    };

    if let Ok(json) = serde_json::to_string(&ui) {
        let js = format!("window.__bravoRender && window.__bravoRender({json});");
        let _ = chrome.evaluate_script(&js);
        if state.sidebar_visible {
            let _ = sidebar.evaluate_script(&js);
        }
        let _ = popup.evaluate_script(&js);
    }
}

fn spawn_bravo_process(private: bool) {
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = std::process::Command::new(exe);
        if private {
            cmd.arg("--private");
        }
        let _ = cmd.spawn();
    }
}

fn main() {
    webview2_hooks::cleanup_stale_private_dirs();
    let is_private = std::env::args().any(|a| a == "--private");
    let profile = if is_private {
        Profile::open_private().expect("failed to open private Bravo Profile")
    } else {
        Profile::open_default().expect("failed to open Bravo Profile")
    };

    let mut initial_status = if is_private {
        "Private window active".to_string()
    } else {
        String::new()
    };

    if !is_private && !profile.has_imported_brave() {
        match brave_import::import_from_brave(&profile) {
            Ok(summary) => {
                initial_status = format!(
                    "Imported {} bookmarks & {} history from Brave",
                    summary.bookmarks, summary.history
                );
            }
            Err(_) => profile.mark_brave_imported(),
        }
    }

    let shield = Arc::new(Shield::new(profile.shield_enabled()));
    let webview_data_dir = profile.webview_data_dir.clone();
    let sidebar_visible = profile.sidebar_visible();
    let auto_sleep_enabled = profile.auto_sleep_enabled();
    let sleep_timeout_secs = profile.sleep_timeout_secs();
    let accent = profile.accent_color();
    let restored_session = if is_private {
        Vec::new()
    } else {
        profile.load_session()
    };
    let restored_groups = if is_private {
        Vec::new()
    } else {
        profile.load_groups()
    };
    let profile = Arc::new(Mutex::new(profile));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let timer_proxy = proxy.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(SLEEP_TICK_SECS));
        if timer_proxy.send_event(UserEvent::SleepTick).is_err() {
            break;
        }
    });

    let title = if is_private {
        "Bravo (Private)"
    } else {
        "Bravo"
    };
    let window_icon = Icon::from_rgba(BRAVO_ICON_RGBA.to_vec(), 64, 64).ok();
    let window = WindowBuilder::new()
        .with_title(title)
        .with_window_icon(window_icon)
        .with_inner_size(LogicalSize::new(1360.0, 860.0))
        .with_position(LogicalPosition::new(50.0, 28.0))
        .build(&event_loop)
        .expect("failed to create Bravo window");

    let mut web_context = WebContext::new(Some(webview_data_dir.clone()));

    let next_group_id = restored_groups
        .iter()
        .map(|g| g.id)
        .max()
        .unwrap_or(0)
        + 1;

    let mut state = BrowserState {
        tabs: Vec::new(),
        groups: restored_groups,
        active_id: 1,
        next_id: 1,
        next_group_id,
        sidebar_visible,
        sidebar_panel: String::new(),
        accent,
        zoom_pct: 100,
        is_private,
        auto_sleep_enabled,
        sleep_timeout_secs,
        ai_panel_open: false,
        ai_suspended: false,
        ai_webview: None,
        page_fullscreen: false,
        pre_fullscreen_window_fs: false,
        status: initial_status,
        popup_kind: String::new(),
        popup_group_id: None,
        suggest_seq: Arc::new(AtomicU64::new(0)),
        local_suggestions: Vec::new(),
        suggestions: Vec::new(),
    };

    // BRAVO_WEBVIEW_ARGS sets --autoplay-policy=no-user-gesture-required + --process-per-site.
    let chrome_html = CHROME_HTML.replace(
        "{{LOGO_DATA_URI}}",
        &format!("data:image/png;base64,{}", BRAVO_LOGO_B64.trim()),
    );
    let chrome_proxy = proxy.clone();
    let chrome = WebViewBuilder::with_web_context(&mut web_context)
        .with_additional_browser_args(webview2_hooks::BRAVO_WEBVIEW_ARGS)
        .with_bounds(chrome_rect(&window))
        .with_html(&chrome_html)
        .with_ipc_handler(move |req| {
            if let Ok(cmd) = serde_json::from_str::<ChromeCmd>(req.body()) {
                let _ = chrome_proxy.send_event(UserEvent::ChromeCmd(cmd));
            }
        })
        .build_as_child(&window)
        .expect("failed to create Chrome Bar webview");
    webview2_hooks::set_low_memory_mode(&chrome, true);

    let sidebar_proxy = proxy.clone();
    let sidebar = WebViewBuilder::with_web_context(&mut web_context)
        .with_additional_browser_args(webview2_hooks::BRAVO_WEBVIEW_ARGS)
        .with_bounds(sidebar_rect(&window, &state))
        .with_html(SIDEBAR_HTML)
        .with_ipc_handler(move |req| {
            if let Ok(cmd) = serde_json::from_str::<ChromeCmd>(req.body()) {
                let _ = sidebar_proxy.send_event(UserEvent::ChromeCmd(cmd));
            }
        })
        .build_as_child(&window)
        .expect("failed to create Sidebar Rail webview");
    webview2_hooks::set_low_memory_mode(&sidebar, true);

    let popup_proxy = proxy.clone();
    let popup = WebViewBuilder::with_web_context(&mut web_context)
        .with_additional_browser_args(webview2_hooks::BRAVO_WEBVIEW_ARGS)
        .with_visible(false)
        .with_bounds(popup_rect(&window, &state))
        .with_html(POPUP_HTML)
        .with_ipc_handler(move |req| {
            if let Ok(cmd) = serde_json::from_str::<ChromeCmd>(req.body()) {
                let _ = popup_proxy.send_event(UserEvent::ChromeCmd(cmd));
            }
        })
        .build_as_child(&window)
        .expect("failed to create Popup webview");
    webview2_hooks::set_low_memory_mode(&popup, true);

    let init_tab_rect = tab_rect(&window, &state);
    if restored_session.is_empty() {
        let id = state.next_id;
        state.next_id += 1;
        state.active_id = id;
        let wv = spawn_tab_webview(
            &window,
            &mut web_context,
            id,
            NEWTAB_URL,
            init_tab_rect,
            state.zoom_pct,
            shield.clone(),
            profile.clone(),
            proxy.clone(),
        )
        .ok();
        state.tabs.push(Tab {
            id,
            url: NEWTAB_URL.to_string(),
            title: "New Tab".to_string(),
            favicon: String::new(),
            pinned: false,
            loading: false,
            suspended: false,
            group_id: None,
            last_active: Instant::now(),
            webview: wv,
        });
    } else {
        let mut chosen_active = None;
        for saved in restored_session {
            let id = state.next_id;
            state.next_id += 1;
            if saved.active {
                chosen_active = Some(id);
            }
            state.tabs.push(Tab {
                id,
                url: saved.url,
                title: saved.title,
                favicon: String::new(),
                pinned: saved.pinned,
                loading: false,
                suspended: false,
                group_id: saved.group_id,
                last_active: Instant::now(),
                webview: None,
            });
        }
        state.active_id = chosen_active.unwrap_or(state.tabs[0].id);
        let zoom = state.zoom_pct;
        if let Some(active) = state.active_tab_mut() {
            let url = active.url.clone();
            let id = active.id;
            active.webview = spawn_tab_webview(
                &window,
                &mut web_context,
                id,
                &url,
                init_tab_rect,
                zoom,
                shield.clone(),
                profile.clone(),
                proxy.clone(),
            )
            .ok();
        }
    }

    sync_layout(&window, &chrome, &sidebar, &popup, &mut state);
    let mut ui_views = Some((chrome, sidebar, popup));

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                save_and_cleanup(&mut state, &profile, &webview_data_dir, &mut ui_views);
                *control_flow = ControlFlow::Exit;
                return;
            }

            Event::UserEvent(UserEvent::ExitRequested) => {
                save_and_cleanup(&mut state, &profile, &webview_data_dir, &mut ui_views);
                *control_flow = ControlFlow::Exit;
                return;
            }

            _ => {}
        }

        let Some((chrome, sidebar, popup)) = ui_views.as_ref() else {
            return;
        };

        match event {
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                sync_layout(&window, chrome, sidebar, popup, &mut state);
            }

            Event::UserEvent(user_event) => match user_event {
                UserEvent::ExitRequested => {}

                UserEvent::ShieldBlocked => {
                    push_shield_count_only(chrome, sidebar, &shield);
                }

                UserEvent::TabTitle { id, title } => {
                    if let Some(tab) = state.tabs.iter_mut().find(|t| t.id == id) {
                        tab.title = if title.is_empty() {
                            tab.url.clone()
                        } else {
                            title.clone()
                        };
                        if let Ok(p) = profile.lock() {
                            p.record_visit(&tab.url, &tab.title);
                        }
                    }
                    push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                }

                UserEvent::TabUrl { id, url } => {
                    let display_url = http_to_internal(&url);
                    let mut changed = false;
                    if let Some(tab) = state.tabs.iter_mut().find(|t| t.id == id) {
                        if tab.url != display_url {
                            if extract_host(&tab.url) != extract_host(&display_url) {
                                tab.favicon.clear();
                            }
                            tab.url = display_url;
                            changed = true;
                        }
                        if changed {
                            if let Ok(p) = profile.lock() {
                                p.record_visit(&tab.url, &tab.title);
                            }
                        }
                    }
                    if changed {
                        push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                    }
                }

                UserEvent::TabFavicon { id, url } => {
                    let mut changed = false;
                    if let Some(tab) = state.tabs.iter_mut().find(|t| t.id == id) {
                        if tab.favicon != url {
                            tab.favicon = url;
                            changed = true;
                        }
                    }
                    if changed {
                        push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                    }
                }

                UserEvent::TabLoading { id, loading } => {
                    let active_id = state.active_id;
                    if let Some(tab) = state.tabs.iter_mut().find(|t| t.id == id) {
                        tab.loading = loading;
                        if !loading && id != active_id && !tab.pinned && !tab.suspended {
                            if let Some(wv) = &tab.webview {
                                if !webview2_hooks::is_playing_audio(wv) {
                                    webview2_hooks::set_low_memory_mode(wv, true);
                                    webview2_hooks::suspend_webview(wv);
                                    tab.suspended = true;
                                }
                            }
                        }
                    }
                    if id == active_id {
                        let _ = chrome.evaluate_script(&format!(
                            "window.__bravoLoading && window.__bravoLoading({});",
                            if loading { "true" } else { "false" }
                        ));
                    }
                }

                UserEvent::PageFullscreen { id, fullscreen } => {
                    if fullscreen {
                        if id == state.active_id {
                            if !state.page_fullscreen {
                                state.pre_fullscreen_window_fs = window.fullscreen().is_some();
                            }
                            state.page_fullscreen = true;
                            state.popup_kind.clear();
                            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                            sync_layout(&window, chrome, sidebar, popup, &mut state);
                            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                                let _ = wv.focus();
                            }
                        }
                    } else if state.page_fullscreen && id == state.active_id {
                        state.page_fullscreen = false;
                        if !state.pre_fullscreen_window_fs {
                            window.set_fullscreen(None);
                        }
                        sync_layout(&window, chrome, sidebar, popup, &mut state);
                    }
                }

                UserEvent::OpenUrlInNewTab(raw_url) => {
                    exit_page_fullscreen(&window, &mut state);
                    let clean_url = strip_tracking_params(&raw_url);
                    if let Some(prev) = state.active_tab_mut() {
                        prev.last_active = Instant::now();
                    }
                    let id = state.next_id;
                    state.next_id += 1;
                    state.active_id = id;
                    let rect = tab_rect(&window, &state);
                    let wv = spawn_tab_webview(
                        &window,
                        &mut web_context,
                        id,
                        &clean_url,
                        rect,
                        state.zoom_pct,
                        shield.clone(),
                        profile.clone(),
                        proxy.clone(),
                    )
                    .ok();
                    let title = extract_host(&clean_url).unwrap_or_else(|| "Loading...".to_string());
                    let is_loading = wv.is_some();
                    state.tabs.push(Tab {
                        id,
                        url: clean_url,
                        title,
                        favicon: String::new(),
                        pinned: false,
                        loading: is_loading,
                        suspended: false,
                        group_id: None,
                        last_active: Instant::now(),
                        webview: wv,
                    });
                    sync_layout(&window, chrome, sidebar, popup, &mut state);
                    push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                }

                UserEvent::WebSuggestions { seq, items } => {
                    if seq == state.suggest_seq.load(Ordering::Relaxed) && !items.is_empty() {
                        let mut merged = state.local_suggestions.clone();
                        for term in items {
                            if merged.len() >= 8 {
                                break;
                            }
                            let url = resolve_input(&term);
                            if !merged.iter().any(|s| s.title.eq_ignore_ascii_case(&term)) {
                                merged.push(Suggestion {
                                    url,
                                    title: term,
                                    kind: "search".to_string(),
                                });
                            }
                        }
                        state.suggestions = merged;
                        if !state.suggestions.is_empty()
                            && (state.popup_kind.is_empty() || state.popup_kind == "suggestions")
                        {
                            state.popup_kind = "suggestions".to_string();
                        }
                        push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                        sync_layout(&window, chrome, sidebar, popup, &mut state);
                    }
                }

                UserEvent::DownloadStarted {
                    filename,
                    url,
                    path,
                    total_bytes,
                } => {
                    if let Ok(p) = profile.lock() {
                        p.record_download(&filename, &url, &path, total_bytes);
                    }
                    state.status = format!("Downloading {filename}");
                    push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                }

                UserEvent::InternalAction { tab_id, action } => {
                    let sender_url = state
                        .tabs
                        .iter()
                        .find(|t| t.id == tab_id)
                        .map(|t| t.url.as_str())
                        .unwrap_or("");
                    if sender_url == DOWNLOADS_URL {
                        if action == "clear_downloads" {
                            if let Ok(p) = profile.lock() {
                                let _ = p.clear_downloads();
                            }
                            state.status = "Cleared download history".to_string();
                            push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                        } else if let Some(id_str) = action.strip_prefix("reveal:") {
                            if let Ok(dl_id) = id_str.parse::<i64>() {
                                let dl_path = profile
                                    .lock()
                                    .ok()
                                    .and_then(|p| p.get_download_path(dl_id));
                                if let Some(path) = dl_path {
                                    if !path.is_empty() {
                                        let _ = std::process::Command::new("explorer.exe")
                                            .arg(format!("/select,{path}"))
                                            .spawn();
                                    }
                                }
                            }
                        }
                    } else if sender_url == EXTENSIONS_URL {
                        if action == "toggle_shield" {
                            let _ = proxy.send_event(UserEvent::ChromeCmd(ChromeCmd::ToggleShield));
                        } else if action == "toggle_auto_sleep" {
                            let _ =
                                proxy.send_event(UserEvent::ChromeCmd(ChromeCmd::ToggleAutoSleep));
                        }
                    }
                }

                UserEvent::TabShortcut(action) => {
                    let mapped = match action.as_str() {
                        "new_tab" => Some(ChromeCmd::NewTab),
                        "new_window" => Some(ChromeCmd::NewWindow),
                        "new_private_window" => Some(ChromeCmd::NewPrivateWindow),
                        "close_active_tab" => Some(ChromeCmd::CloseActiveTab),
                        "reload" => Some(ChromeCmd::Reload),
                        "next_tab" => Some(ChromeCmd::NextTab),
                        "back" => Some(ChromeCmd::Back),
                        "forward" => Some(ChromeCmd::Forward),
                        "print" => Some(ChromeCmd::PrintPage),
                        "find" => Some(ChromeCmd::FindInPage),
                        "fullscreen" => Some(ChromeCmd::ToggleFullscreen),
                        "downloads" => Some(ChromeCmd::OpenInternal {
                            url: DOWNLOADS_URL.to_string(),
                        }),
                        "history" => Some(ChromeCmd::OpenSidebarPanel {
                            panel: "history".to_string(),
                        }),
                        "clear_data" => Some(ChromeCmd::ClearBrowsingData),
                        "focus_url" => {
                            if state.page_fullscreen {
                                exit_page_fullscreen(&window, &mut state);
                                sync_layout(&window, chrome, sidebar, popup, &mut state);
                            }
                            let _ = chrome.focus();
                            let _ = chrome.evaluate_script(
                                "window.__bravoFocusUrl && window.__bravoFocusUrl();",
                            );
                            None
                        }
                        _ => None,
                    };
                    if let Some(cmd) = mapped {
                        let _ = proxy.send_event(UserEvent::ChromeCmd(cmd));
                    }
                }

                UserEvent::SleepTick => {
                    let mut slept = 0;
                    if state.auto_sleep_enabled {
                        let now = Instant::now();
                        let active_id = state.active_id;
                        let timeout = Duration::from_secs(state.sleep_timeout_secs);
                        for tab in &mut state.tabs {
                            let playing_audio = tab
                                .webview
                                .as_ref()
                                .map(webview2_hooks::is_playing_audio)
                                .unwrap_or(false);
                            if tab.id != active_id
                                && !tab.pinned
                                && !playing_audio
                                && tab.webview.is_some()
                                && now.duration_since(tab.last_active) >= timeout
                            {
                                tab.webview = None;
                                tab.loading = false;
                                tab.suspended = false;
                                slept += 1;
                            }
                        }
                    }
                    if slept > 0 {
                        state.status = format!("Auto-slept {slept} inactive tab(s) to save RAM");
                        push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                    } else if state.sidebar_visible && state.sidebar_panel == "gx" {
                        push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                    }
                }

                UserEvent::ChromeCmd(cmd) => {
                    handle_chrome_cmd(
                        cmd,
                        &window,
                        chrome,
                        sidebar,
                        popup,
                        &mut web_context,
                        &mut state,
                        &profile,
                        &shield,
                        &proxy,
                    );
                }
            },

            _ => {}
        }
    });
}

fn save_and_cleanup(
    state: &mut BrowserState,
    profile: &Arc<Mutex<Profile>>,
    data_dir: &std::path::Path,
    ui_views: &mut Option<(WebView, WebView, WebView)>,
) {
    if state.is_private {
        // Drop all WebViews before removing the temp profile dir so Windows releases file locks.
        state.tabs.clear();
        state.ai_webview = None;
        let _ = ui_views.take();
        for _ in 0..3 {
            if std::fs::remove_dir_all(data_dir).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        return;
    }
    let saved: Vec<SavedTab> = state
        .tabs
        .iter()
        .map(|t| SavedTab {
            url: t.url.clone(),
            title: t.title.clone(),
            pinned: t.pinned,
            active: t.id == state.active_id,
            group_id: t.group_id,
        })
        .collect();
    if let Ok(mut p) = profile.lock() {
        let _ = p.save_session(&saved, &state.groups);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_chrome_cmd(
    cmd: ChromeCmd,
    window: &Window,
    chrome: &WebView,
    sidebar: &WebView,
    popup: &WebView,
    web_context: &mut WebContext,
    state: &mut BrowserState,
    profile: &Arc<Mutex<Profile>>,
    shield: &Arc<Shield>,
    proxy: &EventLoopProxy<UserEvent>,
) {
    match cmd {
        ChromeCmd::Ready => {
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::OpenPopup { kind, group_id } => {
            if state.popup_kind == kind && state.popup_group_id == group_id {
                state.popup_kind.clear();
                state.popup_group_id = None;
            } else {
                state.popup_kind = kind;
                state.popup_group_id = group_id;
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
            sync_layout(window, chrome, sidebar, popup, state);
            if state.popup_kind == "menu"
                || state.popup_kind == "group"
                || state.popup_kind == "extensions"
            {
                let _ = popup.focus();
            }
        }

        ChromeCmd::ClosePopup { only_kind } => {
            if state.popup_kind.is_empty() {
                return;
            }
            if let Some(target) = only_kind {
                if state.popup_kind != target {
                    return;
                }
            }
            state.popup_kind.clear();
            state.popup_group_id = None;
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::SetSidebar { visible } => {
            state.sidebar_visible = visible;
            if !visible {
                state.sidebar_panel.clear();
            }
            if let Ok(p) = profile.lock() {
                p.set_sidebar_visible(visible);
            }
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::OpenSidebarPanel { panel } => {
            state.popup_kind.clear();
            state.popup_group_id = None;
            if !state.sidebar_visible && !panel.is_empty() {
                state.sidebar_visible = true;
                if let Ok(p) = profile.lock() {
                    p.set_sidebar_visible(true);
                }
            }
            if state.sidebar_panel == panel {
                state.sidebar_panel.clear();
            } else {
                state.sidebar_panel = panel;
            }
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::SetAccent { accent } => {
            state.accent = accent.clone();
            if let Ok(p) = profile.lock() {
                p.set_accent_color(&accent);
            }
            state.status = format!("Theme set to {accent}");
            // Reload active tab if it's Speed Dial so the accent updates live.
            if let Some(tab) = state.active_tab() {
                if tab.url == NEWTAB_URL {
                    if let Some(wv) = &tab.webview {
                        let _ = wv.load_url("http://bravo.localhost/newtab");
                    }
                }
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::Suggest { query } => {
            let seq = state.suggest_seq.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            let trimmed = query.trim().to_string();
            let local = if trimmed.is_empty() {
                profile
                    .lock()
                    .map(|p| p.recent_suggestions(7))
                    .unwrap_or_default()
            } else {
                profile
                    .lock()
                    .map(|p| p.search_suggestions(&trimmed, 4))
                    .unwrap_or_default()
            };
            state.local_suggestions = local.clone();
            state.suggestions = local;
            if state.suggestions.is_empty() {
                if state.popup_kind == "suggestions" {
                    state.popup_kind.clear();
                }
            } else {
                state.popup_kind = "suggestions".to_string();
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
            sync_layout(window, chrome, sidebar, popup, state);

            if !state.is_private && !trimmed.is_empty() && !trimmed.contains("://") {
                let bg_proxy = proxy.clone();
                let seq_ref = state.suggest_seq.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(120));
                    if seq_ref.load(Ordering::Relaxed) != seq {
                        return;
                    }
                    let web_items = suggest::fetch_web_suggestions(&trimmed, 6);
                    if !web_items.is_empty() && seq_ref.load(Ordering::Relaxed) == seq {
                        let _ = bg_proxy.send_event(UserEvent::WebSuggestions {
                            seq,
                            items: web_items,
                        });
                    }
                });
            }
        }

        ChromeCmd::HighlightSuggestion { index } => {
            let _ = popup.evaluate_script(&format!(
                "window.__bravoHighlightSug && window.__bravoHighlightSug({index});"
            ));
        }

        ChromeCmd::NewWindow => {
            state.popup_kind.clear();
            sync_layout(window, chrome, sidebar, popup, state);
            spawn_bravo_process(false);
        }

        ChromeCmd::NewPrivateWindow => {
            state.popup_kind.clear();
            sync_layout(window, chrome, sidebar, popup, state);
            spawn_bravo_process(true);
        }

        ChromeCmd::NewTab => {
            exit_page_fullscreen(window, state);
            state.popup_kind.clear();
            if let Some(prev) = state.active_tab_mut() {
                prev.last_active = Instant::now();
            }
            let id = state.next_id;
            state.next_id += 1;
            state.active_id = id;
            let rect = tab_rect(window, state);
            let wv = spawn_tab_webview(
                window,
                web_context,
                id,
                NEWTAB_URL,
                rect,
                state.zoom_pct,
                shield.clone(),
                profile.clone(),
                proxy.clone(),
            )
            .ok();
            state.tabs.push(Tab {
                id,
                url: NEWTAB_URL.to_string(),
                title: "New Tab".to_string(),
                favicon: String::new(),
                pinned: false,
                loading: false,
                suspended: false,
                group_id: None,
                last_active: Instant::now(),
                webview: wv,
            });
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
            let _ = chrome.focus();
            let _ = chrome.evaluate_script("window.__bravoFocusUrl && window.__bravoFocusUrl();");
        }

        ChromeCmd::SelectTab { id } => {
            state.popup_kind.clear();
            if state.active_id == id {
                sync_layout(window, chrome, sidebar, popup, state);
                return;
            }
            exit_page_fullscreen(window, state);
            if let Some(prev) = state.active_tab_mut() {
                prev.last_active = Instant::now();
            }
            state.active_id = id;
            let rect = tab_rect(window, state);
            let zoom = state.zoom_pct;
            if let Some(tab) = state.active_tab_mut() {
                tab.last_active = Instant::now();
                if tab.webview.is_none() {
                    let url = tab.url.clone();
                    tab.webview = spawn_tab_webview(
                        window,
                        web_context,
                        id,
                        &url,
                        rect,
                        zoom,
                        shield.clone(),
                        profile.clone(),
                        proxy.clone(),
                    )
                    .ok();
                }
            }
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::CloseActiveTab => {
            let id = state.active_id;
            if let Some(tab) = state.tabs.iter().find(|t| t.id == id) {
                if tab.pinned {
                    return;
                }
            }
            handle_chrome_cmd(
                ChromeCmd::CloseTab { id },
                window,
                chrome,
                sidebar,
                popup,
                web_context,
                state,
                profile,
                shield,
                proxy,
            );
        }

        ChromeCmd::CloseTab { id } => {
            if state.active_id == id {
                exit_page_fullscreen(window, state);
            }
            state.popup_kind.clear();
            if let Some(pos) = state.tabs.iter().position(|t| t.id == id) {
                state.tabs.remove(pos);
                if state.tabs.is_empty() {
                    handle_chrome_cmd(
                        ChromeCmd::NewTab,
                        window,
                        chrome,
                        sidebar,
                        popup,
                        web_context,
                        state,
                        profile,
                        shield,
                        proxy,
                    );
                    return;
                }
                if state.active_id == id {
                    let next_idx = pos.min(state.tabs.len() - 1);
                    let next_id = state.tabs[next_idx].id;
                    state.active_id = 0;
                    handle_chrome_cmd(
                        ChromeCmd::SelectTab { id: next_id },
                        window,
                        chrome,
                        sidebar,
                        popup,
                        web_context,
                        state,
                        profile,
                        shield,
                        proxy,
                    );
                    return;
                }
                sync_layout(window, chrome, sidebar, popup, state);
                push_ui_state(chrome, sidebar, popup, state, profile, shield);
            }
        }

        ChromeCmd::NextTab => {
            if state.tabs.len() > 1 {
                if let Some(pos) = state.tabs.iter().position(|t| t.id == state.active_id) {
                    let next_id = state.tabs[(pos + 1) % state.tabs.len()].id;
                    handle_chrome_cmd(
                        ChromeCmd::SelectTab { id: next_id },
                        window,
                        chrome,
                        sidebar,
                        popup,
                        web_context,
                        state,
                        profile,
                        shield,
                        proxy,
                    );
                }
            }
        }

        ChromeCmd::TogglePin { id } => {
            if let Some(tab) = state.tabs.iter_mut().find(|t| t.id == id) {
                tab.pinned = !tab.pinned;
                state.status = if tab.pinned {
                    "Pinned tab".to_string()
                } else {
                    "Unpinned tab".to_string()
                };
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::SleepInactive => {
            let active_id = state.active_id;
            let mut slept = 0;
            for tab in &mut state.tabs {
                let playing_audio = tab
                    .webview
                    .as_ref()
                    .map(webview2_hooks::is_playing_audio)
                    .unwrap_or(false);
                if tab.id != active_id
                    && !tab.pinned
                    && !playing_audio
                    && tab.webview.is_some()
                {
                    tab.webview = None;
                    tab.loading = false;
                    tab.suspended = false;
                    slept += 1;
                }
            }
            state.status = if slept > 0 {
                format!("Slept {slept} inactive tab(s)")
            } else {
                "No inactive unpinned tabs to sleep".to_string()
            };
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::CreateGroup { name, color, tab_id } => {
            let clean = name.trim();
            if clean.is_empty() {
                return;
            }
            let id = state.next_group_id;
            state.next_group_id += 1;
            state.groups.push(TabGroup {
                id,
                name: clean.to_string(),
                color,
                collapsed: false,
            });
            let target_tab = tab_id.unwrap_or(state.active_id);
            if let Some(tab) = state.tabs.iter_mut().find(|t| t.id == target_tab) {
                tab.group_id = Some(id);
            }
            state.popup_kind.clear();
            state.popup_group_id = None;
            state.status = format!("Created group '{clean}'");
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ToggleGroupCollapse { id } => {
            if let Some(g) = state.groups.iter_mut().find(|g| g.id == id) {
                g.collapsed = !g.collapsed;
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::UpdateGroup { id, name, color } => {
            let clean = name.trim();
            if !clean.is_empty() {
                if let Some(g) = state.groups.iter_mut().find(|g| g.id == id) {
                    g.name = clean.to_string();
                    g.color = color;
                }
                state.popup_kind.clear();
                state.popup_group_id = None;
                state.status = format!("Updated group '{clean}'");
                sync_layout(window, chrome, sidebar, popup, state);
                push_ui_state(chrome, sidebar, popup, state, profile, shield);
            }
        }

        ChromeCmd::AssignTabGroup { tab_id, group_id } => {
            if let Some(tab) = state.tabs.iter_mut().find(|t| t.id == tab_id) {
                tab.group_id = group_id;
            }
            state.popup_kind.clear();
            state.popup_group_id = None;
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::SleepGroup { id } => {
            let active_id = state.active_id;
            let mut slept = 0;
            for tab in &mut state.tabs {
                if tab.group_id == Some(id) && tab.id != active_id && tab.webview.is_some() {
                    tab.webview = None;
                    tab.loading = false;
                    tab.suspended = false;
                    slept += 1;
                }
            }
            state.popup_kind.clear();
            state.popup_group_id = None;
            state.status = format!("Slept {slept} tab(s) in group");
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::DeleteGroup { id } => {
            state.groups.retain(|g| g.id != id);
            for tab in &mut state.tabs {
                if tab.group_id == Some(id) {
                    tab.group_id = None;
                }
            }
            state.popup_kind.clear();
            state.popup_group_id = None;
            state.status = "Deleted tab group".to_string();
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::Navigate { input } => {
            state.popup_kind.clear();
            state.popup_group_id = None;
            state.suggest_seq.fetch_add(1, Ordering::Relaxed);
            let resolved = resolve_input(&input);
            let target_url = internal_to_http(&resolved);
            let rect = tab_rect(window, state);
            let zoom = state.zoom_pct;
            if let Some(tab) = state.active_tab_mut() {
                tab.url = resolved.clone();
                if let Some(wv) = &tab.webview {
                    let _ = wv.load_url(&target_url);
                } else {
                    tab.webview = spawn_tab_webview(
                        window,
                        web_context,
                        tab.id,
                        &resolved,
                        rect,
                        zoom,
                        shield.clone(),
                        profile.clone(),
                        proxy.clone(),
                    )
                    .ok();
                    tab.suspended = false;
                }
            }
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::OpenInternal { url } => {
            exit_page_fullscreen(window, state);
            state.popup_kind.clear();
            state.popup_group_id = None;
            if let Some(existing) = state.tabs.iter().find(|t| t.url == url) {
                let id = existing.id;
                handle_chrome_cmd(
                    ChromeCmd::SelectTab { id },
                    window,
                    chrome,
                    sidebar,
                    popup,
                    web_context,
                    state,
                    profile,
                    shield,
                    proxy,
                );
                return;
            }
            if let Some(prev) = state.active_tab_mut() {
                prev.last_active = Instant::now();
            }
            let id = state.next_id;
            state.next_id += 1;
            state.active_id = id;
            let rect = tab_rect(window, state);
            let title = match url.as_str() {
                DOWNLOADS_URL => "Downloads",
                EXTENSIONS_URL => "Extensions",
                _ => "New Tab",
            };
            let wv = spawn_tab_webview(
                window,
                web_context,
                id,
                &url,
                rect,
                state.zoom_pct,
                shield.clone(),
                profile.clone(),
                proxy.clone(),
            )
            .ok();
            state.tabs.push(Tab {
                id,
                url,
                title: title.to_string(),
                favicon: String::new(),
                pinned: false,
                loading: false,
                suspended: false,
                group_id: None,
                last_active: Instant::now(),
                webview: wv,
            });
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ToggleAutoSleep => {
            state.auto_sleep_enabled = !state.auto_sleep_enabled;
            if let Ok(p) = profile.lock() {
                p.set_auto_sleep_enabled(state.auto_sleep_enabled);
            }
            state.status = if state.auto_sleep_enabled {
                "Auto Tab Sleeper enabled".to_string()
            } else {
                "Auto Tab Sleeper paused".to_string()
            };
            sync_extensions_tabs(state, shield);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::SetSleepTimeout { secs } => {
            let clamped = secs.clamp(60, 3600);
            state.sleep_timeout_secs = clamped;
            if let Ok(p) = profile.lock() {
                p.set_sleep_timeout_secs(clamped);
            }
            state.status = format!("Auto-sleep set to {} min", clamped / 60);
            sync_extensions_tabs(state, shield);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ToggleAiPanel => {
            state.popup_kind.clear();
            state.popup_group_id = None;
            state.ai_panel_open = !state.ai_panel_open;
            if state.ai_panel_open && state.ai_webview.is_none() {
                let rect = ai_panel_rect(window);
                let wv = WebViewBuilder::with_web_context(web_context)
                    .with_additional_browser_args(webview2_hooks::BRAVO_WEBVIEW_ARGS)
                    .with_bounds(rect)
                    .with_url("https://gemini.google.com/")
                    .build_as_child(window)
                    .ok();
                state.ai_webview = wv;
                state.ai_suspended = false;
            }
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::Back => {
            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                let _ = wv.evaluate_script("history.back()");
            }
        }

        ChromeCmd::Forward => {
            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                let _ = wv.evaluate_script("history.forward()");
            }
        }

        ChromeCmd::Reload => {
            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                let _ = wv.evaluate_script("location.reload()");
            }
        }

        ChromeCmd::ToggleBookmark => {
            if let Some(tab) = state.active_tab() {
                if tab.url != NEWTAB_URL {
                    if let Ok(p) = profile.lock() {
                        if p.is_bookmarked(&tab.url) {
                            let _ = p.remove_bookmark(&tab.url);
                            state.status = "Removed bookmark".to_string();
                        } else {
                            let _ = p.upsert_bookmark(&tab.url, &tab.title, "Bravo");
                            state.status = "Bookmarked".to_string();
                        }
                    }
                }
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ToggleShield => {
            let next = !shield.is_enabled();
            shield.set_enabled(next);
            if let Ok(p) = profile.lock() {
                p.set_shield_enabled(next);
            }
            let js = format!(
                "window.__bravoShieldEnabled = {};",
                if next { "true" } else { "false" }
            );
            for tab in &state.tabs {
                if let Some(wv) = &tab.webview {
                    let _ = wv.evaluate_script(&js);
                }
            }
            state.status = if next {
                "Shield enabled (incl. YouTube)".to_string()
            } else {
                "Shield paused".to_string()
            };
            sync_extensions_tabs(state, shield);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ToggleReader => {
            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                let _ = wv.evaluate_script(page_scripts::TOGGLE_READER_MODE_JS);
            }
        }

        ChromeCmd::ImportBrave => {
            if let Ok(p) = profile.lock() {
                state.status = match brave_import::import_from_brave(&p) {
                    Ok(s) => format!("Imported {} bookmarks & {} history", s.bookmarks, s.history),
                    Err(e) => format!("Brave import failed: {e}"),
                };
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ImportLogins => {
            let Some(path) = vault::pick_login_import_file() else {
                return;
            };
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let raw = match std::fs::read_to_string(&path) {
                Ok(s) => s,
                Err(e) => {
                    state.status = format!("Could not read file: {e}");
                    push_ui_state(chrome, sidebar, popup, state, profile, shield);
                    return;
                }
            };
            if ext == "json" {
                match vault::parse_cookies_json(&raw) {
                    Ok(cookies) => match webview2_hooks::import_cookies_into_webview(chrome, &cookies) {
                        Ok(n) => {
                            state.status = format!("Imported {n} cookies from Brave export");
                            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                                let _ = wv.evaluate_script("location.reload()");
                            }
                        }
                        Err(e) => state.status = format!("Cookie import failed: {e}"),
                    },
                    Err(e) => state.status = format!("Invalid cookie JSON: {e}"),
                }
            } else if ext == "csv" {
                match vault::parse_brave_passwords_csv(&raw) {
                    Ok(creds) => {
                        let mut saved = 0;
                        if let Ok(p) = profile.lock() {
                            for c in creds {
                                if let Ok(blob) = vault::encrypt_dpapi(c.password.as_bytes()) {
                                    if p.upsert_credential(&c.host, &c.url, &c.username, &blob).is_ok() {
                                        saved += 1;
                                    }
                                }
                            }
                        }
                        state.status = format!("Imported {saved} logins into Credential Vault");
                    }
                    Err(e) => state.status = format!("Invalid Brave CSV: {e}"),
                }
            } else {
                state.status = "Choose a .json (cookies) or .csv (Brave passwords) file".to_string();
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::FillLogin => {
            let Some(tab) = state.active_tab() else {
                return;
            };
            let Some(host) = extract_host(&tab.url) else {
                return;
            };
            let found = profile
                .lock()
                .ok()
                .and_then(|p| p.find_credential_for_host(&host));
            if let Some((username, blob)) = found {
                match vault::decrypt_dpapi(&blob) {
                    Ok(plain) => {
                        let password = String::from_utf8_lossy(&plain);
                        if let Some(wv) = &tab.webview {
                            let js = page_scripts::build_autofill_script(&username, &password);
                            let _ = wv.evaluate_script(&js);
                            state.status = format!("Filled login for {host}");
                        }
                    }
                    Err(e) => state.status = format!("Vault decrypt failed: {e}"),
                }
            } else {
                state.status = format!("No saved login for {host}");
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ZoomDelta { delta } => {
            state.zoom_pct = (state.zoom_pct + delta).clamp(50, 200);
            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                webview2_hooks::set_zoom_factor(wv, (state.zoom_pct as f64) / 100.0);
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ZoomReset => {
            state.zoom_pct = 100;
            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                webview2_hooks::set_zoom_factor(wv, 1.0);
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ToggleFullscreen => {
            state.popup_kind.clear();
            if state.page_fullscreen {
                exit_page_fullscreen(window, state);
            } else {
                let next = if window.fullscreen().is_some() {
                    None
                } else {
                    Some(Fullscreen::Borderless(None))
                };
                window.set_fullscreen(next);
            }
            sync_layout(window, chrome, sidebar, popup, state);
        }

        ChromeCmd::PrintPage => {
            state.popup_kind.clear();
            sync_layout(window, chrome, sidebar, popup, state);
            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                let _ = wv.evaluate_script("window.print()");
            }
        }

        ChromeCmd::FindInPage => {
            state.popup_kind.clear();
            sync_layout(window, chrome, sidebar, popup, state);
            if let Some(wv) = state.active_tab().and_then(|t| t.webview.as_ref()) {
                let _ = wv.evaluate_script(page_scripts::OPEN_FIND_BAR_JS);
            }
        }

        ChromeCmd::ClearBrowsingData => {
            state.popup_kind.clear();
            let hist_ok = profile
                .lock()
                .map(|p| p.clear_history().is_ok())
                .unwrap_or(false);
            let cookie_ok = webview2_hooks::clear_all_cookies(chrome).is_ok();
            state.status = if hist_ok && cookie_ok {
                "Cleared Bravo history & cookies".to_string()
            } else {
                "Cleared local browsing data".to_string()
            };
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ExitApp => {
            let _ = proxy.send_event(UserEvent::ExitRequested);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_script_breakout_in_json() {
        let raw = r#"[{"url":"https://x.test/</script><img src=x onerror=alert(1)>"}]"#;
        let safe = escape_json_for_script(raw);
        assert!(!safe.contains("</script>"));
        assert!(!safe.contains('<'));
        assert!(!safe.contains('>'));
    }

    #[test]
    fn maps_internal_urls_roundtrip() {
        for url in [NEWTAB_URL, DOWNLOADS_URL, EXTENSIONS_URL] {
            assert_eq!(http_to_internal(&internal_to_http(url)), url);
        }
        assert_eq!(
            http_to_internal("https://example.com/test"),
            "https://example.com/test"
        );
    }
}
