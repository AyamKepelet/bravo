use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::layout::{LayoutConfig, PinnedApp, Space};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub kind: String, // "bookmark" or "history"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visit_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadEntry {
    pub id: i64,
    pub filename: String,
    pub url: String,
    pub path: String,
    pub total_bytes: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabGroup {
    pub id: u64,
    pub name: String,
    pub color: String, // "amber" | "cyan" | "crimson" | "violet" | "emerald"
    pub collapsed: bool,
    pub space_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub active: bool,
    pub group_id: Option<u64>,
    pub space_id: u64,
    pub app_id: Option<u64>,
}

pub struct Profile {
    conn: Connection,
    pub webview_data_dir: PathBuf,
    pub is_private: bool,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Profile {
    pub fn default_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("Bravo")
    }

    pub fn open_default() -> Result<Self, String> {
        Self::open(&Self::default_dir())
    }

    pub fn open(dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("failed to create profile dir {}: {e}", dir.display()))?;
        let webview_data_dir = dir.join("webview2");
        std::fs::create_dir_all(&webview_data_dir).map_err(|e| {
            format!(
                "failed to create webview2 dir {}: {e}",
                webview_data_dir.display()
            )
        })?;
        let db_path = dir.join("bravo.db");
        let conn = Connection::open(&db_path)
            .map_err(|e| format!("failed to open {}: {e}", db_path.display()))?;
        let profile = Self {
            conn,
            webview_data_dir,
            is_private: false,
        };
        profile.init_schema()?;
        Ok(profile)
    }

    /// Ephemeral private-window Profile (in-memory DB + temp WebView2 dir).
    pub fn open_private() -> Result<Self, String> {
        let webview_data_dir =
            std::env::temp_dir().join(format!("bravo_private_{}", std::process::id()));
        std::fs::create_dir_all(&webview_data_dir)
            .map_err(|e| format!("failed to create private dir: {e}"))?;
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let profile = Self {
            conn,
            webview_data_dir,
            is_private: true,
        };
        profile.init_schema()?;
        Ok(profile)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Self {
        let conn = Connection::open_in_memory().expect("in-memory sqlite");
        let profile = Self {
            conn,
            webview_data_dir: PathBuf::from("."),
            is_private: false,
        };
        profile.init_schema().expect("init schema");
        profile
    }

    fn init_schema(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA busy_timeout = 5000;
                 CREATE TABLE IF NOT EXISTS bookmarks (
                     url TEXT PRIMARY KEY,
                     title TEXT NOT NULL,
                     folder TEXT NOT NULL DEFAULT '',
                     created_at INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS history (
                     url TEXT PRIMARY KEY,
                     title TEXT NOT NULL,
                     visit_count INTEGER NOT NULL DEFAULT 1,
                     last_visit_at INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS session_tabs (
                     position INTEGER PRIMARY KEY,
                     url TEXT NOT NULL,
                     title TEXT NOT NULL,
                     pinned INTEGER NOT NULL DEFAULT 0,
                     active INTEGER NOT NULL DEFAULT 0,
                     group_id INTEGER,
                     space_id INTEGER NOT NULL DEFAULT 1,
                     app_id INTEGER
                 );
                 CREATE TABLE IF NOT EXISTS tab_groups (
                     id INTEGER PRIMARY KEY,
                     name TEXT NOT NULL,
                     color TEXT NOT NULL,
                     collapsed INTEGER NOT NULL DEFAULT 0,
                     space_id INTEGER NOT NULL DEFAULT 1
                 );
                 CREATE TABLE IF NOT EXISTS spaces (
                     id INTEGER PRIMARY KEY,
                     name TEXT NOT NULL,
                     icon TEXT NOT NULL DEFAULT 'P',
                     color TEXT NOT NULL DEFAULT 'crimson'
                 );
                 CREATE TABLE IF NOT EXISTS pinned_apps (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     space_id INTEGER NOT NULL,
                     name TEXT NOT NULL,
                     url TEXT NOT NULL,
                     position INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE TABLE IF NOT EXISTS meta (
                     key TEXT PRIMARY KEY,
                     value TEXT NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS credentials (
                     host TEXT NOT NULL,
                     username TEXT NOT NULL,
                     url TEXT NOT NULL,
                     password_blob BLOB NOT NULL,
                     PRIMARY KEY (host, username)
                 );
                 CREATE TABLE IF NOT EXISTS downloads (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     filename TEXT NOT NULL,
                     url TEXT NOT NULL,
                     path TEXT NOT NULL,
                     total_bytes INTEGER NOT NULL DEFAULT 0,
                     created_at INTEGER NOT NULL
                 );",
            )
            .map_err(|e| format!("schema init failed: {e}"))?;
        // Migrate older bravo.db that lacked group_id / space_id / app_id.
        let _ = self
            .conn
            .execute("ALTER TABLE session_tabs ADD COLUMN group_id INTEGER", []);
        let _ = self.conn.execute(
            "ALTER TABLE session_tabs ADD COLUMN space_id INTEGER NOT NULL DEFAULT 1",
            [],
        );
        let _ = self
            .conn
            .execute("ALTER TABLE session_tabs ADD COLUMN app_id INTEGER", []);
        let _ = self.conn.execute(
            "ALTER TABLE tab_groups ADD COLUMN space_id INTEGER NOT NULL DEFAULT 1",
            [],
        );
        // Ensure Space 1 ("Personal") always exists for backwards-compatible logins.
        let space_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM spaces", [], |r| r.get(0))
            .unwrap_or(0);
        if space_count == 0 {
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO spaces (id, name, icon, color) VALUES (1, 'Personal', 'P', 'crimson')",
                [],
            );
        }
        Ok(())
    }

    pub fn has_imported_brave(&self) -> bool {
        self.get_meta("brave_imported").as_deref() == Some("1")
    }

    pub fn mark_brave_imported(&self) {
        let _ = self.set_meta("brave_imported", "1");
    }

    pub fn shield_enabled(&self) -> bool {
        self.get_meta("shield_enabled").as_deref() != Some("0")
    }

    pub fn set_shield_enabled(&self, enabled: bool) {
        let _ = self.set_meta("shield_enabled", if enabled { "1" } else { "0" });
    }

    pub fn auto_sleep_enabled(&self) -> bool {
        self.get_meta("auto_sleep_enabled").as_deref() != Some("0")
    }

    pub fn set_auto_sleep_enabled(&self, enabled: bool) {
        let _ = self.set_meta("auto_sleep_enabled", if enabled { "1" } else { "0" });
    }

    pub fn sleep_timeout_secs(&self) -> u64 {
        self.get_meta("sleep_timeout_secs")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&s| (60..=3600).contains(&s))
            .unwrap_or(300)
    }

    pub fn set_sleep_timeout_secs(&self, secs: u64) {
        let clamped = secs.clamp(60, 3600);
        let _ = self.set_meta("sleep_timeout_secs", &clamped.to_string());
    }

    pub fn layout_config(&self) -> LayoutConfig {
        if let Some(raw) = self.get_meta("layout_config") {
            if let Ok(mut cfg) = serde_json::from_str::<LayoutConfig>(&raw) {
                cfg.sanitize();
                return cfg;
            }
        }
        // Upgrade gracefully from legacy accent_color / sidebar_visible keys.
        let mut cfg = LayoutConfig::default();
        if let Some(accent) = self.get_meta("accent_color") {
            cfg.accent = accent;
        }
        if self.get_meta("sidebar_visible").as_deref() == Some("0") {
            cfg.sidebar_position = "hidden".to_string();
        }
        cfg.sanitize();
        cfg
    }

    pub fn set_layout_config(&self, cfg: &LayoutConfig) {
        if let Ok(json) = serde_json::to_string(cfg) {
            let _ = self.set_meta("layout_config", &json);
        }
        let _ = self.set_meta("accent_color", &cfg.accent);
        let _ = self.set_meta(
            "sidebar_visible",
            if cfg.sidebar_visible() { "1" } else { "0" },
        );
    }

    pub fn active_space_id(&self) -> u64 {
        self.get_meta("active_space_id")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&id| id >= 1)
            .unwrap_or(1)
    }

    pub fn set_active_space_id(&self, id: u64) {
        let _ = self.set_meta("active_space_id", &id.max(1).to_string());
    }

    pub fn load_spaces(&self) -> Vec<Space> {
        let mut stmt = match self
            .conn
            .prepare("SELECT id, name, icon, color FROM spaces ORDER BY id ASC")
        {
            Ok(s) => s,
            Err(_) => return vec![default_space()],
        };
        let rows = stmt.query_map([], |r| {
            Ok(Space {
                id: r.get::<_, i64>(0)? as u64,
                name: r.get(1)?,
                icon: r.get(2)?,
                color: r.get(3)?,
            })
        });
        let mut list: Vec<Space> = match rows {
            Ok(iter) => iter.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        };
        if list.is_empty() {
            list.push(default_space());
        }
        list
    }

    pub fn upsert_space(&self, space: &Space) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO spaces (id, name, icon, color) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name, icon = excluded.icon, color = excluded.color",
                params![space.id as i64, space.name, space.icon, space.color],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn delete_space(&self, id: u64) -> Result<(), String> {
        if id == 1 {
            return Err("Default Space cannot be deleted".to_string());
        }
        self.conn
            .execute("DELETE FROM pinned_apps WHERE space_id = ?1", params![id as i64])
            .map_err(|e| e.to_string())?;
        self.conn
            .execute("DELETE FROM spaces WHERE id = ?1", params![id as i64])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn load_pinned_apps(&self) -> Vec<PinnedApp> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, space_id, name, url FROM pinned_apps ORDER BY position ASC, id ASC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| {
            Ok(PinnedApp {
                id: r.get::<_, i64>(0)? as u64,
                space_id: r.get::<_, i64>(1)? as u64,
                name: r.get(2)?,
                url: r.get(3)?,
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn add_pinned_app(&self, space_id: u64, name: &str, url: &str) -> Result<u64, String> {
        let pos: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(position), 0) + 1 FROM pinned_apps WHERE space_id = ?1",
                params![space_id as i64],
                |r| r.get(0),
            )
            .unwrap_or(1);
        self.conn
            .execute(
                "INSERT INTO pinned_apps (space_id, name, url, position) VALUES (?1, ?2, ?3, ?4)",
                params![space_id as i64, name, url, pos],
            )
            .map_err(|e| e.to_string())?;
        Ok(self.conn.last_insert_rowid() as u64)
    }

    pub fn remove_pinned_app(&self, id: u64) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM pinned_apps WHERE id = ?1", params![id as i64])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn get_meta(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
                r.get(0)
            })
            .ok()
    }

    fn set_meta(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn upsert_bookmark(&self, url: &str, title: &str, folder: &str) -> Result<(), String> {
        let clean_title = if title.trim().is_empty() { url } else { title.trim() };
        self.conn
            .execute(
                "INSERT INTO bookmarks (url, title, folder, created_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(url) DO UPDATE SET title = excluded.title, folder = excluded.folder",
                params![url, clean_title, folder, now_secs()],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn remove_bookmark(&self, url: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE url = ?1", params![url])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM bookmarks WHERE url = ?1 LIMIT 1",
                params![url],
                |_| Ok(()),
            )
            .is_ok()
    }

    pub fn list_bookmarks(&self, limit: usize) -> Vec<Bookmark> {
        let mut stmt = match self.conn.prepare(
            "SELECT url, title, folder FROM bookmarks ORDER BY created_at DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(Bookmark {
                url: r.get(0)?,
                title: r.get(1)?,
                folder: r.get(2)?,
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn record_visit(&self, url: &str, title: &str) {
        if self.is_private || (!url.starts_with("http://") && !url.starts_with("https://")) {
            return;
        }
        let clean_title = if title.trim().is_empty() { url } else { title.trim() };
        let _ = self.conn.execute(
            "INSERT INTO history (url, title, visit_count, last_visit_at)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(url) DO UPDATE SET
                 title = CASE WHEN excluded.title != excluded.url THEN excluded.title ELSE history.title END,
                 visit_count = history.visit_count + 1,
                 last_visit_at = excluded.last_visit_at",
            params![url, clean_title, now_secs()],
        );
    }

    pub fn list_history(&self, limit: usize) -> Vec<HistoryEntry> {
        let mut stmt = match self.conn.prepare(
            "SELECT url, title, visit_count FROM history ORDER BY last_visit_at DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(HistoryEntry {
                url: r.get(0)?,
                title: r.get(1)?,
                visit_count: r.get(2)?,
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn clear_history(&self) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM history", [])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn record_download(&self, filename: &str, url: &str, path: &str, total_bytes: i64) {
        if self.is_private {
            return;
        }
        let _ = self.conn.execute(
            "INSERT INTO downloads (filename, url, path, total_bytes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![filename, url, path, total_bytes, now_secs()],
        );
    }

    pub fn list_downloads(&self, limit: usize) -> Vec<DownloadEntry> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, filename, url, path, total_bytes, created_at
             FROM downloads ORDER BY created_at DESC, id DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(DownloadEntry {
                id: r.get(0)?,
                filename: r.get(1)?,
                url: r.get(2)?,
                path: r.get(3)?,
                total_bytes: r.get(4)?,
                created_at: r.get(5)?,
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn clear_downloads(&self) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM downloads", [])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn get_download_path(&self, id: i64) -> Option<String> {
        self.conn
            .query_row(
                "SELECT path FROM downloads WHERE id = ?1 LIMIT 1",
                params![id],
                |r| r.get(0),
            )
            .ok()
    }

    pub fn recent_suggestions(&self, limit: usize) -> Vec<Suggestion> {
        let mut results = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare(
            "SELECT url, title FROM history ORDER BY last_visit_at DESC LIMIT ?1",
        ) {
            if let Ok(rows) = stmt.query_map(params![limit as i64], |r| {
                Ok(Suggestion {
                    url: r.get(0)?,
                    title: r.get(1)?,
                    kind: "history".to_string(),
                })
            }) {
                results.extend(rows.filter_map(Result::ok));
            }
        }
        let rem = limit.saturating_sub(results.len());
        if rem > 0 {
            if let Ok(mut stmt) = self.conn.prepare(
                "SELECT url, title FROM bookmarks
                 WHERE url NOT IN (SELECT url FROM history)
                 ORDER BY created_at DESC LIMIT ?1",
            ) {
                if let Ok(rows) = stmt.query_map(params![rem as i64], |r| {
                    Ok(Suggestion {
                        url: r.get(0)?,
                        title: r.get(1)?,
                        kind: "bookmark".to_string(),
                    })
                }) {
                    results.extend(rows.filter_map(Result::ok));
                }
            }
        }
        results
    }

    pub fn import_history_entry(&self, url: &str, title: &str, visit_count: i64, last_visit_at: i64) {
        let clean_title = if title.trim().is_empty() { url } else { title.trim() };
        let _ = self.conn.execute(
            "INSERT INTO history (url, title, visit_count, last_visit_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(url) DO UPDATE SET
                 visit_count = MAX(history.visit_count, excluded.visit_count),
                 last_visit_at = MAX(history.last_visit_at, excluded.last_visit_at)",
            params![url, clean_title, visit_count.max(1), last_visit_at],
        );
    }

    pub fn search_suggestions(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let pattern = format!("%{q}%");
        let mut results = Vec::new();

        if let Ok(mut stmt) = self.conn.prepare(
            "SELECT url, title FROM bookmarks
             WHERE url LIKE ?1 OR title LIKE ?1
             ORDER BY created_at DESC LIMIT ?2",
        ) {
            if let Ok(rows) = stmt.query_map(params![pattern, limit as i64], |r| {
                Ok(Suggestion {
                    url: r.get(0)?,
                    title: r.get(1)?,
                    kind: "bookmark".to_string(),
                })
            }) {
                results.extend(rows.filter_map(Result::ok));
            }
        }

        let remaining = limit.saturating_sub(results.len());
        if remaining > 0 {
            if let Ok(mut stmt) = self.conn.prepare(
                "SELECT url, title FROM history
                 WHERE (url LIKE ?1 OR title LIKE ?1)
                   AND url NOT IN (SELECT url FROM bookmarks)
                 ORDER BY visit_count DESC, last_visit_at DESC LIMIT ?2",
            ) {
                if let Ok(rows) = stmt.query_map(params![pattern, remaining as i64], |r| {
                    Ok(Suggestion {
                        url: r.get(0)?,
                        title: r.get(1)?,
                        kind: "history".to_string(),
                    })
                }) {
                    results.extend(rows.filter_map(Result::ok));
                }
            }
        }

        results
    }

    pub fn upsert_credential(
        &self,
        host: &str,
        url: &str,
        username: &str,
        password_blob: &[u8],
    ) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO credentials (host, username, url, password_blob)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(host, username) DO UPDATE SET
                     url = excluded.url,
                     password_blob = excluded.password_blob",
                params![host.to_ascii_lowercase(), username, url, password_blob],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Finds a saved credential matching `host` or its parent domain (e.g. `youtube.com`).
    pub fn find_credential_for_host(&self, host: &str) -> Option<(String, Vec<u8>)> {
        let lower = host.to_ascii_lowercase();
        let mut current = lower.as_str();
        loop {
            if let Ok(row) = self.conn.query_row(
                "SELECT username, password_blob FROM credentials WHERE host = ?1 LIMIT 1",
                params![current],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)),
            ) {
                return Some(row);
            }
            match current.find('.') {
                Some(idx) if current[idx + 1..].contains('.') => current = &current[idx + 1..],
                _ => return None,
            }
        }
    }

    pub fn has_credential_for_host(&self, host: &str) -> bool {
        self.find_credential_for_host(host).is_some()
    }

    pub fn save_session(&mut self, tabs: &[SavedTab], groups: &[TabGroup]) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM session_tabs", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM tab_groups", [])
            .map_err(|e| e.to_string())?;
        for g in groups {
            tx.execute(
                "INSERT INTO tab_groups (id, name, color, collapsed, space_id) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    g.id as i64,
                    g.name,
                    g.color,
                    if g.collapsed { 1 } else { 0 },
                    g.space_id as i64,
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        for (i, tab) in tabs.iter().enumerate() {
            tx.execute(
                "INSERT INTO session_tabs (position, url, title, pinned, active, group_id, space_id, app_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    i as i64,
                    tab.url,
                    tab.title,
                    if tab.pinned { 1 } else { 0 },
                    if tab.active { 1 } else { 0 },
                    tab.group_id.map(|id| id as i64),
                    tab.space_id as i64,
                    tab.app_id.map(|id| id as i64),
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn load_groups(&self) -> Vec<TabGroup> {
        let mut stmt = match self
            .conn
            .prepare("SELECT id, name, color, collapsed, space_id FROM tab_groups ORDER BY id ASC")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| {
            Ok(TabGroup {
                id: r.get::<_, i64>(0)? as u64,
                name: r.get(1)?,
                color: r.get(2)?,
                collapsed: r.get::<_, i64>(3)? != 0,
                space_id: r.get::<_, i64>(4).unwrap_or(1).max(1) as u64,
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn load_session(&self) -> Vec<SavedTab> {
        let mut stmt = match self.conn.prepare(
            "SELECT url, title, pinned, active, group_id, space_id, app_id FROM session_tabs ORDER BY position ASC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| {
            Ok(SavedTab {
                url: r.get(0)?,
                title: r.get(1)?,
                pinned: r.get::<_, i64>(2)? != 0,
                active: r.get::<_, i64>(3)? != 0,
                group_id: r.get::<_, Option<i64>>(4)?.map(|v| v as u64),
                space_id: r.get::<_, i64>(5).unwrap_or(1).max(1) as u64,
                app_id: r.get::<_, Option<i64>>(6).ok().flatten().map(|v| v as u64),
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }
}

fn default_space() -> Space {
    Space {
        id: 1,
        name: "Personal".to_string(),
        icon: "P".to_string(),
        color: "crimson".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmarks_history_and_session_roundtrip() {
        let mut p = Profile::open_in_memory();
        p.upsert_bookmark("https://rust-lang.org", "Rust", "Dev")
            .unwrap();
        assert!(p.is_bookmarked("https://rust-lang.org"));
        p.record_visit("https://docs.rs", "Docs.rs");

        let hits = p.search_suggestions("rust", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, "bookmark");

        p.save_session(
            &[
                SavedTab {
                    url: "https://rust-lang.org".into(),
                    title: "Rust".into(),
                    pinned: true,
                    active: false,
                    group_id: Some(1),
                    space_id: 1,
                    app_id: None,
                },
                SavedTab {
                    url: "https://docs.rs".into(),
                    title: "Docs.rs".into(),
                    pinned: false,
                    active: true,
                    group_id: None,
                    space_id: 1,
                    app_id: None,
                },
            ],
            &[TabGroup {
                id: 1,
                name: "Coding".into(),
                color: "cyan".into(),
                collapsed: false,
                space_id: 1,
            }],
        )
        .unwrap();

        let restored = p.load_session();
        let groups = p.load_groups();
        assert_eq!(restored.len(), 2);
        assert!(restored[0].pinned);
        assert_eq!(restored[0].group_id, Some(1));
        assert!(restored[1].active);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "Coding");

        p.record_download("file.zip", "https://example.com/file.zip", "C:\\tmp\\file.zip", 42);
        let dls = p.list_downloads(5);
        assert_eq!(dls.len(), 1);
        assert_eq!(p.get_download_path(dls[0].id).as_deref(), Some("C:\\tmp\\file.zip"));
        assert_eq!(p.get_download_path(9999), None);
    }

    #[test]
    fn spaces_pinned_apps_and_layout_roundtrip() {
        let p = Profile::open_in_memory();
        let spaces = p.load_spaces();
        assert_eq!(spaces.len(), 1);
        assert_eq!(spaces[0].name, "Personal");

        let work = Space {
            id: 2,
            name: "Work".into(),
            icon: "W".into(),
            color: "cyan".into(),
        };
        p.upsert_space(&work).unwrap();
        assert_eq!(p.load_spaces().len(), 2);

        let app_id = p.add_pinned_app(2, "Gmail", "https://mail.google.com").unwrap();
        let apps = p.load_pinned_apps();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, app_id);
        assert_eq!(apps[0].space_id, 2);

        let mut cfg = LayoutConfig::from_template("bottom").unwrap();
        cfg.accent = "#38bdf8".into();
        p.set_layout_config(&cfg);
        assert_eq!(p.layout_config(), cfg);

        assert!(p.delete_space(1).is_err());
        p.delete_space(2).unwrap();
        assert_eq!(p.load_spaces().len(), 1);
        assert!(p.load_pinned_apps().is_empty());
    }
}
