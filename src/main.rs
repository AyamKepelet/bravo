#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod brave_import;
mod layout;
mod page_scripts;
mod profile;
mod shield;
mod suggest;
mod url_util;
mod vault;
mod webview2_hooks;

use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::{Fullscreen, Icon, Window, WindowBuilder};
use wry::dpi::{LogicalPosition as WryPos, LogicalSize as WrySize};
use wry::{Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

use crate::layout::{
    compute_shell_rects, resolve_accent_hex, BoxRect, LayoutConfig, LayoutPatch, PinnedApp,
    ShellRects, Space,
};
use crate::profile::{Bookmark, HistoryEntry, Profile, SavedTab, Suggestion, TabGroup};
use crate::shield::Shield;
use crate::url_util::{
    extract_host, resolve_input, strip_tracking_params, DOWNLOADS_URL, EXTENSIONS_URL, NEWTAB_URL,
};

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
    ApplyTemplate { template: String },
    UpdateLayout { patch: LayoutPatch },
    ReorderToolbar { order: Vec<String> },
    ToggleToolbarControl { control: String },
    SetToolbarEditMode { editing: bool },
    ResetLayout,
    OpenLayoutBuilder,
    SwitchSpace { id: u64 },
    CreateSpace { name: String, icon: String, color: String },
    UpdateSpace { id: u64, name: String, icon: String, color: String },
    DeleteSpace { id: u64 },
    OpenPinnedApp { id: u64 },
    AddPinnedApp { name: String, url: String },
    RemovePinnedApp { id: u64 },
    ReloadPinnedApp { id: u64 },
    ZoomDelta { delta: i32 },
    ZoomReset,
    ToggleFullscreen,
    PrintPage,
    FindInPage,
    ClearBrowsingData,
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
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
    spaces: Vec<Space>,
    active_space_id: u64,
    pinned_apps: Vec<PinnedApp>,
    active_app_id: Option<u64>,
    layout: LayoutConfig,
    accent_hex: String,
    toolbar_edit_mode: bool,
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
    is_maximized: bool,
    active_count: usize,
    sleeping_count: usize,
    status: String,
    popup_kind: String,
    popup_group_id: Option<u64>,
    suggestions: Vec<Suggestion>,
}

struct Tab {
    id: u64,
    space_id: u64,
    app_id: Option<u64>,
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

struct SpaceContexts {
    base_dir: PathBuf,
    is_private: bool,
    map: HashMap<u64, WebContext>,
}

impl SpaceContexts {
    fn new(base_dir: PathBuf, is_private: bool) -> Self {
        let mut map = HashMap::new();
        map.insert(1, WebContext::new(Some(base_dir.clone())));
        Self {
            base_dir,
            is_private,
            map,
        }
    }

    fn dir_for_space(&self, space_id: u64) -> PathBuf {
        if space_id <= 1 {
            self.base_dir.clone()
        } else if self.is_private {
            self.base_dir.join(format!("space_{space_id}"))
        } else {
            self.base_dir
                .parent()
                .unwrap_or(&self.base_dir)
                .join("spaces")
                .join(format!("space_{space_id}"))
                .join("webview2")
        }
    }

    fn get_mut(&mut self, space_id: u64) -> &mut WebContext {
        let key = space_id.max(1);
        let dir = self.dir_for_space(key);
        self.map.entry(key).or_insert_with(|| {
            let _ = std::fs::create_dir_all(&dir);
            WebContext::new(Some(dir))
        })
    }

    fn remove_space(&mut self, space_id: u64) {
        if space_id <= 1 {
            return;
        }
        self.map.remove(&space_id);
        let dir = self.dir_for_space(space_id);
        if self.is_private {
            let _ = std::fs::remove_dir_all(dir);
        } else if let Some(parent) = dir.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
}

struct BrowserState {
    tabs: Vec<Tab>,
    groups: Vec<TabGroup>,
    spaces: Vec<Space>,
    active_space_id: u64,
    next_space_id: u64,
    last_tab_by_space: HashMap<u64, u64>,
    pinned_apps: Vec<PinnedApp>,
    layout: LayoutConfig,
    toolbar_edit_mode: bool,
    active_id: u64,
    next_id: u64,
    next_group_id: u64,
    sidebar_panel: String,
    zoom_pct: i32,
    is_private: bool,
    window_maximized: bool,
    auto_sleep_enabled: bool,
    sleep_timeout_secs: u64,
    ai_panel_open: bool,
    ai_suspended: bool,
    ai_webview: Option<WebView>,
    page_fullscreen: bool,
    pre_fullscreen_window_fs: bool,
    status: String,
    popup_kind: String, // "" | "menu" | "group" | "extensions" | "suggestions" | "builder"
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

