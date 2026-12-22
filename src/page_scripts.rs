/// Injected into every Tab WebView at document start.
/// Handles core keyboard shortcuts (gated by an unguessable closure token + isTrusted) and YouTube Shield.
pub fn build_tab_init_script(shield_enabled: bool, ipc_token: &str) -> String {
    let tok_json = serde_json::to_string(ipc_token).unwrap_or_else(|_| "\"\"".to_string());
    let shortcuts = TAB_SHORTCUTS_JS.replace("__BRAVO_TOKEN__", &tok_json);
    format!(
        "window.__bravoShieldEnabled = {};\n{}\n{}\n{}",
        if shield_enabled { "true" } else { "false" },
        shortcuts,
        YOUTUBE_SHIELD_JS,
        FAVICON_JS
    )
}

const FAVICON_JS: &str = r#"
(function() {
  if (window.top !== window) return;
  if (!/^https?:$/.test(location.protocol) || location.hostname === 'bravo.localhost') return;
  let last = '';
  const report = () => {
    const link = document.querySelector('link[rel~="icon"][href], link[rel="apple-touch-icon"][href]');
    let href = location.origin + '/favicon.ico';
    if (link) { try { href = new URL(link.getAttribute('href'), location.href).href; } catch (_) {} }
    if (href !== last) { last = href; try { window.ipc.postMessage('favicon:' + href); } catch (_) {} }
  };
  let t = 0;
  const schedule = () => { clearTimeout(t); t = setTimeout(report, 150); };
  document.addEventListener('DOMContentLoaded', () => {
    report();
    if (document.head) new MutationObserver(schedule).observe(document.head, { childList: true, subtree: true, attributes: true, attributeFilter: ['href', 'rel'] });
  }, { once: true });
  window.addEventListener('load', report, { once: true });
})();
"#;

const TAB_SHORTCUTS_JS: &str = r#"
(function() {
  const TOK = __BRAVO_TOKEN__;
  const send = (action) => { try { window.ipc.postMessage('shortcut:' + TOK + ':' + action); } catch (_) {} };
  window.addEventListener('keydown', (e) => {
    if (!e.isTrusted) return;
    if (e.ctrlKey && e.shiftKey && !e.altKey) {
      const k = e.key.toLowerCase();
      if (k === 'n') { e.preventDefault(); send('new_private_window'); }
      else if (k === 'delete') { e.preventDefault(); send('clear_data'); }
      else if (k === 'b') { e.preventDefault(); send('open_builder'); }
    } else if (e.ctrlKey && !e.shiftKey && !e.altKey) {
      const k = e.key.toLowerCase();
      if (k === 't') { e.preventDefault(); send('new_tab'); }
      else if (k === 'n') { e.preventDefault(); send('new_window'); }
      else if (k === 'w') { e.preventDefault(); send('close_active_tab'); }
      else if (k === 'l') { e.preventDefault(); send('focus_url'); }
      else if (k === 'r') { e.preventDefault(); send('reload'); }
      else if (k === 'p') { e.preventDefault(); send('print'); }
      else if (k === 'f') { e.preventDefault(); send('find'); }
      else if (k === 'j') { e.preventDefault(); send('downloads'); }
      else if (k === 'h') { e.preventDefault(); send('history'); }
      else if (e.key === 'Tab') { e.preventDefault(); send('next_tab'); }
    } else if (e.altKey && !e.ctrlKey) {
      if (e.key === 'ArrowLeft') { e.preventDefault(); send('back'); }
      else if (e.key === 'ArrowRight') { e.preventDefault(); send('forward'); }
    } else if (e.key === 'F11') {
      e.preventDefault();
      send('fullscreen');
    }
  }, true);
})();
"#;

