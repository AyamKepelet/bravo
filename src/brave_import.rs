use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::profile::Profile;

#[derive(Debug, Default, Clone, Copy)]
pub struct ImportSummary {
    pub bookmarks: usize,
    pub history: usize,
}

pub fn default_brave_profile_dir() -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")?;
    let path = PathBuf::from(local_app_data)
        .join("BraveSoftware")
        .join("Brave-Browser")
        .join("User Data")
        .join("Default");
    path.exists().then_some(path)
}

/// One-time read-only copy of Brave's Bookmarks and History into Bravo's Profile.
pub fn import_from_brave(profile: &Profile) -> Result<ImportSummary, String> {
    let Some(brave_dir) = default_brave_profile_dir() else {
        return Err("Brave Default profile not found".to_string());
    };
    import_from_dir(profile, &brave_dir)
}

pub fn import_from_dir(profile: &Profile, brave_dir: &Path) -> Result<ImportSummary, String> {
    let mut summary = ImportSummary::default();

    let bookmarks_path = brave_dir.join("Bookmarks");
    if bookmarks_path.exists() {
        let raw = std::fs::read_to_string(&bookmarks_path)
            .map_err(|e| format!("failed to read Brave Bookmarks: {e}"))?;
        let parsed = parse_brave_bookmarks_json(&raw)?;
        for (url, title, folder) in parsed {
            if profile.upsert_bookmark(&url, &title, &folder).is_ok() {
                summary.bookmarks += 1;
            }
        }
    }

    let history_path = brave_dir.join("History");
    if history_path.exists() {
        summary.history = import_history_db(profile, &history_path)?;
    }

    profile.mark_brave_imported();
    Ok(summary)
}

pub fn parse_brave_bookmarks_json(raw: &str) -> Result<Vec<(String, String, String)>, String> {
    let root: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid Brave Bookmarks JSON: {e}"))?;
    let mut out = Vec::new();
    if let Some(roots) = root.get("roots").and_then(Value::as_object) {
        for (root_name, node) in roots {
            collect_bookmarks(node, root_name, &mut out);
        }
    }
    Ok(out)
}

fn collect_bookmarks(node: &Value, folder: &str, out: &mut Vec<(String, String, String)>) {
    let Some(obj) = node.as_object() else {
        return;
    };
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
    let name = obj.get("name").and_then(Value::as_str).unwrap_or("");

    if kind == "url" {
        if let Some(url) = obj.get("url").and_then(Value::as_str) {
            if url.starts_with("http://") || url.starts_with("https://") {
                out.push((url.to_string(), name.to_string(), folder.to_string()));
            }
        }
        return;
    }

    let next_folder = if name.is_empty() { folder } else { name };
    if let Some(children) = obj.get("children").and_then(Value::as_array) {
        for child in children {
            collect_bookmarks(child, next_folder, out);
        }
    }
}

fn import_history_db(profile: &Profile, history_path: &Path) -> Result<usize, String> {
    // Copy to temp first so we never lock or interfere with a running Brave process.
    let tmp_path = std::env::temp_dir().join(format!(
        "bravo_brave_history_{}.sqlite",
        std::process::id()
    ));
    std::fs::copy(history_path, &tmp_path)
        .map_err(|e| format!("failed to copy Brave History: {e}"))?;

    let result = (|| -> Result<usize, String> {
        let conn = Connection::open_with_flags(&tmp_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("failed to open copied Brave History: {e}"))?;
        let mut stmt = conn
            .prepare(
                "SELECT url, title, visit_count, last_visit_time
                 FROM urls
                 WHERE url LIKE 'http://%' OR url LIKE 'https://%'
                 ORDER BY last_visit_time DESC
                 LIMIT 2000",
            )
            .map_err(|e| format!("failed to query Brave History: {e}"))?;

        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1).unwrap_or_default(),
                    r.get::<_, i64>(2).unwrap_or(1),
                    r.get::<_, i64>(3).unwrap_or(0),
                ))
            })
            .map_err(|e| format!("failed to iterate Brave History: {e}"))?;

        let mut count = 0;
        for row in rows.flatten() {
            // Chrome/Brave timestamps are microseconds since 1601-01-01.
            let unix_secs = (row.3 / 1_000_000) - 11_644_473_600;
            profile.import_history_entry(&row.0, &row.1, row.2, unix_secs.max(0));
            count += 1;
        }
        Ok(count)
    })();

    let _ = std::fs::remove_file(&tmp_path);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_brave_bookmarks() {
        let sample = r#"{
          "roots": {
            "bookmark_bar": {
              "type": "folder",
              "name": "Bookmarks",
              "children": [
                { "type": "url", "name": "Rust", "url": "https://www.rust-lang.org/" },
                {
                  "type": "folder",
                  "name": "Reading",
                  "children": [
                    { "type": "url", "name": "HN", "url": "https://news.ycombinator.com/" },
                    { "type": "url", "name": "JS", "url": "javascript:void(0)" }
                  ]
                }
              ]
            }
          }
        }"#;

        let items = parse_brave_bookmarks_json(sample).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].0, "https://www.rust-lang.org/");
        assert_eq!(items[1].2, "Reading");
    }
}
