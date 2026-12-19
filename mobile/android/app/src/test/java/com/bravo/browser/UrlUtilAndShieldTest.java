package com.bravo.browser;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public class UrlUtilAndShieldTest {
    @Test
    public void resolvesUrlsSearchesAndStripsTrackers() {
        assertEquals(UrlUtil.NEWTAB_URL, UrlUtil.resolveInput(""));
        assertEquals("https://example.com", UrlUtil.resolveInput("example.com"));
        assertEquals(
                "https://example.com/watch?v=abc",
                UrlUtil.resolveInput("example.com/watch?v=abc&utm_source=x&fbclid=123")
        );
        assertEquals(
                "https://example.com/page#sec",
                UrlUtil.stripTrackingParams("https://example.com/page?utm_medium=social#sec")
        );
        assertEquals(
                "https://search.brave.com/search?q=rust+mobile+browser",
                UrlUtil.resolveInput("rust mobile browser")
        );
    }

    @Test
    public void extractsCleanDisplayHost() {
        assertEquals("youtube.com", UrlUtil.displayHost("https://m.youtube.com/watch?v=123"));
        assertEquals("rust-lang.org", UrlUtil.displayHost("https://www.rust-lang.org/learn"));
        assertEquals("", UrlUtil.displayHost(UrlUtil.NEWTAB_URL));
    }

    @Test
    public void shieldBlocksExactAndSubdomainTrackers() {
        Shield shield = new Shield(true);
        assertTrue(shield.shouldBlock("https://doubleclick.net/pixel.gif"));
        assertTrue(shield.shouldBlock("https://ads.sub.doubleclick.net/js"));
        assertFalse(shield.shouldBlock("https://rust-lang.org/learn"));
        assertFalse(shield.shouldBlock("https://googlevideo.com/videoplayback"));
        assertEquals(2L, shield.getBlockedCount());

        shield.setEnabled(false);
        assertFalse(shield.shouldBlock("https://doubleclick.net/pixel.gif"));
        assertEquals(2L, shield.getBlockedCount());
    }

    @Test
    public void escapesSpeedDialHtmlSafely() {
        String safe = UrlUtil.escapeHtml("<script>alert(\"x\")</script>");
        assertFalse(safe.contains("<script>"));
        assertTrue(safe.contains("&lt;script&gt;"));
    }
}
