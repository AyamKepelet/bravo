# Bravo

A lightweight, Windows-only desktop browser written in Rust that cuts memory usage through tab unloading and request blocking while owning its own local data.

## Language

**Profile**:
Bravo's isolated local storage holding bookmarks, browsing history, and active web sessions.
_Avoid_: User Data, session folder, Brave profile

**Brave Import**:
A one-time, read-only copy of bookmarks and history from an existing local Brave installation into Bravo's **Profile**.
_Avoid_: Sync, live link, migration

**Chrome Bar**:
The thin top interface strip displaying **Tabs**, navigation controls, the address bar, and bookmarks, separate from web page content.
_Avoid_: Toolbar, header, UI layer

**Tab**:
A single browsing slot holding a URL, page title, and lifecycle state (active, background, or **Sleeping Tab**).
_Avoid_: Page, WebView, window

**Sleeping Tab**:
A **Tab** whose underlying web view has been destroyed to reclaim memory while preserving its URL and title until clicked.
_Avoid_: Frozen tab, suspended tab, discarded tab

**Pinned Tab**:
A **Tab** marked to stay awake permanently, exempt from automatic sleeping.
_Avoid_: Locked tab, persistent tab

**Shield**:
Bravo's built-in domain blocker that intercepts and drops ad and tracker subresource requests before they load.
_Avoid_: Adblocker, filter, firewall

**YouTube Shield**:
The YouTube-specific layer of **Shield** that strips ad slots from player responses, hides promoted elements, and skips pre-roll ads on `youtube.com`.
_Avoid_: Ad skipper, YT blocker

**Reader Mode**:
An on-demand reading view that extracts a page's main article content and renders it with adjustable, high-contrast typography.
_Avoid_: Article view, clean mode, text mode

**Credential Vault**:
The DPAPI-encrypted password store inside Bravo's **Profile**, populated from an exported Brave passwords CSV for site autofill.
_Avoid_: Password manager, keychain, Login Data

**Sidebar Rail**:
The collapsible left vertical strip (inspired by Opera GX) providing quick access to GX Control, Bookmarks, History, **Credential Vault**, **Shield**, and accent presets.
_Avoid_: Left bar, dock, drawer

**Main Menu**:
The top-right hamburger dropdown exposing window, session, zoom, print, find, **Sidebar Rail**, and data-clearing actions.
_Avoid_: Settings menu, burger menu, context menu

**Tab Group**:
A named, color-coded collection of **Tabs** that can be collapsed, expanded, renamed, recolored, or slept together, persisted in Bravo's **Profile**.
_Avoid_: Folder, workspace, stack
