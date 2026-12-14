# Dual-WebView L-shaped layout for the Opera GX Sidebar Rail and Chrome Bar

Bravo renders its **Chrome Bar** (top strip) and **Sidebar Rail** (left vertical strip) as two separate non-overlapping WebView2 child surfaces around the active **Tab** WebView2, expanding the Chrome Bar downward when the **Main Menu**, autocomplete, or **Tab Group** editor opens, and expanding the Sidebar Rail rightward when a slide-out panel opens. Because Win32 WebView2 child windows do not support transparent click-through over sibling WebView2 surfaces, non-overlapping bounds with on-demand expansion avoid z-order flicker while keeping `Sidebar: On | Off` instant and reliable.

## Considered Options

- **Single full-window transparent overlay WebView2**: Breaks mouse/keyboard hit-testing on underlying web content in Win32 WebView2.
- **Hover-triggered Autohide sidebar**: Causes frequent WebView2 resize reflows on accidental cursor edge hits; deferred in favor of explicit `On | Off`.
