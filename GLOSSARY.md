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
The collapsible left vertical strip providing quick access to RAM Saver, Bookmarks, History, **Credential Vault**, **Shield**, and accent presets.
_Avoid_: Left bar, dock, drawer

**Main Menu**:
The top-right hamburger dropdown exposing window, session, zoom, print, find, **Sidebar Rail**, and data-clearing actions.
_Avoid_: Settings menu, burger menu, context menu

**Tab Group**:
A named, color-coded collection of **Tabs** that can be collapsed, expanded, renamed, recolored, or slept together, persisted in Bravo's **Profile**.
_Avoid_: Folder, stack

**Space**:
An isolated browsing environment (e.g., Personal, Work, Study) with its own **Tabs**, **Tab Groups**, **Pinned Apps**, and dedicated WebView2 cookie/login directory.
_Avoid_: Container, profile copy

**Pinned App**:
A dedicated web application (e.g., Gmail, WhatsApp, Discord, GitHub) pinned to a **Space**'s **Sidebar Rail** as a persistent icon separate from regular **Tabs**.
_Avoid_: Shortcut, widget

**Layout Builder**:
Bravo's live browser customization panel (`Ctrl+Shift+B`) for applying **Templates**, moving the **Chrome Bar** (top/bottom) and **Sidebar Rail** (left/right/hidden), toggling or drag-reordering toolbar controls, and choosing surface themes, custom hex accents, density, and corner roundness.
_Avoid_: Theme editor, settings drawer

**Template**:
A 1-click preset bundle of bar positions, density, corner radius, toolbar visibility, and surface theme applied via the **Layout Builder**.
_Avoid_: Skin, preset pack
