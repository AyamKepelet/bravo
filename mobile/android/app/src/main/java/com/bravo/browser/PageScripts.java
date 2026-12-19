package com.bravo.browser;

import java.util.List;

/**
 * Page-level scripts (YouTube Shield + Reader Mode) and Speed Dial HTML renderer.
 */
public final class PageScripts {
    private PageScripts() {}

    public static String accentHex(String accent) {
        if ("cyan".equals(accent)) return "#00E5FF";
        if ("violet".equals(accent)) return "#A855F7";
        if ("lime".equals(accent)) return "#84CC16";
        if ("amber".equals(accent)) return "#F59E0B";
        return "#FA1E4E";
    }

    public static int accentColorInt(String accent) {
        if ("cyan".equals(accent)) return 0xFF00E5FF;
        if ("violet".equals(accent)) return 0xFFA855F7;
        if ("lime".equals(accent)) return 0xFF84CC16;
        if ("amber".equals(accent)) return 0xFFF59E0B;
        return 0xFFFA1E4E;
    }

    public static String buildYouTubeShieldScript(boolean enabled) {
        return "window.__bravoShieldEnabled = " + (enabled ? "true" : "false") + ";\n"
                + "(function() {\n"
                + "  if (window.__bravoYtInit) return;\n"
                + "  const host = (location.hostname || '').toLowerCase();\n"
                + "  if (host !== 'youtube.com' && !host.endsWith('.youtube.com')) return;\n"
                + "  window.__bravoYtInit = true;\n"
                + "  const stripAds = (obj) => {\n"
                + "    if (!obj || typeof obj !== 'object') return false;\n"
                + "    let hit = false;\n"
                + "    if ('adPlacements' in obj) { delete obj.adPlacements; hit = true; }\n"
                + "    if ('playerAds' in obj) { delete obj.playerAds; hit = true; }\n"
                + "    if ('adSlots' in obj) { delete obj.adSlots; hit = true; }\n"
                + "    if (obj.playerResponse && typeof obj.playerResponse === 'object') {\n"
                + "      if (stripAds(obj.playerResponse)) hit = true;\n"
                + "    }\n"
                + "    return hit;\n"
                + "  };\n"
                + "  try {\n"
                + "    const origParse = JSON.parse;\n"
                + "    JSON.parse = function(t, r) {\n"
                + "      const d = origParse.call(this, t, r);\n"
                + "      if (window.__bravoShieldEnabled && d && typeof d === 'object') stripAds(d);\n"
                + "      return d;\n"
                + "    };\n"
                + "    const origJson = Response.prototype.json;\n"
                + "    Response.prototype.json = function() {\n"
                + "      return origJson.call(this).then((d) => {\n"
                + "        if (window.__bravoShieldEnabled && d && typeof d === 'object') stripAds(d);\n"
                + "        return d;\n"
                + "      });\n"
                + "    };\n"
                + "  } catch (_) {}\n"
                + "  const CSS_ID = '__bravo_yt_shield_css';\n"
                + "  const applyCss = () => {\n"
                + "    const ex = document.getElementById(CSS_ID);\n"
                + "    if (!window.__bravoShieldEnabled) { if (ex) ex.remove(); return; }\n"
                + "    if (ex || !document.head) return;\n"
                + "    const s = document.createElement('style');\n"
                + "    s.id = CSS_ID;\n"
                + "    s.textContent = '#player-ads,#masthead-ad,ytd-ad-slot-renderer,ytm-promoted-sparkles-web-renderer,ytm-promoted-video-renderer,ad-slot-renderer,.ytp-ad-overlay-container,.ytp-ad-message-container,.ytp-ad-image-overlay{display:none!important;}';\n"
                + "    document.head.appendChild(s);\n"
                + "  };\n"
                + "  let wasInAd = false, prevMuted = false;\n"
                + "  const tick = () => {\n"
                + "    applyCss();\n"
                + "    const player = document.querySelector('#movie_player');\n"
                + "    if (!player) return;\n"
                + "    const video = player.querySelector('video.html5-main-video') || player.querySelector('video');\n"
                + "    if (!video) return;\n"
                + "    const adActive = player.classList.contains('ad-showing') && Boolean(player.querySelector('.ytp-ad-player-overlay,.ytp-ad-player-overlay-layout,.ytp-ad-text,.ytp-skip-ad-button,.ytp-ad-skip-button-modern'));\n"
                + "    if (window.__bravoShieldEnabled && adActive) {\n"
                + "      if (!wasInAd) { wasInAd = true; prevMuted = video.muted; }\n"
                + "      const skip = player.querySelector('.ytp-skip-ad-button,.ytp-ad-skip-button,.ytp-ad-skip-button-modern');\n"
                + "      if (skip) { skip.click(); }\n"
                + "      else if (isFinite(video.duration) && video.duration > 0 && video.duration < 180) {\n"
                + "        video.muted = true; video.playbackRate = 16;\n"
                + "        if (video.currentTime < video.duration - 0.15) video.currentTime = video.duration - 0.1;\n"
                + "      }\n"
                + "      return;\n"
                + "    }\n"
                + "    if (wasInAd) {\n"
                + "      wasInAd = false; video.playbackRate = 1; video.muted = prevMuted;\n"
                + "      if (video.paused) video.play().catch(() => {});\n"
                + "    }\n"
                + "  };\n"
                + "  applyCss();\n"
                + "  setInterval(tick, 300);\n"
                + "})();";
    }