/// YouTube Shield + instant-play helper:
/// - Strips adPlacements/playerAds/adSlots cleanly from ytInitialPlayerResponse & player JSON
/// - Hides promoted feed/overlay ads via CSS
/// - Skips fallback pre-roll ads without touching the real video, then restores audio + triggers instant play
const YOUTUBE_SHIELD_JS: &str = r#"
(function() {
  const host = (location.hostname || '').toLowerCase();
  if (host !== 'youtube.com' && !host.endsWith('.youtube.com')) return;

  let lastIpcAt = 0;
  const notifyBlocked = () => {
    const now = Date.now();
    if (now - lastIpcAt < 1200) return;
    lastIpcAt = now;
    try { window.ipc.postMessage('shield:yt_blocked'); } catch (_) {}
  };

  const stripAds = (obj) => {
    if (!obj || typeof obj !== 'object') return false;
    let hit = false;
    if ('adPlacements' in obj) { delete obj.adPlacements; hit = true; }
    if ('playerAds' in obj) { delete obj.playerAds; hit = true; }
    if ('adSlots' in obj) { delete obj.adSlots; hit = true; }
    if (obj.playerResponse && typeof obj.playerResponse === 'object') {
      if (stripAds(obj.playerResponse)) hit = true;
    }
    return hit;
  };

  // Intercept inline ytInitialPlayerResponse before YouTube's player reads it.
  try {
    let ytInit = window.ytInitialPlayerResponse;
    Object.defineProperty(window, 'ytInitialPlayerResponse', {
      configurable: true,
      get() { return ytInit; },
      set(val) {
        if (window.__bravoShieldEnabled && stripAds(val)) notifyBlocked();
        ytInit = val;
      }
    });
  } catch (_) {}

  const origParse = JSON.parse;
  JSON.parse = function(text, reviver) {
    const data = origParse.call(this, text, reviver);
    if (window.__bravoShieldEnabled && data && typeof data === 'object') {
      if (stripAds(data)) notifyBlocked();
    }
    return data;
  };

  const origJson = Response.prototype.json;
  Response.prototype.json = function() {
    return origJson.call(this).then((data) => {
      if (window.__bravoShieldEnabled && data && typeof data === 'object') {
        if (stripAds(data)) notifyBlocked();
      }
      return data;
    });
  };

  const CSS_ID = '__bravo_yt_shield_css';
  const applyCss = () => {
    const existing = document.getElementById(CSS_ID);
    if (!window.__bravoShieldEnabled) {
      if (existing) existing.remove();
      return;
    }
    if (existing || !document.head) return;
    const style = document.createElement('style');
    style.id = CSS_ID;
    style.textContent = `
      #player-ads,
      #masthead-ad,
      ytd-ad-slot-renderer,
      ytd-in-feed-ad-layout-renderer,
      ytd-promoted-sparkles-web-renderer,
      ytd-promoted-video-renderer,
      ytd-display-ad-renderer,
      ytd-banner-promo-renderer,
      ytd-statement-banner-renderer,
      ytd-companion-slot-renderer,
      ytd-action-companion-ad-renderer,
      .ytp-ad-overlay-container,
      .ytp-ad-message-container,
      .ytp-ad-image-overlay,
      #rendering-content ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"] {
        display: none !important;
      }
    `;
    document.head.appendChild(style);
  };

  let wasInAd = false;
  let prevMuted = false;
  let autoPlayedUrl = '';

  const tick = () => {
    applyCss();
    const player = document.querySelector('#movie_player');
    if (!player) return;
    const video = player.querySelector('video.html5-main-video') || player.querySelector('video');
    if (!video) return;

    const adActive = player.classList.contains('ad-showing')
      && Boolean(player.querySelector('.ytp-ad-player-overlay, .ytp-ad-player-overlay-layout, .ytp-ad-text, .ytp-skip-ad-button, .ytp-ad-skip-button-modern'));

    if (window.__bravoShieldEnabled && adActive) {
      if (!wasInAd) {
        wasInAd = true;
        prevMuted = video.muted;
      }
      const skipBtn = player.querySelector(
        '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern'
      );
      if (skipBtn) {
        skipBtn.click();
        notifyBlocked();
      } else if (isFinite(video.duration) && video.duration > 0 && video.duration < 180) {
        video.muted = true;
        video.playbackRate = 16;
        if (video.currentTime < video.duration - 0.15) {
          video.currentTime = video.duration - 0.1;
        }
        notifyBlocked();
      }
      return;
    }

    if (wasInAd) {
      wasInAd = false;
      video.playbackRate = 1;
      video.muted = prevMuted;
      if (video.paused) {
        video.play().catch(() => {});
      }
    }

    // Ensure watch pages start playing immediately on load/navigation.
    if (location.pathname === '/watch' && autoPlayedUrl !== location.href) {
      if (video.readyState >= 2) {
        autoPlayedUrl = location.href;
        if (video.paused && video.currentTime < 1) {
          video.play().catch(() => {});
        }
      }
    }
  };

  window.addEventListener('yt-navigate-finish', () => {
    autoPlayedUrl = '';
    setTimeout(tick, 120);
  });

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => { applyCss(); tick(); }, { once: true });
  } else {
    applyCss();
  }
  setInterval(tick, 250);
})();
"#;

