# Bravo GX

A lightweight, low-RAM desktop web browser for Windows written in Rust (`tao` + `wry` over Windows WebView2) with an Opera GX inspired interface, automatic tab sleeping, color-coded tab groups, built-in ad and YouTube blocking, and local-only data storage.

## Download & Run

1. Go to the **Releases** page of this repository and download `bravo.exe` (~2.1 MB standalone executable).
2. Double-click `bravo.exe` to launch (no installer required).

**Requirements:** Windows 10 or Windows 11 with Microsoft Edge WebView2 Runtime (pre-installed on modern Windows).

## Features

- **Low-RAM Auto-Sleeping Tabs**: Inactive unpinned tabs without audio automatically unload after 5 minutes to reclaim WebView2 memory, plus a 1-click **Sleep All Inactive Tabs** control in the GX Control sidebar. Previous tabs restore as sleeping tabs on relaunch.
- **Color-Coded Tab Groups**: Organize tabs into named, color-coded groups (Amber, Cyan, Crimson, Violet, Emerald) with collapse/expand, rename/recolor, 1-click sleep group, and SQLite persistence.
- **Opera GX Inspired Shell**: Collapsible left Sidebar Rail (`GX Control`, `Bookmarks`, `History`, `Passwords & Cookies`, `Shield`, and 5 live Accent Themes), Speed Dial New Tab, and a clean Main Menu (`New tab`, `New window`, `New private window`, `Sidebar On/Off`, `Zoom`, `Fullscreen`, `Print`, `Find in page`, `Delete browsing data`).
- **Bravo Shield + YouTube Ad Blocker**: Request-level domain blocking with instant empty `200 OK` stubs plus YouTube player ad stripping, cosmetic hiding, and automatic playback recovery.
- **Reader Mode**: One-click clean reading overlay for web articles with adjustable font size and Sans/Serif toggle.
- **Local-First Brave Migration**:
  - Automatically performs a one-time, read-only import of local Brave `Bookmarks` and `History` into Bravo's isolated SQLite profile (`%LOCALAPPDATA%\Bravo\bravo.db`) without touching or locking Brave.
  - Supports user-initiated import of exported Brave cookies (`.json`) into WebView2 and Brave passwords (`.csv`) encrypted at rest with Windows DPAPI (`Credential Vault`) for 1-click autofill.
- **Private Windows**: Launch isolated ephemeral windows (`Ctrl+Shift+N` or `--private`) that do not record history or persist session data.

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close active tab |
| `Ctrl+N` | New window |
| `Ctrl+Shift+N` | New private window |
| `Ctrl+L` | Focus address bar |
| `Ctrl+R` | Reload page |
| `Ctrl+Tab` | Switch to next tab |
| `Alt+Left` / `Alt+Right` | Back / Forward |
| `Ctrl+F` | Find in page |
| `Ctrl+P` | Print page |
| `F11` | Toggle fullscreen |

## Build from Source

Requires Rust (`stable-x86_64-pc-windows-msvc` or `stable-x86_64-pc-windows-gnu` with MinGW).

```powershell
cargo test
cargo build --release
```

The standalone binary is produced at `target\release\bravo.exe`.

## Privacy

- All browsing data (`bravo.db` and `webview2/`) stays strictly local under `%LOCALAPPDATA%\Bravo`.
- Zero telemetry, zero cloud sync, zero crypto/wallet/AI bloat.
- Imported passwords in the Credential Vault are encrypted to the current Windows user via Windows DPAPI (`CryptProtectData`).

## Architecture Docs

- [GLOSSARY.md](./GLOSSARY.md)
- [DESIGN.md](./DESIGN.md)
- [Architecture Decision Records](./docs/adr/)
