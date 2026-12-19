package com.bravo.browser;

import java.io.UnsupportedEncodingException;
import java.net.URI;
import java.net.URLEncoder;
import java.util.Locale;

/**
 * Address-bar URL resolution, tracking-parameter stripping, and host helpers.
 * Mirrors desktop Bravo's src/url_util.rs.
 */
public final class UrlUtil {
    public static final String NEWTAB_URL = "bravo://newtab";
    public static final String NEWTAB_BASE_URL = "https://bravo.local/newtab";

    private UrlUtil() {}

    public static String resolveInput(String raw) {
        if (raw == null) return NEWTAB_URL;
        String trimmed = raw.trim();
        if (trimmed.isEmpty() || NEWTAB_URL.equalsIgnoreCase(trimmed)) {
            return NEWTAB_URL;
        }
        String lower = trimmed.toLowerCase(Locale.US);
        if (lower.startsWith("http://") || lower.startsWith("https://")) {
            return stripTrackingParams(trimmed);
        }

        boolean noSpaces = true;
        for (int i = 0; i < trimmed.length(); i++) {
            if (Character.isWhitespace(trimmed.charAt(i))) {
                noSpaces = false;
                break;
            }
        }
        boolean looksLikeHost = lower.startsWith("localhost")
                || lower.startsWith("127.0.0.1")
                || (trimmed.contains(".") && !trimmed.startsWith(".") && !trimmed.endsWith("."));

        if (noSpaces && looksLikeHost) {
            String candidate = "https://" + trimmed;
            if (extractHost(candidate) != null) {
                return stripTrackingParams(candidate);
            }
        }

        try {
            String encoded = URLEncoder.encode(trimmed, "UTF-8");
            return "https://search.brave.com/search?q=" + encoded;
        } catch (UnsupportedEncodingException e) {
            return "https://search.brave.com/search?q=" + trimmed.replace(" ", "+");
        }
    }

    public static String stripTrackingParams(String raw) {
        if (raw == null) return "";
        int qIdx = raw.indexOf('?');
        if (qIdx < 0) return raw;
        String lowerScheme = raw.toLowerCase(Locale.US);
        if (!lowerScheme.startsWith("http://") && !lowerScheme.startsWith("https://")) {
            return raw;
        }

        int hashIdx = raw.indexOf('#', qIdx);
        String beforeQuery = raw.substring(0, qIdx);
        String query = hashIdx >= 0 ? raw.substring(qIdx + 1, hashIdx) : raw.substring(qIdx + 1);
        String fragment = hashIdx >= 0 ? raw.substring(hashIdx) : "";

        if (query.isEmpty()) return raw;

        String[] parts = query.split("&");
        StringBuilder kept = new StringBuilder();
        boolean strippedAny = false;
        for (String part : parts) {
            if (part.isEmpty()) continue;
            int eq = part.indexOf('=');
            String key = (eq >= 0 ? part.substring(0, eq) : part).toLowerCase(Locale.US);
            if (isTrackingKey(key)) {
                strippedAny = true;
                continue;
            }
            if (kept.length() > 0) kept.append('&');
            kept.append(part);
        }
        if (!strippedAny) return raw;
        if (kept.length() == 0) {
            return beforeQuery + fragment;
        }
        return beforeQuery + "?" + kept + fragment;
    }

    private static boolean isTrackingKey(String lowerKey) {
        return lowerKey.startsWith("utm_")
                || "fbclid".equals(lowerKey)
                || "gclid".equals(lowerKey)
                || "dclid".equals(lowerKey)
                || "msclkid".equals(lowerKey)
                || "mc_cid".equals(lowerKey)
                || "mc_eid".equals(lowerKey);
    }

    public static String extractHost(String raw) {
        if (raw == null || raw.isEmpty()) return null;
        try {
            URI uri = URI.create(raw);
            String host = uri.getHost();
            if (host != null && !host.isEmpty()) {
                return host.toLowerCase(Locale.US);
            }
        } catch (IllegalArgumentException ignored) {
        }
        // Fallback for URLs with unencoded characters in query/path
        int schemeEnd = raw.indexOf("://");
        if (schemeEnd < 0) return null;
        int hostStart = schemeEnd + 3;
        int end = raw.length();
        for (int i = hostStart; i < raw.length(); i++) {
            char c = raw.charAt(i);
            if (c == '/' || c == '?' || c == '#' || c == ':') {
                end = i;
                break;
            }
        }
        if (end <= hostStart) return null;
        String host = raw.substring(hostStart, end).toLowerCase(Locale.US);
        int at = host.lastIndexOf('@');
        if (at >= 0) host = host.substring(at + 1);
        return host.isEmpty() ? null : host;
    }

    public static String displayHost(String url) {
        if (url == null || url.isEmpty() || NEWTAB_URL.equals(url) || url.startsWith(NEWTAB_BASE_URL)) {
            return "";
        }
        String host = extractHost(url);
        if (host == null) return url;
        if (host.startsWith("www.")) return host.substring(4);
        if (host.startsWith("m.")) return host.substring(2);
        return host;
    }

    public static String escapeHtml(String s) {
        if (s == null) return "";
        return s.replace("&", "&amp;")
                .replace("<", "&lt;")
                .replace(">", "&gt;")
                .replace("\"", "&quot;")
                .replace("'", "&#39;");
    }
}
