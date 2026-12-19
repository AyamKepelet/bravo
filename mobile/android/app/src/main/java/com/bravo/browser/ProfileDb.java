package com.bravo.browser;

import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;

import java.util.ArrayList;
import java.util.List;

/**
 * Local SQLite storage for bookmarks, history, downloads, tab groups, session tabs, and settings.
 */
public final class ProfileDb extends SQLiteOpenHelper {
    private static final String DB_NAME = "bravo_mobile.db";
    private static final int DB_VERSION = 1;

    public static final class Bookmark {
        public final String url;
        public final String title;

        public Bookmark(String url, String title) {
            this.url = url;
            this.title = title;
        }
    }

    public static final class HistoryItem {
        public final String url;
        public final String title;
        public final int visitCount;

        public HistoryItem(String url, String title, int visitCount) {
            this.url = url;
            this.title = title;
            this.visitCount = visitCount;
        }
    }

    public static final class DownloadItem {
        public final long id;
        public final String filename;
        public final String url;
        public final long totalBytes;

        public DownloadItem(long id, String filename, String url, long totalBytes) {
            this.id = id;
            this.filename = filename;
            this.url = url;
            this.totalBytes = totalBytes;
        }
    }

    public static final class TabGroup {
        public long id;
        public String name;
        public String color; // amber | cyan | crimson | violet | emerald
        public boolean collapsed;

        public TabGroup(long id, String name, String color, boolean collapsed) {
            this.id = id;
            this.name = name;
            this.color = color;
            this.collapsed = collapsed;
        }
    }

    public static final class SavedTab {
        public final String url;
        public final String title;
        public final boolean active;
        public final Long groupId;

        public SavedTab(String url, String title, boolean active, Long groupId) {
            this.url = url;
            this.title = title;
            this.active = active;
            this.groupId = groupId;
        }
    }

    public ProfileDb(Context context) {
        super(context, DB_NAME, null, DB_VERSION);
    }

    @Override
    public void onCreate(SQLiteDatabase db) {
        db.execSQL("CREATE TABLE IF NOT EXISTS bookmarks ("
                + "url TEXT PRIMARY KEY, "
                + "title TEXT NOT NULL, "
                + "created_at INTEGER NOT NULL)");
        db.execSQL("CREATE TABLE IF NOT EXISTS history ("
                + "url TEXT PRIMARY KEY, "
                + "title TEXT NOT NULL, "
                + "visit_count INTEGER NOT NULL DEFAULT 1, "
                + "last_visit_at INTEGER NOT NULL)");
        db.execSQL("CREATE TABLE IF NOT EXISTS downloads ("
                + "id INTEGER PRIMARY KEY AUTOINCREMENT, "
                + "filename TEXT NOT NULL, "
                + "url TEXT NOT NULL, "
                + "total_bytes INTEGER NOT NULL DEFAULT 0, "
                + "created_at INTEGER NOT NULL)");
        db.execSQL("CREATE TABLE IF NOT EXISTS tab_groups ("
                + "id INTEGER PRIMARY KEY, "
                + "name TEXT NOT NULL, "
                + "color TEXT NOT NULL, "
                + "collapsed INTEGER NOT NULL DEFAULT 0)");
        db.execSQL("CREATE TABLE IF NOT EXISTS session_tabs ("
                + "position INTEGER PRIMARY KEY, "
                + "url TEXT NOT NULL, "
                + "title TEXT NOT NULL, "
                + "active INTEGER NOT NULL DEFAULT 0, "
                + "group_id INTEGER)");
        db.execSQL("CREATE TABLE IF NOT EXISTS meta ("
                + "key TEXT PRIMARY KEY, "
                + "value TEXT NOT NULL)");
    }

    @Override
    public void onUpgrade(SQLiteDatabase db, int oldVersion, int newVersion) {
        onCreate(db);
    }

    private long nowSecs() {
        return System.currentTimeMillis() / 1000L;
    }