    public static final String TOGGLE_READER_MODE_JS = "(function() {\n"
            + "  const ID = '__bravo_reader_overlay';\n"
            + "  const ex = document.getElementById(ID);\n"
            + "  if (ex) { ex.remove(); document.documentElement.style.overflow = ''; return; }\n"
            + "  const pickRoot = () => {\n"
            + "    const d = document.querySelector('article, main, [role=\"main\"]');\n"
            + "    if (d && (d.innerText || '').trim().length > 200) return d;\n"
            + "    let best = document.body, score = 0;\n"
            + "    document.querySelectorAll('div, section').forEach((el) => {\n"
            + "      const ps = el.querySelectorAll(':scope > p');\n"
            + "      if (ps.length >= 2) {\n"
            + "        let n = 0; ps.forEach((p) => { n += (p.innerText || '').trim().length; });\n"
            + "        if (n > score) { score = n; best = el; }\n"
            + "      }\n"
            + "    });\n"
            + "    return best;\n"
            + "  };\n"
            + "  const root = pickRoot(); if (!root) return;\n"
            + "  const title = (document.querySelector('h1') && document.querySelector('h1').innerText.trim()) || document.title || location.hostname;\n"
            + "  const blocks = [];\n"
            + "  root.querySelectorAll('h1,h2,h3,h4,p,ul,ol,blockquote,pre').forEach((el) => {\n"
            + "    if (el.closest('nav,header,footer,aside,[aria-hidden=\"true\"]')) return;\n"
            + "    if (el.parentElement && el.parentElement.closest('blockquote,ul,ol,pre')) return;\n"
            + "    if ((el.innerText || '').trim().length < 2) return;\n"
            + "    const c = el.cloneNode(true);\n"
            + "    c.querySelectorAll('script,style,iframe,button,svg,form,input').forEach((n) => n.remove());\n"
            + "    c.removeAttribute('style'); c.removeAttribute('class');\n"
            + "    blocks.push(c.outerHTML);\n"
            + "  });\n"
            + "  const ov = document.createElement('div');\n"
            + "  ov.id = ID;\n"
            + "  ov.style.cssText = 'position:fixed;inset:0;z-index:2147483647;background:#161618;color:#ececee;overflow-y:auto;-webkit-overflow-scrolling:touch;';\n"
            + "  const sh = ov.attachShadow({ mode: 'open' });\n"
            + "  let fs = 18, serif = false;\n"
            + "  sh.innerHTML = '<style>*{box-sizing:border-box}.bar{position:sticky;top:0;display:flex;align-items:center;gap:8px;padding:10px 14px;background:#222225;border-bottom:1px solid rgba(255,255,255,0.1);font:14px system-ui,sans-serif}.t{flex:1;color:#a0a0a8;font-weight:600}button{border:1px solid rgba(255,255,255,0.14);background:#2a2a2e;color:#ececee;padding:6px 12px;border-radius:8px;font-size:13px}article{max-width:680px;margin:24px auto 72px;padding:0 18px;font:18px/1.7 system-ui,sans-serif;color:#ececee}article.serif{font-family:Georgia,serif}h1{font-size:1.6em;line-height:1.25;margin:0 0 16px;color:#fff}h2,h3{margin:22px 0 10px;color:#fff}p,ul,ol,blockquote,pre{margin:0 0 16px}a{color:#7cc4ff}blockquote{border-left:3px solid #fa1e4e;padding-left:14px;color:#c9c9d1}pre{background:#222225;padding:12px;border-radius:8px;overflow-x:auto;font-size:0.85em}</style>' +\n"
            + "    '<div class=\"bar\"><span class=\"t\">Reader Mode</span><button id=\"dec\">A-</button><button id=\"inc\">A+</button><button id=\"fnt\">Serif</button><button id=\"cls\">Done</button></div>' +\n"
            + "    '<article id=\"art\"><h1 id=\"rt\"></h1><div id=\"rb\"></div></article>';\n"
            + "  sh.getElementById('rt').textContent = title;\n"
            + "  sh.getElementById('rb').innerHTML = blocks.length ? blocks.join('\\n') : '<p>No readable article text found on this page.</p>';\n"
            + "  const art = sh.getElementById('art');\n"
            + "  sh.getElementById('dec').onclick = () => { fs = Math.max(14, fs - 2); art.style.fontSize = fs + 'px'; };\n"
            + "  sh.getElementById('inc').onclick = () => { fs = Math.min(28, fs + 2); art.style.fontSize = fs + 'px'; };\n"
            + "  const fnt = sh.getElementById('fnt');\n"
            + "  fnt.onclick = () => { serif = !serif; art.classList.toggle('serif', serif); fnt.textContent = serif ? 'Sans' : 'Serif'; };\n"
            + "  sh.getElementById('cls').onclick = () => { ov.remove(); document.documentElement.style.overflow = ''; };\n"
            + "  document.documentElement.style.overflow = 'hidden';\n"
            + "  document.body.appendChild(ov);\n"
            + "})();";