/// Toggles an in-page high-contrast Reader Mode overlay on the active web page.
pub const TOGGLE_READER_MODE_JS: &str = r#"
(function() {
  const OVERLAY_ID = '__bravo_reader_overlay';
  const existing = document.getElementById(OVERLAY_ID);
  if (existing) {
    existing.remove();
    document.documentElement.style.overflow = '';
    return;
  }

  const pickRoot = () => {
    const direct = document.querySelector('article, main, [role="main"]');
    if (direct && (direct.innerText || '').trim().length > 240) return direct;
    let best = document.body;
    let bestScore = 0;
    document.querySelectorAll('div, section').forEach((el) => {
      const ps = el.querySelectorAll(':scope > p');
      if (ps.length >= 2) {
        let len = 0;
        ps.forEach((p) => { len += (p.innerText || '').trim().length; });
        if (len > bestScore) { bestScore = len; best = el; }
      }
    });
    return best;
  };

  const root = pickRoot();
  if (!root) return;

  const title = (document.querySelector('h1') && document.querySelector('h1').innerText.trim())
    || document.title
    || location.hostname;

  const blocks = [];
  const allowed = new Set(['H1','H2','H3','H4','P','UL','OL','BLOCKQUOTE','PRE']);
  root.querySelectorAll('h1,h2,h3,h4,p,ul,ol,blockquote,pre').forEach((el) => {
    if (el.closest('nav, header, footer, aside, [aria-hidden="true"]')) return;
    if (el.parentElement && el.parentElement.closest('blockquote, ul, ol, pre')) return;
    if (!allowed.has(el.tagName)) return;
    const txt = (el.innerText || '').trim();
    if (txt.length < 2) return;
    const clone = el.cloneNode(true);
    clone.querySelectorAll('script, style, iframe, button, svg, form, input').forEach((n) => n.remove());
    clone.removeAttribute('style');
    clone.removeAttribute('class');
    blocks.push(clone.outerHTML);
  });

  const bodyHtml = blocks.length
    ? blocks.join('\n')
    : '<p>No readable article text was detected on this page.</p>';

  const overlay = document.createElement('div');
  overlay.id = OVERLAY_ID;
  overlay.setAttribute('role', 'dialog');
  overlay.setAttribute('aria-label', 'Bravo Reader Mode');
  overlay.style.cssText = 'position:fixed;inset:0;z-index:2147483647;background:#0e0d14;color:#f3f5f8;overflow-y:auto;';

  const shadow = overlay.attachShadow({ mode: 'open' });
  let fontSize = 19;
  let serif = false;

  shadow.innerHTML = `
    <style>
      * { box-sizing: border-box; }
      .bar {
        position: sticky; top: 0; display: flex; align-items: center; gap: 8px;
        padding: 10px 20px; background: #161420; border-bottom: 1px solid #2b273b;
        font: 13px/1.4 "Segoe UI", system-ui, sans-serif;
      }
      .bar-title { flex: 1; color: #b8b3cc; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      button {
        border: 1px solid #35304a; background: #1f1c2e; color: #f3f5f8;
        padding: 5px 11px; border-radius: 6px; cursor: pointer; font-size: 13px;
      }
      button:hover { background: #2b2640; }
      button:focus-visible { outline: 2px solid #fa1e4e; outline-offset: 2px; }
      article {
        max-width: 720px; margin: 36px auto 80px; padding: 0 24px;
        font-family: "Segoe UI", system-ui, sans-serif; font-size: 19px; line-height: 1.75;
        color: #f3f5f8;
      }
      article.serif { font-family: Georgia, "Times New Roman", serif; }
      h1 { font-size: 1.9em; line-height: 1.25; margin: 0 0 18px; color: #ffffff; }
      h2, h3, h4 { margin: 28px 0 12px; color: #ffffff; line-height: 1.3; }
      p, ul, ol, blockquote, pre { margin: 0 0 18px; }
      a { color: #7cc4ff; }
      blockquote { border-left: 3px solid #fa1e4e; padding-left: 16px; color: #d1cbe0; }
      pre { background: #161420; padding: 14px; border-radius: 8px; overflow-x: auto; font-size: 0.85em; }
    </style>
    <div class="bar">
      <span class="bar-title">Reader Mode</span>
      <button id="dec" type="button" aria-label="Decrease font size">A-</button>
      <button id="inc" type="button" aria-label="Increase font size">A+</button>
      <button id="font" type="button">Serif</button>
      <button id="close" type="button">Exit Reader</button>
    </div>
    <article id="art">
      <h1 id="rtitle"></h1>
      <div id="rbody"></div>
    </article>
  `;

  shadow.getElementById('rtitle').textContent = title;
  shadow.getElementById('rbody').innerHTML = bodyHtml;
  const art = shadow.getElementById('art');
  shadow.getElementById('dec').onclick = () => { fontSize = Math.max(14, fontSize - 2); art.style.fontSize = fontSize + 'px'; };
  shadow.getElementById('inc').onclick = () => { fontSize = Math.min(30, fontSize + 2); art.style.fontSize = fontSize + 'px'; };
  const fontBtn = shadow.getElementById('font');
  fontBtn.onclick = () => {
    serif = !serif;
    art.classList.toggle('serif', serif);
    fontBtn.textContent = serif ? 'Sans' : 'Serif';
  };
  const closeReader = () => {
    overlay.remove();
    document.documentElement.style.overflow = '';
    window.removeEventListener('keydown', onKey);
  };
  const onKey = (e) => { if (e.key === 'Escape') closeReader(); };
  shadow.getElementById('close').onclick = closeReader;
  window.addEventListener('keydown', onKey);

  document.documentElement.style.overflow = 'hidden';
  document.body.appendChild(overlay);
})();
"#;