    public String getMeta(String key, String fallback) {
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT value FROM meta WHERE key = ? LIMIT 1", new String[]{key})) {
            if (c.moveToFirst()) return c.getString(0);
        } catch (Exception ignored) {
        }
        return fallback;
    }

    public void setMeta(String key, String value) {
        ContentValues cv = new ContentValues();
        cv.put("key", key);
        cv.put("value", value);
        getWritableDatabase().insertWithOnConflict("meta", null, cv, SQLiteDatabase.CONFLICT_REPLACE);
    }

    public boolean isShieldEnabled() {
        return !"0".equals(getMeta("shield_enabled", "1"));
    }

    public void setShieldEnabled(boolean enabled) {
        setMeta("shield_enabled", enabled ? "1" : "0");
    }

    public String getAccent() {
        return getMeta("accent", "crimson");
    }

    public void setAccent(String accent) {
        setMeta("accent", accent);
    }

    public boolean isBookmarked(String url) {
        if (url == null || url.isEmpty()) return false;
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT 1 FROM bookmarks WHERE url = ? LIMIT 1", new String[]{url})) {
            return c.moveToFirst();
        }
    }

    public void upsertBookmark(String url, String title) {
        if (url == null || url.isEmpty()) return;
        String cleanTitle = (title == null || title.trim().isEmpty()) ? url : title.trim();
        ContentValues cv = new ContentValues();
        cv.put("url", url);
        cv.put("title", cleanTitle);
        cv.put("created_at", nowSecs());
        getWritableDatabase().insertWithOnConflict("bookmarks", null, cv, SQLiteDatabase.CONFLICT_REPLACE);
    }

    public void removeBookmark(String url) {
        getWritableDatabase().delete("bookmarks", "url = ?", new String[]{url});
    }

    public List<Bookmark> listBookmarks(int limit) {
        List<Bookmark> out = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT url, title FROM bookmarks ORDER BY created_at DESC LIMIT ?",
                new String[]{String.valueOf(limit)})) {
            while (c.moveToNext()) {
                out.add(new Bookmark(c.getString(0), c.getString(1)));
            }
        }
        return out;
    }

    public void recordVisit(String url, String title) {
        if (url == null || (!url.startsWith("http://") && !url.startsWith("https://"))) return;
        if (url.startsWith(UrlUtil.NEWTAB_BASE_URL)) return;
        String cleanTitle = (title == null || title.trim().isEmpty()) ? url : title.trim();
        getWritableDatabase().execSQL(
                "INSERT INTO history (url, title, visit_count, last_visit_at) VALUES (?, ?, 1, ?) "
                        + "ON CONFLICT(url) DO UPDATE SET "
                        + "title = CASE WHEN excluded.title != excluded.url THEN excluded.title ELSE history.title END, "
                        + "visit_count = history.visit_count + 1, "
                        + "last_visit_at = excluded.last_visit_at",
                new Object[]{url, cleanTitle, nowSecs()}
        );
    }

    public List<HistoryItem> listHistory(int limit) {
        List<HistoryItem> out = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT url, title, visit_count FROM history ORDER BY last_visit_at DESC LIMIT ?",
                new String[]{String.valueOf(limit)})) {
            while (c.moveToNext()) {
                out.add(new HistoryItem(c.getString(0), c.getString(1), c.getInt(2)));
            }
        }
        return out;
    }

    public void clearHistory() {
        getWritableDatabase().delete("history", null, null);
    }

    public void recordDownload(String filename, String url, long totalBytes) {
        ContentValues cv = new ContentValues();
        cv.put("filename", filename == null ? "download" : filename);
        cv.put("url", url == null ? "" : url);
        cv.put("total_bytes", totalBytes);
        cv.put("created_at", nowSecs());
        getWritableDatabase().insert("downloads", null, cv);
    }

    public List<DownloadItem> listDownloads(int limit) {
        List<DownloadItem> out = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT id, filename, url, total_bytes FROM downloads ORDER BY created_at DESC, id DESC LIMIT ?",
                new String[]{String.valueOf(limit)})) {
            while (c.moveToNext()) {
                out.add(new DownloadItem(c.getLong(0), c.getString(1), c.getString(2), c.getLong(3)));
            }
        }
        return out;
    }

    public void clearDownloads() {
        getWritableDatabase().delete("downloads", null, null);
    }

    public List<SuggestClient.Suggestion> searchLocal(String query, int limit) {
        List<SuggestClient.Suggestion> out = new ArrayList<>();
        String q = query == null ? "" : query.trim();
        SQLiteDatabase db = getReadableDatabase();
        if (q.isEmpty()) {
            try (Cursor c = db.rawQuery(
                    "SELECT url, title FROM history ORDER BY last_visit_at DESC LIMIT ?",
                    new String[]{String.valueOf(limit)})) {
                while (c.moveToNext()) {
                    out.add(new SuggestClient.Suggestion(c.getString(0), c.getString(1), "history"));
                }
            }
            return out;
        }
        String pat = "%" + q + "%";
        try (Cursor c = db.rawQuery(
                "SELECT url, title FROM bookmarks WHERE url LIKE ? OR title LIKE ? ORDER BY created_at DESC LIMIT ?",
                new String[]{pat, pat, String.valueOf(limit)})) {
            while (c.moveToNext()) {
                out.add(new SuggestClient.Suggestion(c.getString(0), c.getString(1), "bookmark"));
            }
        }
        int rem = limit - out.size();
        if (rem > 0) {
            try (Cursor c = db.rawQuery(
                    "SELECT url, title FROM history WHERE (url LIKE ? OR title LIKE ?) "
                            + "AND url NOT IN (SELECT url FROM bookmarks) "
                            + "ORDER BY visit_count DESC, last_visit_at DESC LIMIT ?",
                    new String[]{pat, pat, String.valueOf(rem)})) {
                while (c.moveToNext()) {
                    out.add(new SuggestClient.Suggestion(c.getString(0), c.getString(1), "history"));
                }
            }
        }
        return out;
    }

    public void saveSession(List<SavedTab> tabs, List<TabGroup> groups) {
        SQLiteDatabase db = getWritableDatabase();
        db.beginTransaction();
        try {
            db.delete("session_tabs", null, null);
            db.delete("tab_groups", null, null);
            for (TabGroup g : groups) {
                ContentValues cv = new ContentValues();
                cv.put("id", g.id);
                cv.put("name", g.name);
                cv.put("color", g.color);
                cv.put("collapsed", g.collapsed ? 1 : 0);
                db.insert("tab_groups", null, cv);
            }
            for (int i = 0; i < tabs.size(); i++) {
                SavedTab t = tabs.get(i);
                ContentValues cv = new ContentValues();
                cv.put("position", i);
                cv.put("url", t.url);
                cv.put("title", t.title);
                cv.put("active", t.active ? 1 : 0);
                if (t.groupId != null) cv.put("group_id", t.groupId);
                db.insert("session_tabs", null, cv);
            }
            db.setTransactionSuccessful();
        } finally {
            db.endTransaction();
        }
    }

    public List<TabGroup> loadGroups() {
        List<TabGroup> out = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT id, name, color, collapsed FROM tab_groups ORDER BY id ASC", null)) {
            while (c.moveToNext()) {
                out.add(new TabGroup(c.getLong(0), c.getString(1), c.getString(2), c.getInt(3) != 0));
            }
        }
        return out;
    }

    public List<SavedTab> loadSession() {
        List<SavedTab> out = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT url, title, active, group_id FROM session_tabs ORDER BY position ASC", null)) {
            while (c.moveToNext()) {
                Long gid = c.isNull(3) ? null : c.getLong(3);
                out.add(new SavedTab(c.getString(0), c.getString(1), c.getInt(2) != 0, gid));
            }
        }
        return out;
    }
}
