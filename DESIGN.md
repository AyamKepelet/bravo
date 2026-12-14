# Bravo GX Design System

## Identity & Dials
- **Subject**: Desktop power-user browser inspired by Opera GX, built in Rust for low RAM and fast scanning.
- **Dials**: ENERGY 2 (sharp accent framing, quiet dark surfaces), RHYTHM 2 (dense app shell with clear functional bands), MOTION 1 (crisp 120ms state feedback, zero decorative bounce, `prefers-reduced-motion` respected).

## Palette (Named Tokens)
- `--bg-void: #0B0A10` — Outer frame, tab strip trough, Speed Dial canvas (deep obsidian so active chrome pops).
- `--bg-surface: #13111C` — Sidebar rail, panels, cards, bookmarks strip.
- `--bg-elevated: #1C1928` — Active tab, address bar band, hover states.
- `--border-subtle: #2A2538` — Structural 1px grid lines separating chrome bands.
- `--text-primary: #F2F0F7` — High-contrast (>14:1) primary labels and titles.
- `--text-muted: #A9A3BD` — Legible (>6.5:1) secondary URLs, shortcuts, and metadata.
- `--accent: #FA1E4E` — Default GX Crimson focus/active rail accent (switchable to Cyan `#00D8F5`, Violet `#A855F7`, Amber `#F59E0B`).

## Typography
- **Chrome & UI**: `"Chakra Petch", "Segoe UI", system-ui, sans-serif` — geometric gaming-grade character with instant offline fallback to `Segoe UI`.
- **Reader Mode**: `"Segoe UI"` / `Georgia` toggle, 720px max measure, 1.75 line-height.

## Layout & Principles
- **L-shaped App Shell**: 46px collapsible left **Sidebar Rail** (expands to 310px when a panel is open) + 112px top **Chrome Bar** (38px tabs & **Tab Groups** + 44px navigation/address/menu + 30px bookmarks strip).
- **Sharp geometry**: 4px structural corners, 1px hairline accent highlights, inline SVG icons only (no emojis), distinct hover/active/focus/disabled states on every control.
