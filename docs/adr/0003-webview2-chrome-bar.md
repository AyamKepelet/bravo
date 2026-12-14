# Render the Chrome Bar in a thin WebView2 instead of a native GUI toolkit

Bravo draws its **Chrome Bar** (tab strip, address bar, autocomplete dropdown, bookmarks bar) in a single lightweight WebView2 communicating with Rust over IPC, rather than a pure-Rust GUI toolkit like `egui`. Although this adds ~15–20 MB of baseline memory, it avoids brittle Win32 child-window text/dropdown glue and gives crisp modern browser UI with minimal code—a tiny cost compared to hundreds of megabytes saved by **Sleeping Tabs**.

## Considered Options

- **Pure-Rust GUI (`egui` / `iced`)**: Lower baseline RAM, but heavier layout/input code and awkward integration with native WebView2 child bounds.
