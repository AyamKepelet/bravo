use std::path::PathBuf;

use serde::Deserialize;
use windows::Win32::Foundation::{HLOCAL, HWND, LocalFree};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_core::{PCWSTR, PWSTR};

use crate::url_util::extract_host;

#[derive(Debug, Clone)]
pub struct ImportedCredential {
    pub host: String,
    pub url: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default = "default_path")]
    pub path: String,
    #[serde(alias = "expirationDate", alias = "expires", default)]
    pub expiration: Option<f64>,
    #[serde(default)]
    pub secure: bool,
    #[serde(alias = "httpOnly", default)]
    pub http_only: bool,
}

fn default_path() -> String {
    "/".to_string()
}

/// Encrypts bytes for the current Windows user with DPAPI.
pub fn encrypt_dpapi(plain: &[u8]) -> Result<Vec<u8>, String> {
    if plain.is_empty() {
        return Ok(Vec::new());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("DPAPI encrypt failed: {e}"))?;
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let encrypted = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
        Ok(encrypted)
    }
}

/// Decrypts bytes previously protected with Windows DPAPI for this user.
pub fn decrypt_dpapi(cipher: &[u8]) -> Result<Vec<u8>, String> {
    if cipher.is_empty() {
        return Ok(Vec::new());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: cipher.len() as u32,
        pbData: cipher.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("DPAPI decrypt failed: {e}"))?;
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let plain = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
        Ok(plain)
    }
}

/// Opens a native Windows file picker for exported Brave cookies (.json) or passwords (.csv).
pub fn pick_login_import_file() -> Option<PathBuf> {
    let filter: Vec<u16> =
        "Brave Exports (*.json;*.csv)\0*.json;*.csv\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title: Vec<u16> = "Import Brave Cookies (.json) or Passwords (.csv)\0"
        .encode_utf16()
        .collect();
    let mut buf = vec![0u16; 1024];

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND::default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn).as_bool() };
    if !ok {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let path_str = String::from_utf16_lossy(&buf[..end]);
    if path_str.is_empty() {
        None
    } else {
        Some(PathBuf::from(path_str))
    }
}

/// Parses Brave's exported Passwords CSV (`name,url,username,password[,note]`).
pub fn parse_brave_passwords_csv(raw: &str) -> Result<Vec<ImportedCredential>, String> {
    let rows = parse_csv_rows(raw);
    if rows.is_empty() {
        return Err("CSV file is empty".to_string());
    }

    let header: Vec<String> = rows[0]
        .iter()
        .map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase())
        .collect();
    let url_idx = header.iter().position(|h| h == "url").ok_or("missing 'url' column")?;
    let user_idx = header
        .iter()
        .position(|h| h == "username")
        .ok_or("missing 'username' column")?;
    let pass_idx = header
        .iter()
        .position(|h| h == "password")
        .ok_or("missing 'password' column")?;

    let mut out = Vec::new();
    for row in rows.iter().skip(1) {
        let Some(url) = row.get(url_idx).map(|s| s.trim()) else {
            continue;
        };
        let Some(username) = row.get(user_idx).map(|s| s.trim()) else {
            continue;
        };
        let Some(password) = row.get(pass_idx) else {
            continue;
        };
        if url.is_empty() || password.is_empty() {
            continue;
        }
        let Some(host) = extract_host(url) else {
            continue;
        };
        out.push(ImportedCredential {
            host,
            url: url.to_string(),
            username: username.to_string(),
            password: password.to_string(),
        });
    }
    Ok(out)
}

/// Parses standard exported cookie JSON (top-level array or `{ "cookies": [...] }`).
pub fn parse_cookies_json(raw: &str) -> Result<Vec<ImportedCookie>, String> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<ImportedCookie>>(trimmed)
            .map_err(|e| format!("invalid cookies JSON array: {e}"))
    } else {
        #[derive(Deserialize)]
        struct Wrapper {
            cookies: Vec<ImportedCookie>,
        }
        serde_json::from_str::<Wrapper>(trimmed)
            .map(|w| w.cookies)
            .map_err(|e| format!("invalid cookies JSON object: {e}"))
    }
}

fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                _ => field.push(c),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrips_secret() {
        let secret = b"super-secret-password-123!";
        let enc = encrypt_dpapi(secret).expect("dpapi encrypt");
        assert_ne!(enc, secret);
        let dec = decrypt_dpapi(&enc).expect("dpapi decrypt");
        assert_eq!(dec, secret);
    }

    #[test]
    fn parses_brave_passwords_csv_with_quotes() {
        let csv = "name,url,username,password,note\nGitHub,https://github.com/login,alice,\"p@ss,word\"\"1\",work\n";
        let creds = parse_brave_passwords_csv(csv).unwrap();
        assert_eq!(creds.len(), 1);
        assert_eq!(creds[0].host, "github.com");
        assert_eq!(creds[0].username, "alice");
        assert_eq!(creds[0].password, "p@ss,word\"1");
    }

    #[test]
    fn parses_cookie_json_array() {
        let json = r#"[{"name":"SID","value":"abc","domain":".youtube.com","path":"/","secure":true,"httpOnly":true}]"#;
        let cookies = parse_cookies_json(json).unwrap();
        assert_eq!(cookies.len(), 1);
        assert_eq!(cookies[0].domain, ".youtube.com");
        assert!(cookies[0].http_only);
    }
}
