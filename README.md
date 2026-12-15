<p align="center">
  <img src="./assets/bravo-logo.png" alt="Bravo Logo" width="110" />
</p>

<h1 align="center">Bravo</h1>

<p align="center">
  A lightweight, low-RAM desktop web browser for Windows written in Rust (<code>tao</code> + <code>wry</code> over Windows WebView2) with automatic tab sleeping, color-coded tab groups, built-in ad and YouTube blocking, live search suggestions, download history, an AI side panel, and local-only data storage.
</p>

## Download & Run

1. Go to the **Releases** page of this repository and download `bravo.exe` (~2.1 MB standalone executable).
2. Double-click `bravo.exe` to launch (no installer required).

**Requirements:** Windows 10 or Windows 11 with Microsoft Edge WebView2 Runtime (pre-installed on modern Windows).

## Features

- **Low-RAM Auto-Sleeping Tabs**: Inactive unpinned tabs without audio automatically unload after 5 minutes to reclaim WebView2 memory, plus a 1-click **Sleep All Inactive Tabs** control in the RAM Saver sidebar. Previous tabs restore as sleeping tabs on relaunch.
- **Color-Coded Tab Groups**: Organize tabs into named, color-coded groups (Amber, Cyan, Crimson, Violet, Emerald) with collapse/expand, rename/recolor, 1-click sleep group, and SQLite persistence.
- **Clean Dark Shell & Favicon Tabs**: Neutral graphite UI with rounded active tabs, live site favicons, fading tab titles, right-click to pin a tab, collapsible left Sidebar Rail (`RAM Saver`, `Bookmarks`, `History`, `Passwords & Cookies`, `Shield`, and 5 Accent Themes), top-site New Tab tiles, right-side **Ask AI** panel, `bravo://downloads`, `bravo://extensions`, and a clean Main Menu.
- **Live Search Suggestions & Arrow-Key Navigation**: Focusing the address bar displays recent history and bookmarks; typing merges local matches with live web autocomplete navigable via `ArrowDown` / `ArrowUp` and `Enter`.
- **Ask AI Side Panel**: Toggle a right-docked Gemini side panel directly beside your active tab (lazy-loaded on first click for 0 MB idle RAM).
- **Downloads & Extensions Pages**: Real WebView2 download tracking on `bravo://downloads` (`Ctrl+J`) with search and Reveal in Folder, plus built-in module toggles and keyboard shortcuts on `bravo://extensions`.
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
