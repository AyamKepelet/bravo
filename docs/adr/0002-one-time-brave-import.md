# One-time read-only import from Brave into an isolated Profile

Bravo copies Brave's `Bookmarks` and `History` once into its own isolated **Profile** instead of sharing Brave's live `User Data` directory or syncing continuously. Sharing a live Chromium profile across two browser processes risks database locks and corruption, and Brave's cookies and `Login Data` are encrypted to `brave.exe` (DPAPI / App-Bound Encryption), so Bravo owns its own storage after import.

## Considered Options

- **Live read-only sync**: Keeps Brave bookmarks/history mirrored continuously, but couples Bravo permanently to Brave's on-disk schema.
- **Direct profile sharing**: Would break when both browsers run at once and cannot safely decrypt Brave's bound credentials.
