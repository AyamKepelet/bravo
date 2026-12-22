# Bravo Design System

## Identity & Dials
- **Subject**: Lightweight desktop browser built in Rust for low RAM, clean readability, and fast tab scanning.
- **Dials**: ENERGY 1 (calm neutral graphite surfaces), RHYTHM 2 (clear 3-band top chrome plus collapsible sidebar), MOTION 1 (crisp 120ms state feedback, zero decorative bounce, `prefers-reduced-motion` respected).

## Palette (Named Tokens)
- `--frame: #161618` — Tab strip, sidebar rail, omnibox trough, and New Tab canvas (neutral greys so page content and favicons carry the colour).
- `--toolbar: #2a2a2e` — Active tab, navigation toolbar, bookmarks bar, and popup surface (the active tab matches the toolbar so the selected page reads as connected).
- `--tab-hover: #222225` — Subtle hover state for inactive tabs and bookmark items.
- `--omnibox-focus: #111113` — Focused omnibox surface for clear input contrast.
- `--sep: #3a3a40` — Thin vertical tab separators (`1px x 14px`) between inactive tabs.
- `--border: rgba(255,255,255,0.08)` — Soft structural hairlines separating chrome from web content.
- `--text: #ececee` — High-contrast primary labels and titles.
- `--muted: #a0a0a8` — Secondary URLs, shortcuts, and inactive tab titles (meets 4.5:1 contrast on `#2a2a2e`).
- `--accent: #fa1e4e` — Reserved for focus rings, the omnibox focus border, the active sidebar rail item, and primary buttons (switchable to Cyan `#00e5ff`, Violet `#a855f7`, Lime `#84cc16`, Amber `#f59e0b`).

## Typography
- **Chrome & UI**: `"Segoe UI Variable", "Segoe UI", system-ui, sans-serif` — native Windows legibility at 12-13.5px.
- **Reader Mode**: `"Segoe UI"` / `Georgia` toggle, 720px max measure, 1.75 line-height.

## Surface Themes & Customization
- **4 Surface Themes**: `graphite` (default `#161618` / `#2a2a2e`), `oled` (`#000000` / `#131316`), `midnight` (`#0f141e` / `#1b2333`), and `light` (`#e3e6ec` / `#f7f8fa`).
- **Accent**: 5 presets (`crimson`, `cyan`, `violet`, `lime`, `amber`) plus any custom `#rrggbb` hex picker value.
- **Modular Shell**: Top or Bottom **Chrome Bar** (`114px`/`84px` comfortable, `98px`/`72px` compact), Left, Right, or Hidden 52px **Sidebar Rail** (320px when a panel is open), opposite-edge **Ask AI** panel, drag-and-drop toolbar ordering, optional control visibility chips, **Spaces** with isolated logins, and **Pinned Web Apps** dock.
- **Geometry**: Switchable corner radius (`sharp` 4px, `balanced` 8px, `pill` 13px), inline SVG icons only, distinct hover/focus states on every control.
