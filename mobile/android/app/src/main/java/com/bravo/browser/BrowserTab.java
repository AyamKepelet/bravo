package com.bravo.browser;

import android.webkit.WebView;

/**
 * In-memory model for one Bravo Mobile tab.
 * When webView == null, the tab is asleep (0 MB WebView RAM) and wakes on tap.
 */
public final class BrowserTab {
    public final long id;
    public String url;
    public String title;
    public boolean isPrivate;
    public boolean desktopMode;
    public Long groupId;
    public int progress;
    public WebView webView;

    public BrowserTab(long id, String url, String title, boolean isPrivate, Long groupId) {
        this.id = id;
        this.url = url;
        this.title = title;
        this.isPrivate = isPrivate;
        this.groupId = groupId;
    }

    public boolean isSleeping() {
        return webView == null;
    }

    public boolean isNewTab() {
        return UrlUtil.NEWTAB_URL.equals(url) || (url != null && url.startsWith(UrlUtil.NEWTAB_BASE_URL));
    }
}
