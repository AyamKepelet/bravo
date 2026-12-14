# Import Brave logins via exported cookies JSON and passwords CSV

Bravo imports user-exported cookies JSON into WebView2's cookie manager and user-exported Brave passwords CSV into a DPAPI-encrypted **Credential Vault** instead of reading Brave's live `Cookies` or `Login Data` files directly. Modern Brave enables Windows App-Bound Encryption (`app_bound_encrypted_key`), which cryptographically binds live session cookies to `brave.exe`; using standard user-initiated exports works reliably without attempting to bypass OS security boundaries.

## Considered Options

- **Direct decryption of Brave's `Cookies` / `Login Data`**: Blocked on Windows by App-Bound Encryption (`v20`) and risks locking Brave's live databases.
- **No login import**: Forces manual re-entry of every account when moving from Brave to Bravo.