/// Builds a safe JS snippet that fills visible username/email and password fields on the page.
pub fn build_autofill_script(username: &str, password: &str) -> String {
    let u = serde_json::to_string(username).unwrap_or_else(|_| "\"\"".to_string());
    let p = serde_json::to_string(password).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(function() {{
  const setVal = (el, val) => {{
    if (!el) return false;
    const proto = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value');
    if (proto && proto.set) proto.set.call(el, val);
    else el.value = val;
    el.dispatchEvent(new Event('input', {{ bubbles: true }}));
    el.dispatchEvent(new Event('change', {{ bubbles: true }}));
    return true;
  }};
  const visible = (el) => el && el.offsetParent !== null && !el.disabled && !el.readOnly;
  const pwd = Array.from(document.querySelectorAll('input[type="password"]')).find(visible);
  const user = Array.from(document.querySelectorAll(
    'input[type="email"], input[autocomplete="username"], input[name*="user" i], input[name*="email" i], input[name*="login" i], input[type="text"]'
  )).find((el) => visible(el) && el !== pwd);
  if (user) setVal(user, {u});
  if (pwd) setVal(pwd, {p});
}})();"#
    )
}

/// Toggles a Find-in-page bar in the top-right corner of the active tab.
pub const OPEN_FIND_BAR_JS: &str = r#"
(function() {
  const ID = '__bravo_find_bar';
  const existing = document.getElementById(ID);
  if (existing) {
    const inp = existing.shadowRoot && existing.shadowRoot.getElementById('q');
    if (inp) { inp.focus(); inp.select(); }
    return;
  }
  const host = document.createElement('div');
  host.id = ID;
  host.style.cssText = 'position:fixed;top:12px;right:16px;z-index:2147483647;';
  const shadow = host.attachShadow({ mode: 'open' });
  shadow.innerHTML = `
    <style>
      .box {
        display:flex; align-items:center; gap:6px; padding:6px 8px;
        background:#161420; border:1px solid #fa1e4e; border-radius:8px;
        box-shadow:0 10px 28px rgba(0,0,0,0.65);
        font:13px/1.3 "Segoe UI", system-ui, sans-serif; color:#f2f0f7;
      }
      input {
        width:200px; padding:5px 9px; background:#0d0c12; color:#f2f0f7;
        border:1px solid #2b273b; border-radius:6px; font-size:13px;
      }
      input:focus { outline:1px solid #fa1e4e; }
      button {
        border:1px solid #2b273b; background:#1f1c2e; color:#f2f0f7;
        padding:4px 9px; border-radius:6px; cursor:pointer; font-size:12px;
      }
      button:hover { border-color:#fa1e4e; }
    </style>
    <div class="box">
      <input id="q" type="text" placeholder="Find in page..." />
      <button id="prev" type="button" title="Previous">Prev</button>
      <button id="next" type="button" title="Next">Next</button>
      <button id="close" type="button" title="Close (Esc)">×</button>
    </div>
  `;
  const q = shadow.getElementById('q');
  const find = (back) => { if (q.value) window.find(q.value, false, back, true); };
  q.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { e.preventDefault(); find(e.shiftKey); }
    else if (e.key === 'Escape') { host.remove(); }
  });
  shadow.getElementById('prev').onclick = () => find(true);
  shadow.getElementById('next').onclick = () => find(false);
  shadow.getElementById('close').onclick = () => host.remove();
  document.body.appendChild(host);
  q.focus();
})();
"#;
