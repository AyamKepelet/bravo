# Embed Windows WebView2 instead of writing a custom Rust engine

Bravo renders web pages through Windows's shared WebView2 runtime (`tao` + `wry`) rather than building a custom HTML/CSS/JS engine or embedding Servo. We chose this so modern websites (YouTube, Gmail, SPAs) work reliably on day one while keeping Bravo's own binary tiny and Windows-only; RAM savings come from dropping Brave's background services, sleeping inactive tabs, and blocking ads/trackers rather than reimplementing Blink and V8.

## Considered Options

- **Custom pure-Rust engine**: Ultra-low RAM, but cannot render modern JavaScript-heavy websites.
- **Servo**: True Rust engine, but multi-GB build complexity and incomplete daily-driver web compatibility.
