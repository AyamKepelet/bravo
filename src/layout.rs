use serde::{Deserialize, Serialize};

pub const SIDEBAR_RAIL_W: f64 = 52.0;
pub const SIDEBAR_PANEL_W: f64 = 320.0;
pub const AI_PANEL_W: f64 = 390.0;

pub const DEFAULT_TOOLBAR_ORDER: &[&str] = &[
    "back",
    "forward",
    "reload",
    "omnibox",
    "extensions",
    "sidebar",
    "ai",
    "builder",
    "menu",
];

pub const REQUIRED_CONTROLS: &[&str] = &["omnibox", "menu"];

pub const OPTIONAL_CONTROLS: &[&str] = &[
    "back",
    "forward",
    "reload",
    "reader",
    "star",
    "shield",
    "extensions",
    "sidebar",
    "ai",
    "builder",
    "groups",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Space {
    pub id: u64,
    pub name: String,
    pub icon: String,
    pub color: String, // "crimson" | "cyan" | "amber" | "violet" | "emerald"
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PinnedApp {
    pub id: u64,
    pub space_id: u64,
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LayoutConfig {
    pub chrome_position: String,      // "top" | "bottom"
    pub sidebar_position: String,     // "left" | "right" | "hidden"
    pub show_bookmarks_bar: bool,
    pub density: String,              // "comfortable" | "compact"
    pub radius: String,               // "sharp" | "balanced" | "pill"
    pub surface_theme: String,        // "graphite" | "oled" | "midnight" | "light"
    pub accent: String,               // preset name or "#rrggbb"
    pub toolbar_order: Vec<String>,
    pub hidden_controls: Vec<String>,
    pub newtab_backdrop: String,      // "glow" | "mesh" | "minimal" | "aurora"
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LayoutPatch {
    pub chrome_position: Option<String>,
    pub sidebar_position: Option<String>,
    pub show_bookmarks_bar: Option<bool>,
    pub density: Option<String>,
    pub radius: Option<String>,
    pub surface_theme: Option<String>,
    pub accent: Option<String>,
    pub newtab_backdrop: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShellRects {
    pub chrome: BoxRect,
    pub sidebar: BoxRect,
    pub tab: BoxRect,
    pub ai_panel: BoxRect,
    pub chrome_h: f64,
    pub sidebar_w: f64,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            chrome_position: "top".to_string(),
            sidebar_position: "left".to_string(),
            show_bookmarks_bar: true,
            density: "comfortable".to_string(),
            radius: "balanced".to_string(),
            surface_theme: "graphite".to_string(),
            accent: "crimson".to_string(),
            toolbar_order: DEFAULT_TOOLBAR_ORDER.iter().map(|s| (*s).to_string()).collect(),
            hidden_controls: Vec::new(),
            newtab_backdrop: "glow".to_string(),
        }
    }
}

impl LayoutConfig {
    pub fn from_template(name: &str) -> Option<Self> {
        let mut cfg = match name {
            "default" => Self::default(),
            "shift" => Self {
                chrome_position: "top".into(),
                sidebar_position: "left".into(),
                show_bookmarks_bar: false,
                density: "compact".into(),
                radius: "balanced".into(),
                surface_theme: "midnight".into(),
                accent: "cyan".into(),
                newtab_backdrop: "mesh".into(),
                ..Self::default()
            },
            "minimal" => Self {
                chrome_position: "top".into(),
                sidebar_position: "hidden".into(),
                show_bookmarks_bar: false,
                density: "compact".into(),
                radius: "balanced".into(),
                surface_theme: "oled".into(),
                accent: "crimson".into(),
                hidden_controls: vec![
                    "extensions".into(),
                    "ai".into(),
                    "groups".into(),
                ],
                newtab_backdrop: "minimal".into(),
                ..Self::default()
            },
            "bottom" => Self {
                chrome_position: "bottom".into(),
                sidebar_position: "left".into(),
                show_bookmarks_bar: false,
                density: "comfortable".into(),
                radius: "pill".into(),
                surface_theme: "graphite".into(),
                accent: "violet".into(),
                newtab_backdrop: "aurora".into(),
                ..Self::default()
            },
            "right_desk" => Self {
                chrome_position: "top".into(),
                sidebar_position: "right".into(),
                show_bookmarks_bar: true,
                density: "comfortable".into(),
                radius: "balanced".into(),
                surface_theme: "light".into(),
                accent: "amber".into(),
                newtab_backdrop: "glow".into(),
                ..Self::default()
            },
            _ => return None,
        };
        cfg.sanitize();
        Some(cfg)
    }

    pub fn apply_patch(&mut self, patch: LayoutPatch) {
        if let Some(v) = patch.chrome_position {
            self.chrome_position = v;
        }
        if let Some(v) = patch.sidebar_position {
            self.sidebar_position = v;
        }
        if let Some(v) = patch.show_bookmarks_bar {
            self.show_bookmarks_bar = v;
        }
        if let Some(v) = patch.density {
            self.density = v;
        }
        if let Some(v) = patch.radius {
            self.radius = v;
        }
        if let Some(v) = patch.surface_theme {
            self.surface_theme = v;
        }
        if let Some(v) = patch.accent {
            self.accent = v;
        }
        if let Some(v) = patch.newtab_backdrop {
            self.newtab_backdrop = v;
        }
        self.sanitize();
    }

    pub fn toggle_control(&mut self, control: &str) {
        if !OPTIONAL_CONTROLS.contains(&control) || REQUIRED_CONTROLS.contains(&control) {
            return;
        }
        if let Some(pos) = self.hidden_controls.iter().position(|c| c == control) {
            self.hidden_controls.remove(pos);
        } else {
            self.hidden_controls.push(control.to_string());
        }
        self.sanitize();
    }

    pub fn set_toolbar_order(&mut self, order: Vec<String>) {
        self.toolbar_order = order;
        self.sanitize();
    }

    pub fn chrome_height(&self) -> f64 {
        let compact = self.density == "compact";
        let tabs_h = if compact { 34.0 } else { 40.0 };
        let nav_h = if compact { 38.0 } else { 44.0 };
        let bm_h = if !self.show_bookmarks_bar {
            0.0
        } else if compact {
            26.0
        } else {
            30.0
        };
        tabs_h + nav_h + bm_h
    }

    pub fn sidebar_visible(&self) -> bool {
        self.sidebar_position != "hidden"
    }

    pub fn sanitize(&mut self) {
        if self.chrome_position != "top" && self.chrome_position != "bottom" {
            self.chrome_position = "top".to_string();
        }
        if !matches!(self.sidebar_position.as_str(), "left" | "right" | "hidden") {
            self.sidebar_position = "left".to_string();
        }
        if self.density != "comfortable" && self.density != "compact" {
            self.density = "comfortable".to_string();
        }
        if !matches!(self.radius.as_str(), "sharp" | "balanced" | "pill") {
            self.radius = "balanced".to_string();
        }
        if !matches!(
            self.surface_theme.as_str(),
            "graphite" | "oled" | "midnight" | "light"
        ) {
            self.surface_theme = "graphite".to_string();
        }
        if !matches!(
            self.newtab_backdrop.as_str(),
            "glow" | "mesh" | "minimal" | "aurora"
        ) {
            self.newtab_backdrop = "glow".to_string();
        }
        if !is_valid_accent(&self.accent) {
            self.accent = "crimson".to_string();
        }

        // Deduplicate & preserve all known toolbar items in order.
        let mut clean_order = Vec::new();
        for item in &self.toolbar_order {
            if DEFAULT_TOOLBAR_ORDER.contains(&item.as_str()) && !clean_order.contains(item) {
                clean_order.push(item.clone());
            }
        }
        for &def in DEFAULT_TOOLBAR_ORDER {
            if !clean_order.iter().any(|s| s == def) {
                clean_order.push(def.to_string());
            }
        }
        self.toolbar_order = clean_order;

        // Never allow hiding required controls (omnibox, menu) or unknown tokens.
        let mut clean_hidden = Vec::new();
        for item in &self.hidden_controls {
            if OPTIONAL_CONTROLS.contains(&item.as_str())
                && !REQUIRED_CONTROLS.contains(&item.as_str())
                && !clean_hidden.contains(item)
            {
                clean_hidden.push(item.clone());
            }
        }
        self.hidden_controls = clean_hidden;
    }
}

pub fn is_valid_accent(accent: &str) -> bool {
    matches!(accent, "crimson" | "cyan" | "violet" | "lime" | "amber") || is_hex_color(accent)
}

pub fn is_hex_color(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

pub fn resolve_accent_hex(accent: &str) -> String {
    if is_hex_color(accent) {
        return accent.to_ascii_lowercase();
    }
    match accent {
        "cyan" => "#00e5ff",
        "violet" => "#a855f7",
        "lime" => "#84cc16",
        "amber" => "#f59e0b",
        _ => "#fa1e4e",
    }
    .to_string()
}

pub fn ai_panel_width_for(win_w: f64) -> f64 {
    AI_PANEL_W.min((win_w * 0.45).max(260.0))
}

/// Computes non-overlapping Chrome Bar, Sidebar, Active Tab, and AI Panel rectangles.
pub fn compute_shell_rects(
    win_w: f64,
    win_h: f64,
    cfg: &LayoutConfig,
    sidebar_panel_open: bool,
    ai_panel_open: bool,
) -> ShellRects {
    let w = win_w.max(1.0);
    let h = win_h.max(1.0);
    let chrome_h = cfg.chrome_height().min(h);
    let body_h = (h - chrome_h).max(1.0);
    let (chrome_y, body_y) = if cfg.chrome_position == "bottom" {
        ((h - chrome_h).max(0.0), 0.0)
    } else {
        (0.0, chrome_h)
    };

    let sidebar_w = if !cfg.sidebar_visible() {
        0.0
    } else if sidebar_panel_open {
        SIDEBAR_PANEL_W.min((w * 0.45).max(SIDEBAR_RAIL_W))
    } else {
        SIDEBAR_RAIL_W
    };
    let ai_w = if ai_panel_open {
        ai_panel_width_for(w)
    } else {
        0.0
    };

    let (sidebar_x, ai_x, tab_x) = match cfg.sidebar_position.as_str() {
        "right" => {
            // Sidebar docks right; AI docks left so they never overlap.
            let sb_x = (w - sidebar_w).max(0.0);
            (sb_x, 0.0, ai_w)
        }
        "hidden" => (0.0, (w - ai_w).max(0.0), 0.0),
        _ => (0.0, (w - ai_w).max(0.0), sidebar_w),
    };

    let tab_w = (w - sidebar_w - ai_w).max(1.0);

    ShellRects {
        chrome: BoxRect {
            x: 0.0,
            y: chrome_y,
            w,
            h: chrome_h,
        },
        sidebar: BoxRect {
            x: sidebar_x,
            y: body_y,
            w: sidebar_w.max(1.0),
            h: body_h,
        },
        tab: BoxRect {
            x: tab_x,
            y: body_y,
            w: tab_w,
            h: body_h,
        },
        ai_panel: BoxRect {
            x: ai_x,
            y: body_y,
            w: ai_w.max(1.0),
            h: body_h,
        },
        chrome_h,
        sidebar_w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_no_overlap(a: BoxRect, b: BoxRect) {
        let sep_x = a.x + a.w <= b.x + 0.01 || b.x + b.w <= a.x + 0.01;
        let sep_y = a.y + a.h <= b.y + 0.01 || b.y + b.h <= a.y + 0.01;
        assert!(sep_x || sep_y, "rects overlapped: {a:?} vs {b:?}");
    }

    #[test]
    fn computes_non_overlapping_rects_for_all_bar_positions() {
        for chrome_pos in ["top", "bottom"] {
            for sb_pos in ["left", "right", "hidden"] {
                for sb_panel in [false, true] {
                    for ai_open in [false, true] {
                        let cfg = LayoutConfig {
                            chrome_position: chrome_pos.into(),
                            sidebar_position: sb_pos.into(),
                            ..LayoutConfig::default()
                        };
                        let r = compute_shell_rects(1360.0, 860.0, &cfg, sb_panel, ai_open);
                        assert_no_overlap(r.chrome, r.tab);
                        if cfg.sidebar_visible() {
                            assert_no_overlap(r.chrome, r.sidebar);
                            assert_no_overlap(r.sidebar, r.tab);
                        }
                        if ai_open {
                            assert_no_overlap(r.chrome, r.ai_panel);
                            assert_no_overlap(r.tab, r.ai_panel);
                            if cfg.sidebar_visible() {
                                assert_no_overlap(r.sidebar, r.ai_panel);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn sanitize_preserves_required_controls_and_validates_hex() {
        let mut cfg = LayoutConfig {
            chrome_position: "diagonal".into(),
            sidebar_position: "nowhere".into(),
            surface_theme: "neon_invalid".into(),
            accent: "#ZZ1234".into(),
            toolbar_order: vec!["menu".into(), "bogus".into()],
            hidden_controls: vec!["omnibox".into(), "menu".into(), "ai".into(), "ai".into()],
            ..LayoutConfig::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.chrome_position, "top");
        assert_eq!(cfg.sidebar_position, "left");
        assert_eq!(cfg.surface_theme, "graphite");
        assert_eq!(cfg.accent, "crimson");
        assert_eq!(cfg.hidden_controls, vec!["ai".to_string()]);
        assert!(cfg.toolbar_order.contains(&"omnibox".to_string()));
        assert_eq!(cfg.toolbar_order.len(), DEFAULT_TOOLBAR_ORDER.len());

        cfg.accent = "#38BDF8".into();
        cfg.sanitize();
        assert_eq!(resolve_accent_hex(&cfg.accent), "#38bdf8");
    }

    #[test]
    fn all_templates_sanitize_cleanly() {
        for name in ["default", "shift", "minimal", "bottom", "right_desk"] {
            let tpl = LayoutConfig::from_template(name).expect("valid template");
            let mut copy = tpl.clone();
            copy.sanitize();
            assert_eq!(tpl, copy, "template {name} should already be sanitized");
        }
        assert!(LayoutConfig::from_template("unknown").is_none());
    }
}