    public static String renderSpeedDialHtml(
            List<ProfileDb.Bookmark> bookmarks,
            String accent,
            boolean isPrivate,
            long blockedCount,
            String logoDataUri
    ) {
        String hex = accentHex(accent);
        StringBuilder tiles = new StringBuilder();
        if (bookmarks == null || bookmarks.isEmpty()) {
            tiles.append("<div class=\"empty\">No bookmarks yet. Tap the menu and star any site to pin it here.</div>");
        } else {
            int max = Math.min(bookmarks.size(), 12);
            for (int i = 0; i < max; i++) {
                ProfileDb.Bookmark b = bookmarks.get(i);
                String url = UrlUtil.escapeHtml(b.url);
                String titleRaw = (b.title == null || b.title.isEmpty()) ? UrlUtil.displayHost(b.url) : b.title;
                String title = UrlUtil.escapeHtml(titleRaw);
                String host = UrlUtil.displayHost(b.url);
                char initial = (!host.isEmpty() ? host : titleRaw).isEmpty()
                        ? 'B'
                        : Character.toUpperCase((!host.isEmpty() ? host : titleRaw).charAt(0));
                tiles.append("<a class=\"tile\" href=\"").append(url).append("\">")
                        .append("<span class=\"ic\">").append(initial).append("</span>")
                        .append("<span class=\"nm\">").append(title).append("</span></a>");
            }
        }
        String badge = isPrivate ? "Private Tab" : "Shield blocked " + blockedCount;
        return "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">"
                + "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1,maximum-scale=1\">"
                + "<title>New Tab</title><style>"
                + ":root{--accent:" + hex + ";}"
                + "*{box-sizing:border-box;margin:0;padding:0;-webkit-tap-highlight-color:transparent;}"
                + "body{min-height:100vh;background:radial-gradient(420px 240px at 50% 0%,color-mix(in srgb,var(--accent) 14%,transparent),transparent 72%),#161618;color:#ececee;font:15px/1.45 system-ui,-apple-system,sans-serif;padding:42px 18px 36px;display:flex;flex-direction:column;align-items:center;}"
                + ".brand{display:flex;align-items:center;gap:12px;margin-bottom:10px;}"
                + ".brand img{width:44px;height:44px;object-fit:contain;}"
                + "h1{font-size:30px;font-weight:800;letter-spacing:-0.02em;}"
                + ".pill{font-size:12px;font-weight:700;color:var(--accent);background:color-mix(in srgb,var(--accent) 16%,transparent);border:1px solid color-mix(in srgb,var(--accent) 42%,transparent);padding:4px 11px;border-radius:99px;margin-bottom:24px;}"
                + "form{width:100%;max-width:480px;margin-bottom:28px;}"
                + ".box{display:flex;align-items:center;gap:10px;height:48px;padding:0 16px;border-radius:24px;background:#2a2a2e;border:1px solid rgba(255,255,255,0.10);}"
                + ".box:focus-within{border-color:var(--accent);}"
                + "input{flex:1;height:100%;border:none;background:transparent;color:#ececee;font-size:15px;outline:none;}"
                + "input::placeholder{color:#a0a0a8;}"
                + ".grid{width:100%;max-width:480px;display:grid;grid-template-columns:repeat(4,1fr);gap:14px;}"
                + "a.tile{display:flex;flex-direction:column;align-items:center;gap:7px;text-decoration:none;color:#ececee;padding:4px;}"
                + ".ic{width:54px;height:54px;border-radius:16px;background:#2a2a2e;border:1px solid rgba(255,255,255,0.08);display:grid;place-items:center;font-size:20px;font-weight:800;color:var(--accent);}"
                + "a.tile:active .ic{background:#333338;border-color:var(--accent);}"
                + ".nm{font-size:12px;color:#a0a0a8;text-align:center;max-width:78px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;}"
                + ".empty{grid-column:1/-1;text-align:center;color:#a0a0a8;font-size:13.5px;padding:14px 8px;}"
                + "</style></head><body>"
                + "<div class=\"brand\">"
                + (logoDataUri != null && !logoDataUri.isEmpty() ? "<img src=\"" + logoDataUri + "\" alt=\"Bravo\">" : "")
                + "<h1>Bravo</h1></div>"
                + "<div class=\"pill\">" + UrlUtil.escapeHtml(badge) + "</div>"
                + "<form id=\"sf\"><div class=\"box\"><input id=\"q\" type=\"search\" placeholder=\"Search with Brave or enter address\" autocomplete=\"off\"></div></form>"
                + "<div class=\"grid\">" + tiles + "</div>"
                + "<script>"
                + "document.getElementById('sf').addEventListener('submit',function(e){e.preventDefault();"
                + "var q=document.getElementById('q').value.trim();if(!q)return;"
                + "if(/^https?:\\/\\//i.test(q)){location.href=q;return;}"
                + "var host=!/\\s/.test(q)&&(q.indexOf('localhost')===0||q.indexOf('127.0.0.1')===0||(q.indexOf('.')>0&&q.charAt(q.length-1)!=='.'));"
                + "location.href=host?('https://'+q):('https://search.brave.com/search?q='+encodeURIComponent(q));});"
                + "</script></body></html>";
    }
}