    fn sidebar_visible(&self) -> bool {
        self.layout.sidebar_visible()
    }
}

fn render_newtab_html(bookmarks: &[Bookmark], cfg: &LayoutConfig, is_private: bool) -> String {
    let cards = if bookmarks.is_empty() {
        r#"<div class="empty">No bookmarks yet. Click the star in the address bar or open Bookmarks in the sidebar to import from Brave.</div>"#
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
        .replace("{{ACCENT}}", &resolve_accent_hex(&cfg.accent))
        .replace("{{THEME}}", &cfg.surface_theme)
        .replace("{{BACKDROP}}", &cfg.newtab_backdrop)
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

fn to_wry_rect(b: BoxRect) -> Rect {
    Rect {
        position: WryPos::new(b.x, b.y).into(),
        size: WrySize::new(b.w, b.h).into(),
    }
}

fn shell_rects(window: &Window, state: &BrowserState) -> ShellRects {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    compute_shell_rects(
        size.width,
        size.height,
        &state.layout,
        !state.sidebar_panel.is_empty(),
        state.ai_panel_open,
    )
}

fn tab_rect(window: &Window, state: &BrowserState) -> Rect {
    to_wry_rect(shell_rects(window, state).tab)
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

/// Exact-sized floating Popup rect raised to HWND_TOP, anchoring cleanly for top or bottom Chrome Bar.
fn popup_rect(window: &Window, state: &BrowserState) -> Rect {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    let bottom = state.layout.chrome_position == "bottom";
    let chrome_h = state.layout.chrome_height();
    let compact = state.layout.density == "compact";
    let top_nav_y = if compact { 74.0 } else { 86.0 };
    let top_tab_y = if compact { 36.0 } else { 42.0 };
    let anchor_y = |h: f64, top_y: f64| -> f64 {
        if bottom {
            (size.height - chrome_h - h - 6.0).max(8.0)
        } else {
            top_y
        }
    };

    match state.popup_kind.as_str() {
        "menu" => {
            let w = 314.0_f64.min(size.width - 16.0).max(220.0);
            let h = 548.0_f64.min(size.height - chrome_h - 24.0).max(220.0);
            let x = (size.width - w - 10.0).max(8.0);
            Rect {
                position: WryPos::new(x, anchor_y(h, top_nav_y)).into(),
                size: WrySize::new(w, h).into(),
            }
        }
        "builder" => {
            let w = 356.0_f64.min(size.width - 16.0).max(260.0);
            let h = 520.0_f64.min(size.height - chrome_h - 24.0).max(240.0);
            let x = (size.width - w - 12.0).max(8.0);
            Rect {
                position: WryPos::new(x, anchor_y(h, top_nav_y)).into(),
                size: WrySize::new(w, h).into(),
            }
        }
        "extensions" => {
            let w = 310.0_f64.min(size.width - 16.0).max(220.0);
            let h = 264.0_f64.min(size.height - chrome_h - 24.0).max(180.0);
            let x = (size.width - w - 92.0).max(8.0);
            Rect {
                position: WryPos::new(x, anchor_y(h, top_nav_y)).into(),
                size: WrySize::new(w, h).into(),
            }
        }
        "group" => {
            let w = 336.0_f64.min(size.width - 24.0).max(240.0);
            let h = 360.0_f64.min(size.height - chrome_h - 24.0).max(220.0);
            let x = (size.width - w - 16.0).max(12.0);
            Rect {
                position: WryPos::new(x, anchor_y(h, top_tab_y)).into(),
                size: WrySize::new(w, h).into(),
            }
        }
        "suggestions" => {
            let w = (size.width - 280.0).clamp(360.0, 740.0);
            let rows = state.suggestions.len().clamp(1, 8) as f64;
            let h = (rows * 40.0 + 12.0).min((size.height - chrome_h - 24.0).max(80.0));
            Rect {
                position: WryPos::new(124.0, anchor_y(h, top_nav_y - 4.0)).into(),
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
    let rects = shell_rects(window, state);
    let _ = chrome.set_visible(!page_fs);
    if !page_fs {
        let _ = chrome.set_bounds(to_wry_rect(rects.chrome));
    }
    let show_sidebar = !page_fs && state.sidebar_visible();
    let _ = sidebar.set_visible(show_sidebar);
    if show_sidebar {
        let _ = sidebar.set_bounds(to_wry_rect(rects.sidebar));
    }

    let rect = if page_fs {
        full_window_rect(window)
    } else {
        to_wry_rect(rects.tab)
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
            let _ = ai_wv.set_bounds(to_wry_rect(rects.ai_panel));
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
                let (downloads, cfg) = profile
                    .lock()
                    .map(|p| (p.list_downloads(120), p.layout_config()))
                    .unwrap_or_else(|_| (Vec::new(), LayoutConfig::default()));
                let json = serde_json::to_string(&downloads).unwrap_or_else(|_| "[]".to_string());
                DOWNLOADS_HTML
                    .replace("{{DOWNLOADS_JSON}}", &escape_json_for_script(&json))
                    .replace("{{ACCENT}}", &resolve_accent_hex(&cfg.accent))
                    .replace("{{THEME}}", &cfg.surface_theme)
            } else if path == "/extensions" {
                let (cfg, auto_sleep, sleep_mins) = profile
                    .lock()
                    .map(|p| {
                        (
                            p.layout_config(),
                            p.auto_sleep_enabled(),
                            (p.sleep_timeout_secs() / 60).max(1),
                        )
                    })
                    .unwrap_or_else(|_| (LayoutConfig::default(), true, 5));
                EXTENSIONS_HTML
                    .replace("{{ACCENT}}", &resolve_accent_hex(&cfg.accent))
                    .replace("{{THEME}}", &cfg.surface_theme)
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
                let (bms, cfg, is_private) = profile
                    .lock()
                    .map(|p| (p.list_bookmarks(24), p.layout_config(), p.is_private))
                    .unwrap_or_else(|_| (Vec::new(), LayoutConfig::default(), false));
                render_newtab_html(&bms, &cfg, is_private)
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

fn reload_themed_internal_tabs(state: &BrowserState) {
    for tab in &state.tabs {
        if tab.url == NEWTAB_URL || tab.url == DOWNLOADS_URL || tab.url == EXTENSIONS_URL {
            if let Some(wv) = &tab.webview {
                let _ = wv.load_url(&internal_to_http(&tab.url));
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
    let active_app_id = state.active_tab().and_then(|t| t.app_id);
    let ram_mb = if state.sidebar_visible() && state.sidebar_panel == "gx" {
        webview2_hooks::measure_bravo_ram_mb()
    } else {
        0
    };

    let active_space = state.active_space_id;
    let ui = UiState {
        tabs: state
            .tabs
            .iter()
            .filter(|t| t.space_id == active_space && t.app_id.is_none())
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
        groups: state
            .groups
            .iter()
            .filter(|g| g.space_id == active_space)
            .cloned()
            .collect(),
        spaces: state.spaces.clone(),
        active_space_id: active_space,
        pinned_apps: state
            .pinned_apps
            .iter()
            .filter(|a| a.space_id == active_space)
            .cloned()
            .collect(),
        active_app_id,
        layout: state.layout.clone(),
        accent_hex: resolve_accent_hex(&state.layout.accent),
        toolbar_edit_mode: state.toolbar_edit_mode,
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
        sidebar_visible: state.sidebar_visible(),
        sidebar_panel: state.sidebar_panel.clone(),
        accent: state.layout.accent.clone(),
        zoom_pct: state.zoom_pct,
        is_private: state.is_private,
        is_maximized: state.window_maximized,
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
        if state.sidebar_visible() {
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
    let auto_sleep_enabled = profile.auto_sleep_enabled();
    let sleep_timeout_secs = profile.sleep_timeout_secs();
    let layout = profile.layout_config();
    let spaces = profile.load_spaces();
    let mut active_space_id = profile.active_space_id();
    if !spaces.iter().any(|s| s.id == active_space_id) {
        active_space_id = spaces[0].id;
    }
    let pinned_apps = if is_private {
        Vec::new()
    } else {
        profile.load_pinned_apps()
    };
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
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_inner_size(LogicalSize::new(1360.0, 860.0))
        .with_position(LogicalPosition::new(50.0, 28.0))
        .build(&event_loop)
        .expect("failed to create Bravo window");

    let mut space_contexts = SpaceContexts::new(webview_data_dir.clone(), is_private);

    let next_group_id = restored_groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
    let next_space_id = spaces.iter().map(|s| s.id).max().unwrap_or(1) + 1;

    let mut state = BrowserState {
        tabs: Vec::new(),
        groups: restored_groups,
        spaces,
        active_space_id,
        next_space_id,
        last_tab_by_space: HashMap::new(),
        pinned_apps,
        layout,
        toolbar_edit_mode: false,
        active_id: 1,
        next_id: 1,
        next_group_id,
        sidebar_panel: String::new(),
        zoom_pct: 100,
        is_private,
        window_maximized: false,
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

    let init_rects = shell_rects(&window, &state);

    // BRAVO_WEBVIEW_ARGS sets --autoplay-policy=no-user-gesture-required + --process-per-site.
    let chrome_html = CHROME_HTML.replace(
        "{{LOGO_DATA_URI}}",
        &format!("data:image/png;base64,{}", BRAVO_LOGO_B64.trim()),
    );
    let chrome_proxy = proxy.clone();
    let chrome = WebViewBuilder::with_web_context(space_contexts.get_mut(1))
        .with_additional_browser_args(webview2_hooks::BRAVO_WEBVIEW_ARGS)
        .with_bounds(to_wry_rect(init_rects.chrome))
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
    let sidebar = WebViewBuilder::with_web_context(space_contexts.get_mut(1))
        .with_additional_browser_args(webview2_hooks::BRAVO_WEBVIEW_ARGS)
        .with_visible(state.sidebar_visible())
        .with_bounds(to_wry_rect(init_rects.sidebar))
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
    let popup = WebViewBuilder::with_web_context(space_contexts.get_mut(1))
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

    let init_tab_rect = to_wry_rect(init_rects.tab);
    if restored_session.is_empty() {
        let id = state.next_id;
        state.next_id += 1;
        state.active_id = id;
        let sp_id = state.active_space_id;
        let wv = spawn_tab_webview(
            &window,
            space_contexts.get_mut(sp_id),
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
            space_id: sp_id,
            app_id: None,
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
            let sp_id = if state.spaces.iter().any(|s| s.id == saved.space_id) {
                saved.space_id
            } else {
                1
            };
            let id = state.next_id;
            state.next_id += 1;
            if saved.active && sp_id == state.active_space_id {
                chosen_active = Some(id);
            }
            state.tabs.push(Tab {
                id,
                space_id: sp_id,
                app_id: saved.app_id,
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
        let active_in_space = chosen_active.or_else(|| {
            state
                .tabs
                .iter()
                .find(|t| t.space_id == state.active_space_id && t.app_id.is_none())
                .map(|t| t.id)
        });
        if let Some(aid) = active_in_space {
            state.active_id = aid;
        } else {
            let id = state.next_id;
            state.next_id += 1;
            state.active_id = id;
            state.tabs.push(Tab {
                id,
                space_id: state.active_space_id,
                app_id: None,
                url: NEWTAB_URL.to_string(),
                title: "New Tab".to_string(),
                favicon: String::new(),
                pinned: false,
                loading: false,
                suspended: false,
                group_id: None,
                last_active: Instant::now(),
                webview: None,
            });
        }
        let zoom = state.zoom_pct;
        if let Some(active) = state.active_tab_mut() {
            let url = active.url.clone();
            let id = active.id;
            let sp_id = active.space_id;
            active.webview = spawn_tab_webview(
                &window,
                space_contexts.get_mut(sp_id),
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
                let maxed = window.is_maximized();
                let max_changed = state.window_maximized != maxed;
                state.window_maximized = maxed;
                sync_layout(&window, chrome, sidebar, popup, &mut state);
                if max_changed {
                    push_ui_state(chrome, sidebar, popup, &state, &profile, &shield);
                }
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
                    let sp_id = state.active_space_id;
                    state.active_id = id;
                    let rect = tab_rect(&window, &state);
                    let wv = spawn_tab_webview(
                        &window,
                        space_contexts.get_mut(sp_id),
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
                        space_id: sp_id,
                        app_id: None,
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
                        "open_builder" => Some(ChromeCmd::OpenLayoutBuilder),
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
                    } else if state.sidebar_visible() && state.sidebar_panel == "gx" {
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
                        &mut space_contexts,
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
            space_id: t.space_id,
            app_id: t.app_id,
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
    space_contexts: &mut SpaceContexts,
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
                || state.popup_kind == "builder"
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
            if visible {
                if !state.layout.sidebar_visible() {
                    state.layout.sidebar_position = "left".to_string();
                }
            } else {
                state.layout.sidebar_position = "hidden".to_string();
                state.sidebar_panel.clear();
            }
            if let Ok(p) = profile.lock() {
                p.set_layout_config(&state.layout);
            }
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::OpenSidebarPanel { panel } => {
            state.popup_kind.clear();
            state.popup_group_id = None;
            if !state.sidebar_visible() && !panel.is_empty() {
                state.layout.sidebar_position = "left".to_string();
                if let Ok(p) = profile.lock() {
                    p.set_layout_config(&state.layout);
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
            state.layout.accent = accent.clone();
            state.layout.sanitize();
            if let Ok(p) = profile.lock() {
                p.set_layout_config(&state.layout);
            }
            state.status = format!("Accent set to {}", state.layout.accent);
            reload_themed_internal_tabs(state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ApplyTemplate { template } => {
            if let Some(cfg) = LayoutConfig::from_template(&template) {
                state.layout = cfg;
                if !state.layout.sidebar_visible() {
                    state.sidebar_panel.clear();
                }
                if let Ok(p) = profile.lock() {
                    p.set_layout_config(&state.layout);
                }
                state.status = format!("Applied '{template}' template");
                reload_themed_internal_tabs(state);
                sync_layout(window, chrome, sidebar, popup, state);
                push_ui_state(chrome, sidebar, popup, state, profile, shield);
            }
        }

        ChromeCmd::UpdateLayout { patch } => {
            let prev_theme = state.layout.surface_theme.clone();
            let prev_accent = state.layout.accent.clone();
            let prev_backdrop = state.layout.newtab_backdrop.clone();
            state.layout.apply_patch(patch);
            if !state.layout.sidebar_visible() {
                if state.sidebar_panel == "builder" {
                    // Keep Layout Builder reachable via fallback popup when Sidebar is hidden.
                    state.popup_kind = "builder".to_string();
                }
                state.sidebar_panel.clear();
            } else if state.popup_kind == "builder" {
                state.popup_kind.clear();
                state.sidebar_panel = "builder".to_string();
            }
            if let Ok(p) = profile.lock() {
                p.set_layout_config(&state.layout);
            }
            if state.layout.surface_theme != prev_theme
                || state.layout.accent != prev_accent
                || state.layout.newtab_backdrop != prev_backdrop
            {
                reload_themed_internal_tabs(state);
            }
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ReorderToolbar { order } => {
            state.layout.set_toolbar_order(order);
            if let Ok(p) = profile.lock() {
                p.set_layout_config(&state.layout);
            }
            state.status = "Updated toolbar order".to_string();
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ToggleToolbarControl { control } => {
            state.layout.toggle_control(&control);
            if let Ok(p) = profile.lock() {
                p.set_layout_config(&state.layout);
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::SetToolbarEditMode { editing } => {
            state.toolbar_edit_mode = editing;
            state.status = if editing {
                "Toolbar edit mode: drag buttons to reorder".to_string()
            } else {
                "Saved toolbar layout".to_string()
            };
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::ResetLayout => {
            state.layout = LayoutConfig::default();
            state.toolbar_edit_mode = false;
            if state.popup_kind == "builder" {
                state.popup_kind.clear();
                state.sidebar_panel = "builder".to_string();
            }
            if let Ok(p) = profile.lock() {
                p.set_layout_config(&state.layout);
            }
            state.status = "Reset browser layout to default".to_string();
            reload_themed_internal_tabs(state);
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::OpenLayoutBuilder => {
            exit_page_fullscreen(window, state);
            if state.sidebar_visible() {
                state.popup_kind.clear();
                state.popup_group_id = None;
                state.sidebar_panel = if state.sidebar_panel == "builder" {
                    String::new()
                } else {
                    "builder".to_string()
                };
            } else {
                state.popup_kind = if state.popup_kind == "builder" {
                    String::new()
                } else {
                    "builder".to_string()
                };
                state.popup_group_id = None;
            }
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
            sync_layout(window, chrome, sidebar, popup, state);
            if state.popup_kind == "builder" {
                let _ = popup.focus();
            }
        }

        ChromeCmd::SwitchSpace { id } => {
            if !state.spaces.iter().any(|s| s.id == id) {
                return;
            }
            exit_page_fullscreen(window, state);
            state.popup_kind.clear();
            state.popup_group_id = None;
            if state.active_space_id == id {
                sync_layout(window, chrome, sidebar, popup, state);
                return;
            }
            state
                .last_tab_by_space
                .insert(state.active_space_id, state.active_id);
            if let Some(prev) = state.active_tab_mut() {
                prev.last_active = Instant::now();
            }
            state.active_space_id = id;
            if let Ok(p) = profile.lock() {
                p.set_active_space_id(id);
            }
            let target_tab_id = state
                .last_tab_by_space
                .get(&id)
                .copied()
                .filter(|&tid| state.tabs.iter().any(|t| t.id == tid && t.space_id == id))
                .or_else(|| {
                    state
                        .tabs
                        .iter()
                        .find(|t| t.space_id == id && t.app_id.is_none())
                        .map(|t| t.id)
                });
            if let Some(tid) = target_tab_id {
                state.active_id = 0;
                handle_chrome_cmd(
                    ChromeCmd::SelectTab { id: tid },
                    window,
                    chrome,
                    sidebar,
                    popup,
                    space_contexts,
                    state,
                    profile,
                    shield,
                    proxy,
                );
            } else {
                handle_chrome_cmd(
                    ChromeCmd::NewTab,
                    window,
                    chrome,
                    sidebar,
                    popup,
                    space_contexts,
                    state,
                    profile,
                    shield,
                    proxy,
                );
            }
        }

        ChromeCmd::CreateSpace { name, icon, color } => {
            let clean_name = name.trim();
            if clean_name.is_empty() {
                return;
            }
            let clean_icon = icon
                .trim()
                .chars()
                .next()
                .or_else(|| clean_name.chars().next())
                .unwrap_or('S')
                .to_uppercase()
                .to_string();
            let id = state.next_space_id;
            state.next_space_id += 1;
            let sp = Space {
                id,
                name: clean_name.to_string(),
                icon: clean_icon,
                color,
            };
            if let Ok(p) = profile.lock() {
                let _ = p.upsert_space(&sp);
            }
            state.spaces.push(sp);
            state.status = format!("Created Space '{clean_name}' (isolated logins)");
            handle_chrome_cmd(
                ChromeCmd::SwitchSpace { id },
                window,
                chrome,
                sidebar,
                popup,
                space_contexts,
                state,
                profile,
                shield,
                proxy,
            );
        }

        ChromeCmd::UpdateSpace {
            id,
            name,
            icon,
            color,
        } => {
            let clean_name = name.trim();
            if clean_name.is_empty() {
                return;
            }
            let clean_icon = icon
                .trim()
                .chars()
                .next()
                .or_else(|| clean_name.chars().next())
                .unwrap_or('S')
                .to_uppercase()
                .to_string();
            if let Some(sp) = state.spaces.iter_mut().find(|s| s.id == id) {
                sp.name = clean_name.to_string();
                sp.icon = clean_icon;
                sp.color = color;
                if let Ok(p) = profile.lock() {
                    let _ = p.upsert_space(sp);
                }
            }
            state.status = format!("Updated Space '{clean_name}'");
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::DeleteSpace { id } => {
            if id == 1 {
                state.status = "Default Personal Space cannot be deleted".to_string();
                push_ui_state(chrome, sidebar, popup, state, profile, shield);
                return;
            }
            let was_active = state.active_space_id == id;
            state.tabs.retain(|t| t.space_id != id);
            state.groups.retain(|g| g.space_id != id);
            state.pinned_apps.retain(|a| a.space_id != id);
            state.spaces.retain(|s| s.id != id);
            state.last_tab_by_space.remove(&id);
            space_contexts.remove_space(id);
            if let Ok(p) = profile.lock() {
                let _ = p.delete_space(id);
            }
            state.status = "Deleted Space and isolated session".to_string();
            if was_active {
                state.active_space_id = 0;
                handle_chrome_cmd(
                    ChromeCmd::SwitchSpace { id: 1 },
                    window,
                    chrome,
                    sidebar,
                    popup,
                    space_contexts,
                    state,
                    profile,
                    shield,
                    proxy,
                );
            } else {
                sync_layout(window, chrome, sidebar, popup, state);
                push_ui_state(chrome, sidebar, popup, state, profile, shield);
            }
        }

        ChromeCmd::OpenPinnedApp { id } => {
            let Some(app) = state.pinned_apps.iter().find(|a| a.id == id).cloned() else {
                return;
            };
            exit_page_fullscreen(window, state);
            state.popup_kind.clear();
            state.popup_group_id = None;
            if let Some(existing) = state.tabs.iter().find(|t| t.app_id == Some(app.id)) {
                let tid = existing.id;
                handle_chrome_cmd(
                    ChromeCmd::SelectTab { id: tid },
                    window,
                    chrome,
                    sidebar,
                    popup,
                    space_contexts,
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
            let tid = state.next_id;
            state.next_id += 1;
            state.active_id = tid;
            let rect = tab_rect(window, state);
            let wv = spawn_tab_webview(
                window,
                space_contexts.get_mut(app.space_id),
                tid,
                &app.url,
                rect,
                state.zoom_pct,
                shield.clone(),
                profile.clone(),
                proxy.clone(),
            )
            .ok();
            let is_loading = wv.is_some();
            state.tabs.push(Tab {
                id: tid,
                space_id: app.space_id,
                app_id: Some(app.id),
                url: app.url,
                title: app.name,
                favicon: String::new(),
                pinned: true,
                loading: is_loading,
                suspended: false,
                group_id: None,
                last_active: Instant::now(),
                webview: wv,
            });
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::AddPinnedApp { name, url } => {
            let clean_name = name.trim();
            let resolved = resolve_input(&url);
            if clean_name.is_empty()
                || (!resolved.starts_with("https://") && !resolved.starts_with("http://"))
            {
                state.status = "Enter a valid app name and URL".to_string();
                push_ui_state(chrome, sidebar, popup, state, profile, shield);
                return;
            }
            let sp_id = state.active_space_id;
            let app_id = profile
                .lock()
                .ok()
                .and_then(|p| p.add_pinned_app(sp_id, clean_name, &resolved).ok())
                .unwrap_or_else(|| {
                    state
                        .pinned_apps
                        .iter()
                        .map(|a| a.id)
                        .max()
                        .unwrap_or(0)
                        + 1
                });
            state.pinned_apps.push(PinnedApp {
                id: app_id,
                space_id: sp_id,
                name: clean_name.to_string(),
                url: resolved,
            });
            state.status = format!("Pinned {clean_name} to sidebar");
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::RemovePinnedApp { id } => {
            let was_active_app = state
                .active_tab()
                .and_then(|t| t.app_id)
                .map(|aid| aid == id)
                .unwrap_or(false);
            state.pinned_apps.retain(|a| a.id != id);
            state.tabs.retain(|t| t.app_id != Some(id));
            if let Ok(p) = profile.lock() {
                let _ = p.remove_pinned_app(id);
            }
            state.status = "Removed pinned app".to_string();
            if was_active_app {
                let fallback = state
                    .tabs
                    .iter()
                    .find(|t| t.space_id == state.active_space_id && t.app_id.is_none())
                    .map(|t| t.id);
                if let Some(tid) = fallback {
                    state.active_id = 0;
                    handle_chrome_cmd(
                        ChromeCmd::SelectTab { id: tid },
                        window,
                        chrome,
                        sidebar,
                        popup,
                        space_contexts,
                        state,
                        profile,
                        shield,
                        proxy,
                    );
                } else {
                    handle_chrome_cmd(
                        ChromeCmd::NewTab,
                        window,
                        chrome,
                        sidebar,
                        popup,
                        space_contexts,
                        state,
                        profile,
                        shield,
                        proxy,
                    );
                }
            } else {
                sync_layout(window, chrome, sidebar, popup, state);
                push_ui_state(chrome, sidebar, popup, state, profile, shield);
            }
        }

        ChromeCmd::ReloadPinnedApp { id } => {
            if let Some(tab) = state.tabs.iter().find(|t| t.app_id == Some(id)) {
                if let Some(wv) = &tab.webview {
                    let _ = wv.evaluate_script("location.reload()");
                }
            }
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
            let sp_id = state.active_space_id;
            state.active_id = id;
            let rect = tab_rect(window, state);
            let wv = spawn_tab_webview(
                window,
                space_contexts.get_mut(sp_id),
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
                space_id: sp_id,
                app_id: None,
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
                let sp_id = tab.space_id;
                if tab.webview.is_none() {
                    let url = tab.url.clone();
                    tab.webview = spawn_tab_webview(
                        window,
                        space_contexts.get_mut(sp_id),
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
                if tab.pinned || tab.app_id.is_some() {
                    return;
                }
            }
            handle_chrome_cmd(
                ChromeCmd::CloseTab { id },
                window,
                chrome,
                sidebar,
                popup,
                space_contexts,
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
                let removed = state.tabs.remove(pos);
                let sp_id = removed.space_id;
                let space_tabs: Vec<u64> = state
                    .tabs
                    .iter()
                    .filter(|t| t.space_id == sp_id && t.app_id.is_none())
                    .map(|t| t.id)
                    .collect();
                if space_tabs.is_empty() && sp_id == state.active_space_id {
                    handle_chrome_cmd(
                        ChromeCmd::NewTab,
                        window,
                        chrome,
                        sidebar,
                        popup,
                        space_contexts,
                        state,
                        profile,
                        shield,
                        proxy,
                    );
                    return;
                }
                if state.active_id == id {
                    let next_id = space_tabs.last().copied().unwrap_or(0);
                    if next_id != 0 {
                        state.active_id = 0;
                        handle_chrome_cmd(
                            ChromeCmd::SelectTab { id: next_id },
                            window,
                            chrome,
                            sidebar,
                            popup,
                            space_contexts,
                            state,
                            profile,
                            shield,
                            proxy,
                        );
                        return;
                    }
                }
                sync_layout(window, chrome, sidebar, popup, state);
                push_ui_state(chrome, sidebar, popup, state, profile, shield);
            }
        }

        ChromeCmd::NextTab => {
            let space_tabs: Vec<u64> = state
                .tabs
                .iter()
                .filter(|t| t.space_id == state.active_space_id && t.app_id.is_none())
                .map(|t| t.id)
                .collect();
            if space_tabs.len() > 1 {
                let next_id = match space_tabs.iter().position(|&tid| tid == state.active_id) {
                    Some(pos) => space_tabs[(pos + 1) % space_tabs.len()],
                    None => space_tabs[0],
                };
                handle_chrome_cmd(
                    ChromeCmd::SelectTab { id: next_id },
                    window,
                    chrome,
                    sidebar,
                    popup,
                    space_contexts,
                    state,
                    profile,
                    shield,
                    proxy,
                );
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
                space_id: state.active_space_id,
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
                    let sp_id = tab.space_id;
                    tab.webview = spawn_tab_webview(
                        window,
                        space_contexts.get_mut(sp_id),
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
            let sp_id = state.active_space_id;
            if let Some(existing) = state
                .tabs
                .iter()
                .find(|t| t.space_id == sp_id && t.app_id.is_none() && t.url == url)
            {
                let id = existing.id;
                handle_chrome_cmd(
                    ChromeCmd::SelectTab { id },
                    window,
                    chrome,
                    sidebar,
                    popup,
                    space_contexts,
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
                space_contexts.get_mut(sp_id),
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
                space_id: sp_id,
                app_id: None,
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
                let rect = to_wry_rect(shell_rects(window, state).ai_panel);
                let wv = WebViewBuilder::with_web_context(space_contexts.get_mut(1))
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
                let target_wv = state
                    .active_tab()
                    .and_then(|t| t.webview.as_ref())
                    .unwrap_or(chrome);
                match vault::parse_cookies_json(&raw) {
                    Ok(cookies) => match webview2_hooks::import_cookies_into_webview(target_wv, &cookies) {
                        Ok(n) => {
                            state.status = format!("Imported {n} cookies into active Space");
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
            let target_wv = state
                .active_tab()
                .and_then(|t| t.webview.as_ref())
                .unwrap_or(chrome);
            let cookie_ok = webview2_hooks::clear_all_cookies(target_wv).is_ok();
            state.status = if hist_ok && cookie_ok {
                "Cleared Bravo history & cookies".to_string()
            } else {
                "Cleared local browsing data".to_string()
            };
            sync_layout(window, chrome, sidebar, popup, state);
            push_ui_state(chrome, sidebar, popup, state, profile, shield);
        }

        ChromeCmd::WindowDrag => {
            let _ = window.drag_window();
        }

        ChromeCmd::WindowMinimize => {
            window.set_minimized(true);
        }

        ChromeCmd::WindowToggleMaximize => {
            let next = !window.is_maximized();
            window.set_maximized(next);
            state.window_maximized = next;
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
