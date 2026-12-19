package com.bravo.browser;

import org.json.JSONArray;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Fetches live search autocomplete terms using standard HttpURLConnection (zero extra libraries).
 */
public final class SuggestClient {
    public static final class Suggestion {
        public final String url;
        public final String title;
        public final String kind; // bookmark | history | search

        public Suggestion(String url, String title, String kind) {
            this.url = url;
            this.title = title;
            this.kind = kind;
        }
    }

    private SuggestClient() {}

    public static List<String> fetchWebSuggestions(String query, int limit) {
        List<String> out = new ArrayList<>();
        if (query == null) return out;
        String trimmed = query.trim();
        if (trimmed.isEmpty() || trimmed.contains("://")) return out;

        HttpURLConnection conn = null;
        try {
            String encoded = URLEncoder.encode(trimmed, "UTF-8");
            URL url = new URL("https://suggestqueries.google.com/complete/search?client=firefox&q=" + encoded);
            conn = (HttpURLConnection) url.openConnection();
            conn.setConnectTimeout(1500);
            conn.setReadTimeout(2000);
            conn.setRequestProperty("User-Agent", "BravoMobile/0.3");
            if (conn.getResponseCode() != 200) return out;

            StringBuilder sb = new StringBuilder();
            try (BufferedReader br = new BufferedReader(
                    new InputStreamReader(conn.getInputStream(), StandardCharsets.UTF_8))) {
                char[] buf = new char[2048];
                int n;
                while ((n = br.read(buf)) > 0 && sb.length() < 65536) {
                    sb.append(buf, 0, n);
                }
            }
            return parseFirefoxSuggestJson(sb.toString(), limit);
        } catch (Exception ignored) {
            return out;
        } finally {
            if (conn != null) conn.disconnect();
        }
    }

    public static List<String> parseFirefoxSuggestJson(String raw, int limit) {
        List<String> out = new ArrayList<>();
        if (raw == null || raw.isEmpty()) return out;
        try {
            JSONArray root = new JSONArray(raw);
            if (root.length() < 2) return out;
            JSONArray terms = root.optJSONArray(1);
            if (terms == null) return out;
            for (int i = 0; i < terms.length() && out.size() < limit; i++) {
                String term = terms.optString(i, "").trim();
                if (!term.isEmpty()) out.add(term);
            }
        } catch (Exception ignored) {
        }
        return out;
    }
}
