package com.bravo.browser;

import android.app.Activity;
import android.app.Dialog;
import android.app.DownloadManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.ClipDrawable;
import android.graphics.drawable.LayerDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.os.Message;
import android.text.Editable;
import android.text.InputType;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.webkit.CookieManager;
import android.webkit.URLUtil;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import java.io.ByteArrayInputStream;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;

/**
 * Bravo Mobile Browser — one-handed bottom address bar, Shield + YouTube ad blocker,
 * Tabs & Tab Groups, RAM Saver tab sleeping, Reader Mode, Ask AI (Gemini), and true video fullscreen.
 */
public class MainActivity extends Activity {
    private static final String DESKTOP_UA =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

    private ProfileDb db;
    private Shield shield;
    private String accent = "crimson";
    private String logoDataUri = "";

    private final List<BrowserTab> tabs = new ArrayList<>();
    private final List<ProfileDb.TabGroup> groups = new ArrayList<>();
    private long activeTabId = 0;
    private long nextTabId = 1;
    private long nextGroupId = 1;

    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final ExecutorService bgExecutor = Executors.newCachedThreadPool();
    private final AtomicLong suggestSeq = new AtomicLong(0);
    private final AtomicLong lastShieldBadgeAt = new AtomicLong(0);

    // Root views
    private FrameLayout rootLayout;
    private LinearLayout mainContainer;
    private FrameLayout webContainer;
    private FrameLayout fullscreenContainer;
    private ProgressBar loadProgress;
    private LinearLayout bottomBar;
    private TextView shieldBtn;
    private LinearLayout addressPill;
    private TextView lockIcon;
    private EditText urlInput;
    private TextView clearUrlBtn;
    private TextView tabCountBtn;
    private TextView menuBtn;

    // Suggestions & Find bar
    private ScrollView suggestionsScroll;
    private LinearLayout suggestionsList;
    private LinearLayout findBar;
    private EditText findInput;
    private TextView findCountView;
    private boolean suppressUrlWatcher = false;

    // HTML5 Video Fullscreen state
    private View customView;
    private WebChromeClient.CustomViewCallback customViewCallback;

    // Ask AI (Gemini) reusable WebView
    private WebView aiWebView;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        db = new ProfileDb(this);
        shield = new Shield(db.isShieldEnabled());
        accent = db.getAccent();
        logoDataUri = UiHelper.loadLogoDataUri(this);

        buildUi();
        restoreSessionOrStart(getIntent());
        registerBackHandler();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        String incoming = extractIntentUrl(intent);
        if (incoming != null) {
            openNewTab(UrlUtil.stripTrackingParams(incoming), false, null, true);
        }
    }

    private String extractIntentUrl(Intent intent) {
        if (intent == null) return null;
        Uri data = intent.getData();
        if (data != null) {
            String s = data.toString();
            if (s.startsWith("http://") || s.startsWith("https://")) return s;
        }
        return null;
    }

    private void registerBackHandler() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                    this::handleBackAction
            );
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        handleBackAction();
    }

    private void handleBackAction() {
        if (customView != null) {
            exitVideoFullscreen();
            return;
        }
        if (findBar.getVisibility() == View.VISIBLE) {
            closeFindBar();
            return;
        }
        if (suggestionsScroll.getVisibility() == View.VISIBLE || urlInput.hasFocus()) {
            hideSuggestionsAndBlur();
            return;
        }
        BrowserTab active = getActiveTab();
        if (active != null && active.webView != null && active.webView.canGoBack()) {
            active.webView.goBack();
            return;
        }
        finish();
    }

    private void buildUi() {
        Window w = getWindow();
        w.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
        w.setStatusBarColor(UiHelper.COLOR_FRAME);
        w.setNavigationBarColor(UiHelper.COLOR_TOOLBAR);

        rootLayout = new FrameLayout(this);
        rootLayout.setBackgroundColor(UiHelper.COLOR_FRAME);

        mainContainer = new LinearLayout(this);
        mainContainer.setOrientation(LinearLayout.VERTICAL);
        mainContainer.setBackgroundColor(UiHelper.COLOR_FRAME);
        rootLayout.addView(mainContainer, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        // 1. WebView content area
        webContainer = new FrameLayout(this);
        webContainer.setBackgroundColor(UiHelper.COLOR_FRAME);
        LinearLayout.LayoutParams webLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f);
        mainContainer.addView(webContainer, webLp);

        // 2. Native Find-in-page bar (hidden until triggered)
        findBar = buildFindBar();
        findBar.setVisibility(View.GONE);
        mainContainer.addView(findBar, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        // 3. Autocomplete suggestions panel (appears right above bottom bar)
        suggestionsScroll = new ScrollView(this);
        suggestionsScroll.setBackgroundColor(UiHelper.COLOR_SURFACE);
        suggestionsScroll.setVisibility(View.GONE);
        suggestionsList = new LinearLayout(this);
        suggestionsList.setOrientation(LinearLayout.VERTICAL);
        int pad = UiHelper.dp(this, 6);
        suggestionsList.setPadding(pad, pad, pad, pad);
        suggestionsScroll.addView(suggestionsList, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        mainContainer.addView(suggestionsScroll, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        // 4. 2dp loading progress bar
        loadProgress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        loadProgress.setMax(100);
        loadProgress.setVisibility(View.GONE);
        applyAccentToProgressBar();
        mainContainer.addView(loadProgress, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, UiHelper.dp(this, 2)));

        // 5. One-handed Bottom Address Bar
        bottomBar = buildBottomBar();
        mainContainer.addView(bottomBar, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, UiHelper.dp(this, 58)));

        // 6. Fullscreen video container (edge-to-edge overlay)
        fullscreenContainer = new FrameLayout(this);
        fullscreenContainer.setBackgroundColor(Color.BLACK);
        fullscreenContainer.setVisibility(View.GONE);
        rootLayout.addView(fullscreenContainer, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        // Safe system bar + keyboard insets
        rootLayout.setOnApplyWindowInsetsListener((v, insets) -> {
            if (customView != null) {
                mainContainer.setPadding(0, 0, 0, 0);
                return insets;
            }
            int top;
            int bottom;
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                android.graphics.Insets sys = insets.getInsets(WindowInsets.Type.systemBars());
                android.graphics.Insets ime = insets.getInsets(WindowInsets.Type.ime());
                top = sys.top;
                bottom = Math.max(sys.bottom, ime.bottom);
            } else {
                top = insets.getSystemWindowInsetTop();
                bottom = insets.getSystemWindowInsetBottom();
            }
            mainContainer.setPadding(0, top, 0, bottom);
            return insets;
        });

        setContentView(rootLayout);
    }

    private LinearLayout buildFindBar() {
        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setBackgroundColor(UiHelper.COLOR_SURFACE);
        int h = UiHelper.dp(this, 10);
        int v = UiHelper.dp(this, 6);
        bar.setPadding(h, v, h, v);

        findInput = new EditText(this);
        findInput.setHint("Find in page...");
        findInput.setHintTextColor(UiHelper.COLOR_MUTED);
        findInput.setTextColor(UiHelper.COLOR_TEXT);
        findInput.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        findInput.setSingleLine(true);
        findInput.setBackground(UiHelper.pillBg(this, UiHelper.COLOR_FRAME, UiHelper.COLOR_BORDER, 10, 1));
        int ip = UiHelper.dp(this, 10);
        findInput.setPadding(ip, UiHelper.dp(this, 6), ip, UiHelper.dp(this, 6));
        findInput.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {}
            @Override
            public void afterTextChanged(Editable s) {
                BrowserTab tab = getActiveTab();
                if (tab != null && tab.webView != null) {
                    String q = s.toString();
                    if (q.isEmpty()) {
                        tab.webView.clearMatches();
                        findCountView.setText("");
                    } else {
                        tab.webView.findAllAsync(q);
                    }
                }
            }
        });
        bar.addView(findInput, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        findCountView = new TextView(this);
        findCountView.setTextColor(UiHelper.COLOR_MUTED);
        findCountView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        findCountView.setPadding(UiHelper.dp(this, 8), 0, UiHelper.dp(this, 4), 0);
        bar.addView(findCountView);

        TextView prevBtn = makeMiniBarBtn("▲");
        prevBtn.setOnClickListener(v1 -> {
            BrowserTab t = getActiveTab();
            if (t != null && t.webView != null) t.webView.findNext(false);
        });
        TextView nextBtn = makeMiniBarBtn("▼");
        nextBtn.setOnClickListener(v1 -> {
            BrowserTab t = getActiveTab();
            if (t != null && t.webView != null) t.webView.findNext(true);
        });
        TextView closeBtn = makeMiniBarBtn("✕");
        closeBtn.setOnClickListener(v1 -> closeFindBar());

        bar.addView(prevBtn);
        bar.addView(nextBtn);
        bar.addView(closeBtn);
        return bar;
    }

    private TextView makeMiniBarBtn(String txt) {
        TextView tv = new TextView(this);
        tv.setText(txt);
        tv.setTextColor(UiHelper.COLOR_TEXT);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        tv.setGravity(Gravity.CENTER);
        int sz = UiHelper.dp(this, 36);
        tv.setLayoutParams(new LinearLayout.LayoutParams(sz, sz));
        return tv;
    }

    private LinearLayout buildBottomBar() {
        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setBackgroundColor(UiHelper.COLOR_TOOLBAR);
        int hp = UiHelper.dp(this, 8);
        bar.setPadding(hp, UiHelper.dp(this, 6), hp, UiHelper.dp(this, 6));

        // Shield toggle pill
        shieldBtn = new TextView(this);
        shieldBtn.setGravity(Gravity.CENTER);
        shieldBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f);
        shieldBtn.setTypeface(Typeface.DEFAULT_BOLD);
        shieldBtn.setMinWidth(UiHelper.dp(this, 42));
        shieldBtn.setPadding(UiHelper.dp(this, 8), UiHelper.dp(this, 6), UiHelper.dp(this, 8), UiHelper.dp(this, 6));
        shieldBtn.setOnClickListener(v -> toggleShield());
        bar.addView(shieldBtn, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, UiHelper.dp(this, 38)));

        // Address pill
        addressPill = new LinearLayout(this);
        addressPill.setOrientation(LinearLayout.HORIZONTAL);
        addressPill.setGravity(Gravity.CENTER_VERTICAL);
        addressPill.setBackground(UiHelper.pillBg(this, UiHelper.COLOR_FRAME, UiHelper.COLOR_BORDER, 20, 1));
        addressPill.setPadding(UiHelper.dp(this, 12), 0, UiHelper.dp(this, 6), 0);
        LinearLayout.LayoutParams pillLp = new LinearLayout.LayoutParams(0, UiHelper.dp(this, 40), 1f);
        pillLp.leftMargin = UiHelper.dp(this, 6);
        pillLp.rightMargin = UiHelper.dp(this, 6);

        lockIcon = new TextView(this);
        lockIcon.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        lockIcon.setTextColor(UiHelper.COLOR_MUTED);
        lockIcon.setPadding(0, 0, UiHelper.dp(this, 6), 0);
        addressPill.addView(lockIcon);

        urlInput = new EditText(this);
        urlInput.setHint("Search with Brave or URL");
        urlInput.setHintTextColor(UiHelper.COLOR_MUTED);
        urlInput.setTextColor(UiHelper.COLOR_TEXT);
        urlInput.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        urlInput.setSingleLine(true);
        urlInput.setEllipsize(TextUtils.TruncateAt.END);
        urlInput.setBackground(null);
        urlInput.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        urlInput.setImeOptions(EditorInfo.IME_ACTION_GO);
        urlInput.setSelectAllOnFocus(true);

        urlInput.setOnFocusChangeListener((v, hasFocus) -> {
            BrowserTab active = getActiveTab();
            if (hasFocus) {
                addressPill.setBackground(UiHelper.pillBg(
                        this, 0xFF111113, PageScripts.accentColorInt(accent), 20, 1));
                suppressUrlWatcher = true;
                String full = (active != null && !active.isNewTab()) ? active.url : "";
                urlInput.setText(full);
                urlInput.setSelection(0, full.length());
                suppressUrlWatcher = false;
                clearUrlBtn.setVisibility(full.isEmpty() ? View.GONE : View.VISIBLE);
                requestSuggestions(full);
            } else {
                addressPill.setBackground(UiHelper.pillBg(
                        this, UiHelper.COLOR_FRAME, UiHelper.COLOR_BORDER, 20, 1));
                clearUrlBtn.setVisibility(View.GONE);
                suggestionsScroll.setVisibility(View.GONE);
                refreshAddressBar();
            }
        });

        urlInput.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {}
            @Override
            public void afterTextChanged(Editable s) {
                if (suppressUrlWatcher || !urlInput.hasFocus()) return;
                String q = s.toString();
                clearUrlBtn.setVisibility(q.isEmpty() ? View.GONE : View.VISIBLE);
                requestSuggestions(q);
            }
        });

        urlInput.setOnEditorActionListener((v, actionId, event) -> {
            if (actionId == EditorInfo.IME_ACTION_GO
                    || actionId == EditorInfo.IME_ACTION_SEARCH
                    || actionId == EditorInfo.IME_ACTION_DONE
                    || (event != null && event.getKeyCode() == KeyEvent.KEYCODE_ENTER)) {
                String raw = urlInput.getText().toString();
                hideSuggestionsAndBlur();
                navigateActiveTab(raw);
                return true;
            }
            return false;
        });

        addressPill.addView(urlInput, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f));

        clearUrlBtn = new TextView(this);
        clearUrlBtn.setText("✕");
        clearUrlBtn.setTextColor(UiHelper.COLOR_MUTED);
        clearUrlBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        clearUrlBtn.setGravity(Gravity.CENTER);
        clearUrlBtn.setVisibility(View.GONE);
        clearUrlBtn.setOnClickListener(v -> {
            urlInput.setText("");
            urlInput.requestFocus();
        });
        addressPill.addView(clearUrlBtn, new LinearLayout.LayoutParams(
                UiHelper.dp(this, 30), UiHelper.dp(this, 30)));

        bar.addView(addressPill, pillLp);

        // Tab count button
        tabCountBtn = new TextView(this);
        tabCountBtn.setGravity(Gravity.CENTER);
        tabCountBtn.setTextColor(UiHelper.COLOR_TEXT);
        tabCountBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
        tabCountBtn.setTypeface(Typeface.DEFAULT_BOLD);
        tabCountBtn.setOnClickListener(v -> showTabsSheet());
        LinearLayout.LayoutParams tabBtnLp = new LinearLayout.LayoutParams(
                UiHelper.dp(this, 34), UiHelper.dp(this, 34));
        tabBtnLp.rightMargin = UiHelper.dp(this, 4);
        bar.addView(tabCountBtn, tabBtnLp);

        // Overflow menu button
        menuBtn = new TextView(this);
        menuBtn.setText("⋮");
        menuBtn.setTextColor(UiHelper.COLOR_TEXT);
        menuBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 21);
        menuBtn.setGravity(Gravity.CENTER);
        menuBtn.setOnClickListener(v -> showMenuSheet());
        bar.addView(menuBtn, new LinearLayout.LayoutParams(
                UiHelper.dp(this, 38), UiHelper.dp(this, 40)));

        return bar;
    }

    private void applyAccentToProgressBar() {
        int color = PageScripts.accentColorInt(accent);
        ClipDrawable fg = new ClipDrawable(new ColorDrawable(color), Gravity.START, ClipDrawable.HORIZONTAL);
        LayerDrawable ld = new LayerDrawable(new android.graphics.drawable.Drawable[]{
                new ColorDrawable(Color.TRANSPARENT), fg
        });
        ld.setId(0, android.R.id.background);
        ld.setId(1, android.R.id.progress);
        loadProgress.setProgressDrawable(ld);
    }

    private void restoreSessionOrStart(Intent launchIntent) {
        groups.clear();
        groups.addAll(db.loadGroups());
        for (ProfileDb.TabGroup g : groups) {
            if (g.id >= nextGroupId) nextGroupId = g.id + 1;
        }

        String externalUrl = extractIntentUrl(launchIntent);
        List<ProfileDb.SavedTab> saved = db.loadSession();
        if (saved.isEmpty()) {
            String startUrl = externalUrl != null ? UrlUtil.stripTrackingParams(externalUrl) : UrlUtil.NEWTAB_URL;
            openNewTab(startUrl, false, null, true);
            return;
        }

        long restoredActiveId = 0;
        for (ProfileDb.SavedTab st : saved) {
            long id = nextTabId++;
            BrowserTab t = new BrowserTab(id, st.url, st.title, false, st.groupId);
            tabs.add(t); // Restored sleeping; active tab wakes immediately below.
            if (st.active) restoredActiveId = id;
        }
        if (restoredActiveId == 0 && !tabs.isEmpty()) {
            restoredActiveId = tabs.get(0).id;
        }

        if (externalUrl != null) {
            openNewTab(UrlUtil.stripTrackingParams(externalUrl), false, null, true);
        } else {
            selectTab(restoredActiveId);
        }
    }

    private BrowserTab getActiveTab() {
        for (BrowserTab t : tabs) {
            if (t.id == activeTabId) return t;
        }
        return null;
    }

    private BrowserTab openNewTab(String url, boolean isPrivate, Long groupId, boolean select) {
        long id = nextTabId++;
        String title = UrlUtil.NEWTAB_URL.equals(url) ? "New Tab" : UrlUtil.displayHost(url);
        BrowserTab tab = new BrowserTab(id, url, title, isPrivate, groupId);
        tabs.add(tab);
        if (select) {
            selectTab(id);
        } else {
            refreshChromeControls();
        }
        return tab;
    }

    private void selectTab(long id) {
        if (customView != null) exitVideoFullscreen();
        closeFindBar();

        BrowserTab prev = getActiveTab();
        if (prev != null && prev.id != id && prev.webView != null) {
            prev.webView.onPause();
        }

        activeTabId = id;
        BrowserTab active = getActiveTab();
        if (active == null) return;

        ensureWebView(active);
        webContainer.removeAllViews();
        if (active.webView.getParent() instanceof ViewGroup) {
            ((ViewGroup) active.webView.getParent()).removeView(active.webView);
        }
        webContainer.addView(active.webView, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        active.webView.onResume();
        refreshChromeControls();
        refreshAddressBar();
        updateProgressUi(active.progress);
    }

    private void ensureWebView(BrowserTab tab) {
        if (tab.webView != null) return;
        WebView wv = createTabWebView(tab);
        tab.webView = wv;
        loadTabUrl(tab, tab.url);
    }

    private void loadTabUrl(BrowserTab tab, String url) {
        tab.url = url;
        if (tab.webView == null) return;
        if (UrlUtil.NEWTAB_URL.equals(url)) {
            tab.title = "New Tab";
            String html = PageScripts.renderSpeedDialHtml(
                    db.listBookmarks(12), accent, tab.isPrivate, shield.getBlockedCount(), logoDataUri);
            tab.webView.loadDataWithBaseURL(UrlUtil.NEWTAB_BASE_URL, html, "text/html", "UTF-8", null);
        } else {
            tab.webView.loadUrl(url);
        }
    }

    private void navigateActiveTab(String rawInput) {
        BrowserTab active = getActiveTab();
        if (active == null) {
            openNewTab(UrlUtil.resolveInput(rawInput), false, null, true);
            return;
        }
        ensureWebView(active);
        String resolved = UrlUtil.resolveInput(rawInput);
        loadTabUrl(active, resolved);
        refreshAddressBar();
    }

    private void closeTab(long id) {
        if (activeTabId == id && customView != null) exitVideoFullscreen();
        int idx = -1;
        for (int i = 0; i < tabs.size(); i++) {
            if (tabs.get(i).id == id) {
                idx = i;
                break;
            }
        }
        if (idx < 0) return;

        BrowserTab removed = tabs.remove(idx);
        destroyTabWebView(removed);

        if (tabs.isEmpty()) {
            openNewTab(UrlUtil.NEWTAB_URL, false, null, true);
            return;
        }
        if (activeTabId == id) {
            int nextIdx = Math.min(idx, tabs.size() - 1);
            selectTab(tabs.get(nextIdx).id);
        } else {
            refreshChromeControls();
        }
    }

    private void destroyTabWebView(BrowserTab tab) {
        if (tab.webView == null) return;
        WebView wv = tab.webView;
        tab.webView = null;
        if (wv.getParent() instanceof ViewGroup) {
            ((ViewGroup) wv.getParent()).removeView(wv);
        }
        if (tab.isPrivate) {
            wv.clearHistory();
            wv.clearFormData();
        }
        wv.stopLoading();
        wv.onPause();
        wv.destroy();
    }

    private int sleepInactiveTabs(Long onlyGroupId) {
        int slept = 0;
        for (BrowserTab t : tabs) {
            if (t.id == activeTabId || t.webView == null) continue;
            if (onlyGroupId != null && !onlyGroupId.equals(t.groupId)) continue;
            destroyTabWebView(t);
            slept++;
        }
        return slept;
    }

    private WebView createTabWebView(BrowserTab tab) {
        WebView wv = new WebView(this);
        wv.setBackgroundColor(UiHelper.COLOR_FRAME);
        WebSettings s = wv.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setSupportMultipleWindows(true);
        s.setJavaScriptCanOpenWindowsAutomatically(true);
        s.setBuiltInZoomControls(true);
        s.setDisplayZoomControls(false);
        s.setUseWideViewPort(true);
        s.setLoadWithOverviewMode(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setSaveFormData(!tab.isPrivate);
        s.setMixedContentMode(WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE);
        if (tab.desktopMode) {
            s.setUserAgentString(DESKTOP_UA);
        }

        CookieManager cm = CookieManager.getInstance();
        cm.setAcceptCookie(true);
        cm.setAcceptThirdPartyCookies(wv, true);

        wv.setFindListener((activeMatchOrdinal, numberOfMatches, isDoneCounting) -> {
            if (findBar.getVisibility() == View.VISIBLE) {
                if (numberOfMatches == 0) {
                    findCountView.setText("0/0");
                } else {
                    findCountView.setText((activeMatchOrdinal + 1) + "/" + numberOfMatches);
                }
            }
        });

        wv.setWebViewClient(new WebViewClient() {
            @Override
            public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                String reqUrl = request != null && request.getUrl() != null ? request.getUrl().toString() : "";
                if (shield.shouldBlock(reqUrl)) {
                    long now = System.currentTimeMillis();
                    long prev = lastShieldBadgeAt.get();
                    if (now - prev >= 400 && lastShieldBadgeAt.compareAndSet(prev, now)) {
                        mainHandler.post(MainActivity.this::refreshShieldBadge);
                    }
                    Map<String, String> headers = new HashMap<>();
                    headers.put("Access-Control-Allow-Origin", "*");
                    return new WebResourceResponse(
                            "text/plain", "utf-8", 200, "OK", headers, new ByteArrayInputStream(new byte[0]));
                }
                return super.shouldInterceptRequest(view, request);
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                if (request == null || request.getUrl() == null) return false;
                String reqUrl = request.getUrl().toString();
                if (reqUrl.startsWith(UrlUtil.NEWTAB_BASE_URL)) return false;
                if (reqUrl.startsWith("http://") || reqUrl.startsWith("https://")) {
                    if (shield.shouldBlock(reqUrl)) {
                        refreshShieldBadge();
                        return true;
                    }
                    if (request.isForMainFrame()) {
                        String clean = UrlUtil.stripTrackingParams(reqUrl);
                        if (!clean.equals(reqUrl)) {
                            view.loadUrl(clean);
                            return true;
                        }
                    }
                    return false;
                }
                // External schemes (mailto:, tel:, intent://, etc.)
                try {
                    Intent intent = reqUrl.startsWith("intent://")
                            ? Intent.parseUri(reqUrl, Intent.URI_INTENT_SCHEME)
                            : new Intent(Intent.ACTION_VIEW, Uri.parse(reqUrl));
                    intent.addCategory(Intent.CATEGORY_BROWSABLE);
                    intent.setComponent(null);
                    startActivity(intent);
                } catch (Exception ignored) {
                    toast("No app found for this link");
                }
                return true;
            }

            @Override
            public void onPageStarted(WebView view, String url, android.graphics.Bitmap favicon) {
                if (url != null && !url.startsWith(UrlUtil.NEWTAB_BASE_URL)) {
                    tab.url = url;
                    if (tab.id == activeTabId) refreshAddressBar();
                }
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                if (url != null && !url.startsWith(UrlUtil.NEWTAB_BASE_URL)) {
                    tab.url = url;
                    String host = UrlUtil.extractHost(url);
                    if (host != null && (host.equals("youtube.com") || host.endsWith(".youtube.com"))) {
                        view.evaluateJavascript(PageScripts.buildYouTubeShieldScript(shield.isEnabled()), null);
                    }
                    if (!tab.isPrivate) {
                        db.recordVisit(tab.url, tab.title);
                    }
                }
                if (tab.id == activeTabId) {
                    refreshAddressBar();
                    refreshShieldBadge();
                }
            }

            @Override
            public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {
                // Keeps address bar & history in sync on SPA pushState (YouTube, GitHub, X).
                if (url != null && !url.startsWith(UrlUtil.NEWTAB_BASE_URL) && !url.equals(tab.url)) {
                    tab.url = url;
                    if (!tab.isPrivate) {
                        db.recordVisit(tab.url, tab.title);
                    }
                    if (tab.id == activeTabId) refreshAddressBar();
                }
            }
        });

        wv.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onProgressChanged(WebView view, int newProgress) {
                tab.progress = newProgress;
                if (tab.id == activeTabId) {
                    updateProgressUi(newProgress);
                }
            }

            @Override
            public void onReceivedTitle(WebView view, String title) {
                if (title != null && !title.trim().isEmpty()) {
                    tab.title = title.trim();
                    if (!tab.isPrivate && !tab.isNewTab()) {
                        db.recordVisit(tab.url, tab.title);
                    }
                }
            }

            @Override
            public void onShowCustomView(View view, CustomViewCallback callback) {
                enterVideoFullscreen(view, callback);
            }

            @Override
            public void onHideCustomView() {
                exitVideoFullscreen();
            }

            @Override
            public boolean onCreateWindow(WebView view, boolean isDialog, boolean isUserGesture, Message resultMsg) {
                if (resultMsg == null || !(resultMsg.obj instanceof WebView.WebViewTransport)) {
                    return false;
                }
                BrowserTab child = openNewTab("about:blank", tab.isPrivate, tab.groupId, true);
                ensureWebView(child);
                WebView.WebViewTransport transport = (WebView.WebViewTransport) resultMsg.obj;
                transport.setWebView(child.webView);
                resultMsg.sendToTarget();
                return true;
            }
        });

        wv.setDownloadListener((url, userAgent, contentDisposition, mimeType, contentLength) -> {
            if (url == null || (!url.startsWith("http://") && !url.startsWith("https://"))) {
                toast("Unsupported download URL");
                return;
            }
            String filename = URLUtil.guessFileName(url, contentDisposition, mimeType);
            try {
                DownloadManager.Request req = new DownloadManager.Request(Uri.parse(url));
                req.setMimeType(mimeType);
                String cookies = CookieManager.getInstance().getCookie(url);
                if (cookies != null) req.addRequestHeader("Cookie", cookies);
                if (userAgent != null) req.addRequestHeader("User-Agent", userAgent);
                req.setTitle(filename);
                req.setDescription("Downloading via Bravo");
                req.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
                req.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, filename);
                DownloadManager dm = (DownloadManager) getSystemService(Context.DOWNLOAD_SERVICE);
                if (dm != null) {
                    dm.enqueue(req);
                    if (!tab.isPrivate) {
                        db.recordDownload(filename, url, contentLength);
                    }
                    toast("Downloading " + filename);
                }
            } catch (Exception e) {
                toast("Download failed");
            }
        });

        return wv;
    }

    // ---- HTML5 Video Fullscreen ----

    private void enterVideoFullscreen(View view, WebChromeClient.CustomViewCallback callback) {
        if (customView != null) {
            if (callback != null) callback.onCustomViewHidden();
            return;
        }
        customView = view;
        customViewCallback = callback;
        fullscreenContainer.removeAllViews();
        fullscreenContainer.addView(view, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        fullscreenContainer.setVisibility(View.VISIBLE);
        mainContainer.setVisibility(View.GONE);
        setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);
        setImmersiveSystemBars(true);
    }

    private void exitVideoFullscreen() {
        if (customView == null) return;
        fullscreenContainer.removeAllViews();
        fullscreenContainer.setVisibility(View.GONE);
        mainContainer.setVisibility(View.VISIBLE);
        setImmersiveSystemBars(false);
        setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);

        WebChromeClient.CustomViewCallback cb = customViewCallback;
        customView = null;
        customViewCallback = null;
        if (cb != null) {
            try {
                cb.onCustomViewHidden();
            } catch (Exception ignored) {
            }
        }
        rootLayout.requestApplyInsets();
    }

    @SuppressWarnings("deprecation")
    private void setImmersiveSystemBars(boolean immersive) {
        Window w = getWindow();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsetsController ctrl = w.getInsetsController();
            if (ctrl != null) {
                if (immersive) {
                    ctrl.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                    ctrl.hide(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                } else {
                    ctrl.show(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                }
            }
        } else {
            View decor = w.getDecorView();
            if (immersive) {
                decor.setSystemUiVisibility(
                        View.SYSTEM_UI_FLAG_FULLSCREEN
                                | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                                | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                                | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
            } else {
                decor.setSystemUiVisibility(View.SYSTEM_UI_FLAG_VISIBLE);
            }
        }
    }

    // ---- Bottom Bar & Suggestions ----

    private void refreshChromeControls() {
        refreshShieldBadge();
        BrowserTab active = getActiveTab();
        boolean isPriv = active != null && active.isPrivate;
        tabCountBtn.setText(String.valueOf(tabs.size()));
        int stroke = isPriv ? UiHelper.COLOR_PRIVATE : UiHelper.COLOR_MUTED;
        tabCountBtn.setTextColor(isPriv ? UiHelper.COLOR_PRIVATE : UiHelper.COLOR_TEXT);
        tabCountBtn.setBackground(UiHelper.pillBg(this, Color.TRANSPARENT, stroke, 8, 2));
    }

    private void refreshShieldBadge() {
        boolean on = shield.isEnabled();
        String label = on ? ("🛡 " + shield.getBlockedCount()) : "🛡 Off";
        shieldBtn.setText(label);
        shieldBtn.setTextColor(on ? UiHelper.COLOR_SHIELD_ON : UiHelper.COLOR_MUTED);
        shieldBtn.setBackground(UiHelper.pillBg(
                this,
                on ? UiHelper.withAlpha(UiHelper.COLOR_SHIELD_ON, 32) : UiHelper.COLOR_FRAME,
                on ? UiHelper.withAlpha(UiHelper.COLOR_SHIELD_ON, 90) : UiHelper.COLOR_BORDER,
                16,
                1));
    }

    private void refreshAddressBar() {
        if (urlInput.hasFocus()) return;
        BrowserTab active = getActiveTab();
        suppressUrlWatcher = true;
        if (active == null || active.isNewTab()) {
            urlInput.setText("");
            lockIcon.setText(active != null && active.isPrivate ? "Private" : "🔍");
            lockIcon.setTextColor(active != null && active.isPrivate ? UiHelper.COLOR_PRIVATE : UiHelper.COLOR_MUTED);
        } else {
            urlInput.setText(UrlUtil.displayHost(active.url));
            boolean https = active.url != null && active.url.startsWith("https://");
            if (active.isPrivate) {
                lockIcon.setText("Private");
                lockIcon.setTextColor(UiHelper.COLOR_PRIVATE);
            } else {
                lockIcon.setText(https ? "🔒" : "ⓘ");
                lockIcon.setTextColor(https ? UiHelper.COLOR_SHIELD_ON : UiHelper.COLOR_MUTED);
            }
        }
        suppressUrlWatcher = false;
    }

    private void updateProgressUi(int progress) {
        if (progress > 0 && progress < 100) {
            loadProgress.setVisibility(View.VISIBLE);
            loadProgress.setProgress(progress);
        } else {
            loadProgress.setVisibility(View.GONE);
        }
    }

    private void requestSuggestions(String query) {
        long seq = suggestSeq.incrementAndGet();
        String trimmed = query == null ? "" : query.trim();
        BrowserTab active = getActiveTab();
        boolean isPrivate = active != null && active.isPrivate;

        List<SuggestClient.Suggestion> local = db.searchLocal(trimmed, 4);
        renderSuggestions(local);

        if (!isPrivate && !trimmed.isEmpty() && !trimmed.contains("://")) {
            bgExecutor.execute(() -> {
                try {
                    Thread.sleep(130);
                } catch (InterruptedException ignored) {
                    return;
                }
                if (suggestSeq.get() != seq) return;
                List<String> web = SuggestClient.fetchWebSuggestions(trimmed, 5);
                if (web.isEmpty() || suggestSeq.get() != seq) return;

                List<SuggestClient.Suggestion> merged = new ArrayList<>(local);
                for (String term : web) {
                    if (merged.size() >= 7) break;
                    boolean dup = false;
                    for (SuggestClient.Suggestion s : merged) {
                        if (s.title.equalsIgnoreCase(term)) {
                            dup = true;
                            break;
                        }
                    }
                    if (!dup) {
                        merged.add(new SuggestClient.Suggestion(UrlUtil.resolveInput(term), term, "search"));
                    }
                }
                mainHandler.post(() -> {
                    if (suggestSeq.get() == seq && urlInput.hasFocus()) {
                        renderSuggestions(merged);
                    }
                });
            });
        }
    }

    private void renderSuggestions(List<SuggestClient.Suggestion> items) {
        suggestionsList.removeAllViews();
        if (items == null || items.isEmpty() || !urlInput.hasFocus()) {
            suggestionsScroll.setVisibility(View.GONE);
            return;
        }
        for (SuggestClient.Suggestion s : items) {
            LinearLayout row = new LinearLayout(this);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            int p = UiHelper.dp(this, 10);
            row.setPadding(p, p, p, p);

            TextView ic = new TextView(this);
            ic.setText("bookmark".equals(s.kind) ? "★" : ("history".equals(s.kind) ? "◷" : "🔍"));
            ic.setTextColor(UiHelper.COLOR_MUTED);
            ic.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
            ic.setPadding(0, 0, UiHelper.dp(this, 10), 0);
            row.addView(ic);

            LinearLayout col = new LinearLayout(this);
            col.setOrientation(LinearLayout.VERTICAL);
            TextView title = new TextView(this);
            title.setText(s.title);
            title.setTextColor(UiHelper.COLOR_TEXT);
            title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
            title.setSingleLine(true);
            title.setEllipsize(TextUtils.TruncateAt.END);
            col.addView(title);

            if (!"search".equals(s.kind)) {
                TextView sub = new TextView(this);
                sub.setText(s.url);
                sub.setTextColor(UiHelper.COLOR_MUTED);
                sub.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f);
                sub.setSingleLine(true);
                sub.setEllipsize(TextUtils.TruncateAt.END);
                col.addView(sub);
            }
            row.addView(col, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

            row.setOnClickListener(v -> {
                hideSuggestionsAndBlur();
                navigateActiveTab(s.url);
            });
            suggestionsList.addView(row);
        }
        LinearLayout.LayoutParams lp = (LinearLayout.LayoutParams) suggestionsScroll.getLayoutParams();
        lp.height = Math.min(UiHelper.dp(this, items.size() * 52 + 12), UiHelper.dp(this, 240));
        suggestionsScroll.setLayoutParams(lp);
        suggestionsScroll.setVisibility(View.VISIBLE);
    }

    private void hideSuggestionsAndBlur() {
        suggestionsScroll.setVisibility(View.GONE);
        urlInput.clearFocus();
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (imm != null) imm.hideSoftInputFromWindow(urlInput.getWindowToken(), 0);
    }

    private void openFindBar() {
        findBar.setVisibility(View.VISIBLE);
        findCountView.setText("");
        findInput.requestFocus();
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (imm != null) imm.showSoftInput(findInput, InputMethodManager.SHOW_IMPLICIT);
    }

    private void closeFindBar() {
        if (findBar.getVisibility() != View.VISIBLE) return;
        findBar.setVisibility(View.GONE);
        findInput.setText("");
        findCountView.setText("");
        BrowserTab active = getActiveTab();
        if (active != null && active.webView != null) active.webView.clearMatches();
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (imm != null) imm.hideSoftInputFromWindow(findInput.getWindowToken(), 0);
    }

    private void toggleShield() {
        boolean next = !shield.isEnabled();
        shield.setEnabled(next);
        db.setShieldEnabled(next);
        String js = "window.__bravoShieldEnabled = " + (next ? "true" : "false") + ";";
        for (BrowserTab t : tabs) {
            if (t.webView != null) {
                t.webView.evaluateJavascript(js, null);
            }
        }
        refreshShieldBadge();
        toast(next ? "Bravo Shield enabled" : "Bravo Shield paused");
    }

    // ---- Bottom Sheet Helper ----

    private Dialog createBottomSheet(LinearLayout content, boolean tall) {
        Dialog dialog = new Dialog(this);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        content.setBackground(UiHelper.topRoundedBg(this, UiHelper.COLOR_SURFACE, 18));
        dialog.setContentView(content);
        Window w = dialog.getWindow();
        if (w != null) {
            w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            w.setGravity(Gravity.BOTTOM);
            int h = tall
                    ? (int) (getResources().getDisplayMetrics().heightPixels * 0.84f)
                    : ViewGroup.LayoutParams.WRAP_CONTENT;
            w.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, h);
        }
        return dialog;
    }

    private LinearLayout makeSheetHeader(String titleText, Dialog dialog) {
        LinearLayout header = new LinearLayout(this);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPadding(UiHelper.dp(this, 16), UiHelper.dp(this, 14), UiHelper.dp(this, 12), UiHelper.dp(this, 10));

        TextView title = new TextView(this);
        title.setText(titleText);
        title.setTextColor(UiHelper.COLOR_TEXT);
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        header.addView(title, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        TextView close = new TextView(this);
        close.setText("✕");
        close.setTextColor(UiHelper.COLOR_MUTED);
        close.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        close.setGravity(Gravity.CENTER);
        close.setOnClickListener(v -> dialog.dismiss());
        header.addView(close, new LinearLayout.LayoutParams(UiHelper.dp(this, 36), UiHelper.dp(this, 36)));
        return header;
    }

    // ---- Sheet 1: Main Menu ----

    private void showMenuSheet() {
        hideSuggestionsAndBlur();
        BrowserTab active = getActiveTab();
        boolean bookmarked = active != null && !active.isNewTab() && db.isBookmarked(active.url);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        int p = UiHelper.dp(this, 12);
        root.setPadding(p, UiHelper.dp(this, 12), p, UiHelper.dp(this, 18));

        Dialog dialog = createBottomSheet(root, false);

        // Quick nav row: Back, Forward, Reload, Bookmark, Share
        LinearLayout quick = new LinearLayout(this);
        quick.setOrientation(LinearLayout.HORIZONTAL);
        quick.setGravity(Gravity.CENTER);
        quick.addView(makeQuickNavBtn("←", "Back", () -> {
            dialog.dismiss();
            if (active != null && active.webView != null && active.webView.canGoBack()) active.webView.goBack();
        }), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        quick.addView(makeQuickNavBtn("→", "Forward", () -> {
            dialog.dismiss();
            if (active != null && active.webView != null && active.webView.canGoForward()) active.webView.goForward();
        }), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        quick.addView(makeQuickNavBtn("↻", "Reload", () -> {
            dialog.dismiss();
            if (active != null && active.webView != null) active.webView.reload();
        }), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        quick.addView(makeQuickNavBtn(bookmarked ? "★" : "☆", bookmarked ? "Saved" : "Star", () -> {
            dialog.dismiss();
            if (active == null || active.isNewTab()) {
                toast("Open a website to bookmark it");
                return;
            }
            if (db.isBookmarked(active.url)) {
                db.removeBookmark(active.url);
                toast("Removed bookmark");
            } else {
                db.upsertBookmark(active.url, active.title);
                toast("Bookmarked");
            }
        }), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        quick.addView(makeQuickNavBtn("↗", "Share", () -> {
            dialog.dismiss();
            if (active != null && !active.isNewTab()) {
                Intent share = new Intent(Intent.ACTION_SEND);
                share.setType("text/plain");
                share.putExtra(Intent.EXTRA_SUBJECT, active.title);
                share.putExtra(Intent.EXTRA_TEXT, active.url);
                startActivity(Intent.createChooser(share, "Share page"));
            }
        }), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        root.addView(quick);
        root.addView(UiHelper.makeDivider(this));

        ScrollView scroll = new ScrollView(this);
        LinearLayout list = new LinearLayout(this);
        list.setOrientation(LinearLayout.VERTICAL);

        list.addView(makeMenuRow("＋", "New tab", () -> {
            dialog.dismiss();
            openNewTab(UrlUtil.NEWTAB_URL, false, null, true);
        }));
        list.addView(makeMenuRow("🕶", "New private tab", () -> {
            dialog.dismiss();
            openNewTab(UrlUtil.NEWTAB_URL, true, null, true);
        }));
        list.addView(makeMenuRow("✦", "Ask AI (Gemini)", () -> {
            dialog.dismiss();
            showAiSheet();
        }));
        list.addView(makeMenuRow("📖", "Reader Mode", () -> {
            dialog.dismiss();
            if (active != null && active.webView != null && !active.isNewTab()) {
                active.webView.evaluateJavascript(PageScripts.TOGGLE_READER_MODE_JS, null);
            } else {
                toast("Open an article first");
            }
        }));
        list.addView(makeMenuRow("★", "Bookmarks", () -> {
            dialog.dismiss();
            showBookmarksSheet();
        }));
        list.addView(makeMenuRow("◷", "History", () -> {
            dialog.dismiss();
            showHistorySheet();
        }));
        list.addView(makeMenuRow("↓", "Downloads", () -> {
            dialog.dismiss();
            showDownloadsSheet();
        }));
        list.addView(makeMenuRow("📁", "Tab groups", () -> {
            dialog.dismiss();
            showGroupDialog(null);
        }));
        list.addView(makeMenuRow("🔍", "Find in page", () -> {
            dialog.dismiss();
            openFindBar();
        }));

        boolean desktopOn = active != null && active.desktopMode;
        list.addView(makeMenuRow("🖥", desktopOn ? "Desktop site: ON" : "Desktop site: OFF", () -> {
            dialog.dismiss();
            if (active == null) return;
            active.desktopMode = !active.desktopMode;
            if (active.webView != null) {
                active.webView.getSettings().setUserAgentString(active.desktopMode ? DESKTOP_UA : null);
                if (!active.isNewTab()) active.webView.reload();
            }
            toast(active.desktopMode ? "Desktop site enabled" : "Mobile site enabled");
        }));

        list.addView(makeMenuRow("⚡", "RAM Saver & Tab Sleeper", () -> {
            dialog.dismiss();
            showRamSaverSheet();
        }));
        list.addView(makeMenuRow("🎨", "Accent Theme (" + accent + ")", () -> {
            dialog.dismiss();
            showAccentSheet();
        }));
        list.addView(makeMenuRow("🗑", "Delete browsing data", () -> {
            dialog.dismiss();
            db.clearHistory();
            CookieManager.getInstance().removeAllCookies(null);
            CookieManager.getInstance().flush();
            for (BrowserTab t : tabs) {
                if (t.webView != null) {
                    t.webView.clearCache(true);
                    t.webView.clearHistory();
                }
            }
            toast("Cleared history, cookies & cache");
        }));

        scroll.addView(list);
        LinearLayout.LayoutParams scLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                (int) (getResources().getDisplayMetrics().heightPixels * 0.56f));
        root.addView(scroll, scLp);
        dialog.show();
    }

    private LinearLayout makeQuickNavBtn(String icon, String label, Runnable onClick) {
        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setGravity(Gravity.CENTER);
        col.setPadding(UiHelper.dp(this, 4), UiHelper.dp(this, 8), UiHelper.dp(this, 4), UiHelper.dp(this, 8));

        TextView ic = new TextView(this);
        ic.setText(icon);
        ic.setTextColor(UiHelper.COLOR_TEXT);
        ic.setTextSize(TypedValue.COMPLEX_UNIT_SP, 18);
        ic.setGravity(Gravity.CENTER);
        col.addView(ic);

        TextView lbl = new TextView(this);
        lbl.setText(label);
        lbl.setTextColor(UiHelper.COLOR_MUTED);
        lbl.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        lbl.setGravity(Gravity.CENTER);
        col.addView(lbl);

        col.setOnClickListener(v -> onClick.run());
        return col;
    }

    private LinearLayout makeMenuRow(String icon, String label, Runnable onClick) {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        int hp = UiHelper.dp(this, 10);
        int vp = UiHelper.dp(this, 12);
        row.setPadding(hp, vp, hp, vp);

        TextView ic = new TextView(this);
        ic.setText(icon);
        ic.setTextColor(UiHelper.COLOR_MUTED);
        ic.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15);
        ic.setGravity(Gravity.CENTER);
        row.addView(ic, new LinearLayout.LayoutParams(UiHelper.dp(this, 28), ViewGroup.LayoutParams.WRAP_CONTENT));

        TextView tv = new TextView(this);
        tv.setText(label);
        tv.setTextColor(UiHelper.COLOR_TEXT);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f);
        tv.setPadding(UiHelper.dp(this, 10), 0, 0, 0);
        row.addView(tv, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        row.setOnClickListener(v -> onClick.run());
        return row;
    }

    // ---- Sheet 2: Tabs & Tab Groups Switcher ----

    private void showTabsSheet() {
        hideSuggestionsAndBlur();
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        Dialog dialog = createBottomSheet(root, true);

        root.addView(makeSheetHeader("Tabs (" + tabs.size() + ")", dialog));

        // Top action strip: + Tab, + Private, + Group, Sleep
        LinearLayout actions = new LinearLayout(this);
        actions.setOrientation(LinearLayout.HORIZONTAL);
        int hp = UiHelper.dp(this, 12);
        actions.setPadding(hp, 0, hp, UiHelper.dp(this, 10));

        TextView newBtn = UiHelper.makeActionButton(
                this, "+ Tab", PageScripts.accentColorInt(accent), Color.WHITE, 10);
        newBtn.setOnClickListener(v -> {
            dialog.dismiss();
            openNewTab(UrlUtil.NEWTAB_URL, false, null, true);
        });
        TextView privBtn = UiHelper.makeActionButton(
                this, "+ Private", UiHelper.COLOR_ELEVATED, UiHelper.COLOR_TEXT, 10);
        privBtn.setOnClickListener(v -> {
            dialog.dismiss();
            openNewTab(UrlUtil.NEWTAB_URL, true, null, true);
        });
        TextView grpBtn = UiHelper.makeActionButton(
                this, "+ Group", UiHelper.COLOR_ELEVATED, UiHelper.COLOR_TEXT, 10);
        grpBtn.setOnClickListener(v -> {
            dialog.dismiss();
            showGroupDialog(null);
        });
        TextView sleepBtn = UiHelper.makeActionButton(
                this, "Sleep", UiHelper.COLOR_ELEVATED, UiHelper.COLOR_TEXT, 10);
        sleepBtn.setOnClickListener(v -> {
            int n = sleepInactiveTabs(null);
            toast(n > 0 ? "Slept " + n + " inactive tab(s)" : "No inactive tabs to sleep");
            dialog.dismiss();
            showTabsSheet();
        });

        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        bLp.rightMargin = UiHelper.dp(this, 6);
        actions.addView(newBtn, bLp);
        actions.addView(privBtn, new LinearLayout.LayoutParams(bLp));
        actions.addView(grpBtn, new LinearLayout.LayoutParams(bLp));
        actions.addView(sleepBtn, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        root.addView(actions);

        // Group pills row
        if (!groups.isEmpty()) {
            HorizontalScrollView hScroll = new HorizontalScrollView(this);
            hScroll.setHorizontalScrollBarEnabled(false);
            LinearLayout gRow = new LinearLayout(this);
            gRow.setOrientation(LinearLayout.HORIZONTAL);
            gRow.setPadding(hp, 0, hp, UiHelper.dp(this, 10));
            for (ProfileDb.TabGroup g : groups) {
                TextView pill = new TextView(this);
                pill.setText(g.name + " ✎");
                pill.setTextColor(UiHelper.groupTextColor(g.color));
                pill.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
                pill.setTypeface(Typeface.DEFAULT_BOLD);
                pill.setPadding(UiHelper.dp(this, 12), UiHelper.dp(this, 6), UiHelper.dp(this, 12), UiHelper.dp(this, 6));
                pill.setBackground(UiHelper.pillBg(this, UiHelper.groupBgColor(g.color), 0, 14, 0));
                pill.setOnClickListener(v -> {
                    dialog.dismiss();
                    showGroupDialog(g);
                });
                LinearLayout.LayoutParams gpLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                gpLp.rightMargin = UiHelper.dp(this, 8);
                gRow.addView(pill, gpLp);
            }
            hScroll.addView(gRow);
            root.addView(hScroll);
        }

        // Scrollable tab cards
        ScrollView scroll = new ScrollView(this);
        LinearLayout list = new LinearLayout(this);
        list.setOrientation(LinearLayout.VERTICAL);
        list.setPadding(hp, 0, hp, UiHelper.dp(this, 18));

        for (BrowserTab t : tabs) {
            boolean isActive = t.id == activeTabId;
            ProfileDb.TabGroup grp = findGroup(t.groupId);

            LinearLayout card = new LinearLayout(this);
            card.setOrientation(LinearLayout.HORIZONTAL);
            card.setGravity(Gravity.CENTER_VERTICAL);
            int cp = UiHelper.dp(this, 12);
            card.setPadding(cp, cp, UiHelper.dp(this, 8), cp);
            int borderColor = isActive ? PageScripts.accentColorInt(accent) : UiHelper.COLOR_BORDER;
            card.setBackground(UiHelper.pillBg(this, UiHelper.COLOR_FRAME, borderColor, 12, isActive ? 2 : 1));

            LinearLayout info = new LinearLayout(this);
            info.setOrientation(LinearLayout.VERTICAL);

            StringBuilder badges = new StringBuilder();
            if (t.isPrivate) badges.append("[Private] ");
            if (t.isSleeping()) badges.append("[Sleeping] ");
            if (grp != null) badges.append("[").append(grp.name).append("] ");

            TextView title = new TextView(this);
            title.setText(badges + (t.title == null || t.title.isEmpty() ? "New Tab" : t.title));
            title.setTextColor(t.isSleeping() ? UiHelper.COLOR_MUTED : UiHelper.COLOR_TEXT);
            title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
            title.setTypeface(isActive ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
            title.setSingleLine(true);
            title.setEllipsize(TextUtils.TruncateAt.END);
            info.addView(title);

            TextView sub = new TextView(this);
            sub.setText(t.isNewTab() ? "bravo://newtab" : t.url);
            sub.setTextColor(UiHelper.COLOR_MUTED);
            sub.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f);
            sub.setSingleLine(true);
            sub.setEllipsize(TextUtils.TruncateAt.END);
            info.addView(sub);

            card.addView(info, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

            if (!groups.isEmpty()) {
                TextView assignBtn = makeMiniBarBtn("📁");
                assignBtn.setOnClickListener(v -> {
                    dialog.dismiss();
                    showAssignGroupSheet(t);
                });
                card.addView(assignBtn);
            }

            TextView closeBtn = makeMiniBarBtn("✕");
            closeBtn.setTextColor(UiHelper.COLOR_MUTED);
            closeBtn.setOnClickListener(v -> {
                closeTab(t.id);
                dialog.dismiss();
                if (!tabs.isEmpty()) showTabsSheet();
            });
            card.addView(closeBtn);

            card.setOnClickListener(v -> {
                dialog.dismiss();
                selectTab(t.id);
            });

            LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            cLp.bottomMargin = UiHelper.dp(this, 8);
            list.addView(card, cLp);
        }

        scroll.addView(list);
        root.addView(scroll, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        dialog.show();
    }

    private ProfileDb.TabGroup findGroup(Long id) {
        if (id == null) return null;
        for (ProfileDb.TabGroup g : groups) {
            if (g.id == id) return g;
        }
        return null;
    }

    private void showAssignGroupSheet(BrowserTab tab) {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        int p = UiHelper.dp(this, 14);
        root.setPadding(p, 0, p, UiHelper.dp(this, 18));
        Dialog dialog = createBottomSheet(root, false);
        root.addView(makeSheetHeader("Assign Tab to Group", dialog));

        for (ProfileDb.TabGroup g : groups) {
            boolean inGrp = Long.valueOf(g.id).equals(tab.groupId);
            TextView btn = UiHelper.makeActionButton(
                    this,
                    inGrp ? ("Remove from " + g.name) : ("Add to " + g.name),
                    UiHelper.groupBgColor(g.color),
                    UiHelper.groupTextColor(g.color),
                    10);
            btn.setOnClickListener(v -> {
                tab.groupId = inGrp ? null : g.id;
                dialog.dismiss();
                showTabsSheet();
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            lp.bottomMargin = UiHelper.dp(this, 8);
            root.addView(btn, lp);
        }
        dialog.show();
    }

    private void showGroupDialog(ProfileDb.TabGroup editing) {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        int p = UiHelper.dp(this, 14);
        root.setPadding(p, 0, p, UiHelper.dp(this, 18));
        Dialog dialog = createBottomSheet(root, false);
        root.addView(makeSheetHeader(editing == null ? "New Tab Group" : "Edit Group: " + editing.name, dialog));

        EditText nameInput = new EditText(this);
        nameInput.setHint("Group name (e.g. Work, Coding, Media)");
        nameInput.setHintTextColor(UiHelper.COLOR_MUTED);
        nameInput.setTextColor(UiHelper.COLOR_TEXT);
        nameInput.setSingleLine(true);
        nameInput.setText(editing != null ? editing.name : "");
        nameInput.setBackground(UiHelper.pillBg(this, UiHelper.COLOR_FRAME, UiHelper.COLOR_BORDER, 10, 1));
        int ip = UiHelper.dp(this, 12);
        nameInput.setPadding(ip, UiHelper.dp(this, 10), ip, UiHelper.dp(this, 10));
        root.addView(nameInput);

        final String[] selectedColor = {editing != null ? editing.color : "amber"};
        String[] colorKeys = {"amber", "cyan", "crimson", "violet", "emerald"};
        int[] colorSwatches = {0xFFF59E0B, 0xFF22D3EE, 0xFFFA1E4E, 0xFFA855F7, 0xFF10B981};
        LinearLayout colorRow = new LinearLayout(this);
        colorRow.setOrientation(LinearLayout.HORIZONTAL);
        colorRow.setPadding(0, UiHelper.dp(this, 12), 0, UiHelper.dp(this, 12));
        final List<View> dots = new ArrayList<>();
        for (int i = 0; i < colorKeys.length; i++) {
            final int idx = i;
            View dot = new View(this);
            dot.setBackground(UiHelper.pillBg(
                    this, colorSwatches[i], selectedColor[0].equals(colorKeys[i]) ? Color.WHITE : 0, 10, 2));
            dot.setOnClickListener(v -> {
                selectedColor[0] = colorKeys[idx];
                for (int j = 0; j < dots.size(); j++) {
                    dots.get(j).setBackground(UiHelper.pillBg(
                            this, colorSwatches[j], selectedColor[0].equals(colorKeys[j]) ? Color.WHITE : 0, 10, 2));
                }
            });
            LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(UiHelper.dp(this, 32), UiHelper.dp(this, 32));
            dLp.rightMargin = UiHelper.dp(this, 10);
            colorRow.addView(dot, dLp);
            dots.add(dot);
        }
        root.addView(colorRow);

        LinearLayout btnRow = new LinearLayout(this);
        btnRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView saveBtn = UiHelper.makeActionButton(
                this, "Save Group", PageScripts.accentColorInt(accent), Color.WHITE, 10);
        saveBtn.setOnClickListener(v -> {
            String clean = nameInput.getText().toString().trim();
            if (clean.isEmpty()) return;
            if (editing != null) {
                editing.name = clean;
                editing.color = selectedColor[0];
                toast("Updated group " + clean);
            } else {
                long gid = nextGroupId++;
                groups.add(new ProfileDb.TabGroup(gid, clean, selectedColor[0], false));
                BrowserTab active = getActiveTab();
                if (active != null) active.groupId = gid;
                toast("Created group " + clean);
            }
            dialog.dismiss();
            showTabsSheet();
        });
        btnRow.addView(saveBtn, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        if (editing != null) {
            TextView sleepBtn = UiHelper.makeActionButton(
                    this, "Sleep", UiHelper.COLOR_ELEVATED, UiHelper.COLOR_TEXT, 10);
            sleepBtn.setOnClickListener(v -> {
                int n = sleepInactiveTabs(editing.id);
                toast("Slept " + n + " tab(s) in " + editing.name);
                dialog.dismiss();
            });
            LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            sLp.leftMargin = UiHelper.dp(this, 8);
            btnRow.addView(sleepBtn, sLp);

            TextView delBtn = UiHelper.makeActionButton(
                    this, "Delete", 0xFF3D1624, 0xFFFDA4AF, 10);
            delBtn.setOnClickListener(v -> {
                groups.remove(editing);
                for (BrowserTab t : tabs) {
                    if (Long.valueOf(editing.id).equals(t.groupId)) t.groupId = null;
                }
                toast("Deleted group");
                dialog.dismiss();
            });
            btnRow.addView(delBtn, new LinearLayout.LayoutParams(sLp));
        }
        root.addView(btnRow);
        dialog.show();
    }

    // ---- Sheet 3: Bookmarks (focus-safe live filter) ----

    private void showBookmarksSheet() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        Dialog dialog = createBottomSheet(root, true);
        root.addView(makeSheetHeader("Bookmarks", dialog));

        int hp = UiHelper.dp(this, 14);
        EditText filter = new EditText(this);
        filter.setHint("Filter bookmarks...");
        filter.setHintTextColor(UiHelper.COLOR_MUTED);
        filter.setTextColor(UiHelper.COLOR_TEXT);
        filter.setSingleLine(true);
        filter.setBackground(UiHelper.pillBg(this, UiHelper.COLOR_FRAME, UiHelper.COLOR_BORDER, 10, 1));
        filter.setPadding(UiHelper.dp(this, 12), UiHelper.dp(this, 8), UiHelper.dp(this, 12), UiHelper.dp(this, 8));
        LinearLayout.LayoutParams fLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        fLp.setMargins(hp, 0, hp, UiHelper.dp(this, 10));
        root.addView(filter, fLp);

        ScrollView scroll = new ScrollView(this);
        LinearLayout list = new LinearLayout(this);
        list.setOrientation(LinearLayout.VERTICAL);
        list.setPadding(hp, 0, hp, UiHelper.dp(this, 18));
        scroll.addView(list);
        root.addView(scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

        List<ProfileDb.Bookmark> all = db.listBookmarks(100);
        Runnable renderList = () -> {
            list.removeAllViews();
            String q = filter.getText().toString().trim().toLowerCase(Locale.US);
            int count = 0;
            for (ProfileDb.Bookmark b : all) {
                if (!q.isEmpty()
                        && !b.title.toLowerCase(Locale.US).contains(q)
                        && !b.url.toLowerCase(Locale.US).contains(q)) {
                    continue;
                }
                count++;
                LinearLayout row = makeListCard(b.title, b.url, () -> {
                    dialog.dismiss();
                    navigateActiveTab(b.url);
                }, "✕", () -> {
                    db.removeBookmark(b.url);
                    all.remove(b);
                    toast("Removed bookmark");
                    dialog.dismiss();
                    showBookmarksSheet();
                });
                list.addView(row);
            }
            if (count == 0) list.addView(makeEmptyHint("No bookmarks yet."));
        };
        filter.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {}
            @Override public void afterTextChanged(Editable s) { renderList.run(); }
        });
        renderList.run();
        dialog.show();
    }

    // ---- Sheet 4: History ----

    private void showHistorySheet() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        Dialog dialog = createBottomSheet(root, true);
        root.addView(makeSheetHeader("History", dialog));

        int hp = UiHelper.dp(this, 14);
        TextView clearBtn = UiHelper.makeActionButton(
                this, "Clear History", UiHelper.COLOR_ELEVATED, UiHelper.COLOR_TEXT, 10);
        clearBtn.setOnClickListener(v -> {
            db.clearHistory();
            toast("Cleared history");
            dialog.dismiss();
        });
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        cLp.setMargins(hp, 0, hp, UiHelper.dp(this, 10));
        root.addView(clearBtn, cLp);

        ScrollView scroll = new ScrollView(this);
        LinearLayout list = new LinearLayout(this);
        list.setOrientation(LinearLayout.VERTICAL);
        list.setPadding(hp, 0, hp, UiHelper.dp(this, 18));
        List<ProfileDb.HistoryItem> items = db.listHistory(80);
        if (items.isEmpty()) {
            list.addView(makeEmptyHint("No browsing history yet."));
        } else {
            for (ProfileDb.HistoryItem h : items) {
                list.addView(makeListCard(h.title, h.url, () -> {
                    dialog.dismiss();
                    navigateActiveTab(h.url);
                }, null, null));
            }
        }
        scroll.addView(list);
        root.addView(scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        dialog.show();
    }

    // ---- Sheet 5: Downloads ----

    private void showDownloadsSheet() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        Dialog dialog = createBottomSheet(root, true);
        root.addView(makeSheetHeader("Downloads", dialog));

        int hp = UiHelper.dp(this, 14);
        LinearLayout btnRow = new LinearLayout(this);
        btnRow.setOrientation(LinearLayout.HORIZONTAL);
        btnRow.setPadding(hp, 0, hp, UiHelper.dp(this, 10));

        TextView openSys = UiHelper.makeActionButton(
                this, "Open Downloads Folder", PageScripts.accentColorInt(accent), Color.WHITE, 10);
        openSys.setOnClickListener(v -> {
            try {
                startActivity(new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS));
            } catch (Exception ignored) {
                toast("Downloads app unavailable");
            }
        });
        TextView clearBtn = UiHelper.makeActionButton(
                this, "Clear List", UiHelper.COLOR_ELEVATED, UiHelper.COLOR_TEXT, 10);
        clearBtn.setOnClickListener(v -> {
            db.clearDownloads();
            toast("Cleared download list");
            dialog.dismiss();
        });
        LinearLayout.LayoutParams lp1 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        lp1.rightMargin = UiHelper.dp(this, 8);
        btnRow.addView(openSys, lp1);
        btnRow.addView(clearBtn, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        root.addView(btnRow);

        ScrollView scroll = new ScrollView(this);
        LinearLayout list = new LinearLayout(this);
        list.setOrientation(LinearLayout.VERTICAL);
        list.setPadding(hp, 0, hp, UiHelper.dp(this, 18));
        List<ProfileDb.DownloadItem> items = db.listDownloads(80);
        if (items.isEmpty()) {
            list.addView(makeEmptyHint("No downloads recorded yet."));
        } else {
            for (ProfileDb.DownloadItem d : items) {
                String sub = (d.totalBytes > 0 ? formatBytes(d.totalBytes) + " • " : "") + d.url;
                list.addView(makeListCard(d.filename, sub, () -> {
                    try {
                        startActivity(new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS));
                    } catch (Exception ignored) {
                    }
                }, null, null));
            }
        }
        scroll.addView(list);
        root.addView(scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        dialog.show();
    }

    // ---- Sheet 6: RAM Saver ----

    private void showRamSaverSheet() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        int hp = UiHelper.dp(this, 14);
        root.setPadding(hp, 0, hp, UiHelper.dp(this, 18));
        Dialog dialog = createBottomSheet(root, false);
        root.addView(makeSheetHeader("RAM Saver & Tab Sleeper", dialog));

        int sleeping = 0;
        for (BrowserTab t : tabs) if (t.isSleeping()) sleeping++;
        int loaded = tabs.size() - sleeping;
        long usedMb = (Runtime.getRuntime().totalMemory() - Runtime.getRuntime().freeMemory()) / (1024 * 1024);

        TextView stats = new TextView(this);
        stats.setText("Loaded tabs: " + loaded
                + "   •   Sleeping tabs: " + sleeping
                + "\nApp heap: " + usedMb + " MB   •   Shield blocked: " + shield.getBlockedCount());
        stats.setTextColor(UiHelper.COLOR_TEXT);
        stats.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        stats.setPadding(UiHelper.dp(this, 12), UiHelper.dp(this, 12), UiHelper.dp(this, 12), UiHelper.dp(this, 12));
        stats.setBackground(UiHelper.pillBg(this, UiHelper.COLOR_FRAME, UiHelper.COLOR_BORDER, 12, 1));
        root.addView(stats);

        TextView sleepNow = UiHelper.makeActionButton(
                this, "Sleep All Inactive Tabs", PageScripts.accentColorInt(accent), Color.WHITE, 10);
        sleepNow.setOnClickListener(v -> {
            int n = sleepInactiveTabs(null);
            toast(n > 0 ? "Slept " + n + " inactive tab(s)" : "No inactive tabs to sleep");
            dialog.dismiss();
        });
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        bLp.topMargin = UiHelper.dp(this, 12);
        root.addView(sleepNow, bLp);

        TextView hint = new TextView(this);
        hint.setText("Background tabs pause immediately when hidden and automatically unload under low phone memory while preserving URLs and Tab Groups.");
        hint.setTextColor(UiHelper.COLOR_MUTED);
        hint.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
        hint.setPadding(0, UiHelper.dp(this, 10), 0, 0);
        root.addView(hint);

        dialog.show();
    }

    // ---- Sheet 7: Accent Theme ----

    private void showAccentSheet() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        int hp = UiHelper.dp(this, 14);
        root.setPadding(hp, 0, hp, UiHelper.dp(this, 18));
        Dialog dialog = createBottomSheet(root, false);
        root.addView(makeSheetHeader("Accent Theme", dialog));

        String[][] themes = {
                {"crimson", "Crimson", "#FA1E4E"},
                {"cyan", "Cyber Cyan", "#00E5FF"},
                {"violet", "Ultraviolet", "#A855F7"},
                {"lime", "Vapor Lime", "#84CC16"},
                {"amber", "Solar Gold", "#F59E0B"}
        };
        for (String[] t : themes) {
            boolean active = t[0].equals(accent);
            int hex = Color.parseColor(t[2]);
            TextView btn = UiHelper.makeActionButton(
                    this,
                    active ? (t[1] + "  ✓") : t[1],
                    active ? UiHelper.withAlpha(hex, 48) : UiHelper.COLOR_FRAME,
                    active ? hex : UiHelper.COLOR_TEXT,
                    10);
            btn.setOnClickListener(v -> {
                accent = t[0];
                db.setAccent(accent);
                applyAccentToProgressBar();
                BrowserTab cur = getActiveTab();
                if (cur != null && cur.isNewTab()) {
                    loadTabUrl(cur, UrlUtil.NEWTAB_URL);
                }
                toast("Theme set to " + t[1]);
                dialog.dismiss();
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            lp.bottomMargin = UiHelper.dp(this, 8);
            root.addView(btn, lp);
        }
        dialog.show();
    }

    // ---- Sheet 8: Ask AI (Gemini Slide-Up Panel) ----

    private void showAiSheet() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        Dialog dialog = createBottomSheet(root, true);
        root.addView(makeSheetHeader("Ask AI (Gemini)", dialog));

        if (aiWebView == null) {
            aiWebView = new WebView(this);
            aiWebView.setBackgroundColor(UiHelper.COLOR_FRAME);
            WebSettings s = aiWebView.getSettings();
            s.setJavaScriptEnabled(true);
            s.setDomStorageEnabled(true);
            s.setDatabaseEnabled(true);
            s.setAllowFileAccess(false);
            s.setAllowContentAccess(false);
            CookieManager.getInstance().setAcceptThirdPartyCookies(aiWebView, true);
            aiWebView.setWebViewClient(new WebViewClient());
            aiWebView.loadUrl("https://gemini.google.com/");
        }
        if (aiWebView.getParent() instanceof ViewGroup) {
            ((ViewGroup) aiWebView.getParent()).removeView(aiWebView);
        }
        aiWebView.onResume();
        root.addView(aiWebView, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        dialog.setOnDismissListener(d -> {
            if (aiWebView != null) {
                aiWebView.onPause();
                if (aiWebView.getParent() instanceof ViewGroup) {
                    ((ViewGroup) aiWebView.getParent()).removeView(aiWebView);
                }
            }
        });
        dialog.show();
    }

    // ---- Shared List Card Helpers ----

    private LinearLayout makeListCard(
            String titleText,
            String subText,
            Runnable onClick,
            String trailingIcon,
            Runnable onTrailing
    ) {
        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.HORIZONTAL);
        card.setGravity(Gravity.CENTER_VERTICAL);
        int p = UiHelper.dp(this, 12);
        card.setPadding(p, UiHelper.dp(this, 10), UiHelper.dp(this, 8), UiHelper.dp(this, 10));
        card.setBackground(UiHelper.pillBg(this, UiHelper.COLOR_FRAME, UiHelper.COLOR_BORDER, 10, 1));

        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        TextView title = new TextView(this);
        title.setText(titleText == null || titleText.isEmpty() ? subText : titleText);
        title.setTextColor(UiHelper.COLOR_TEXT);
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        title.setSingleLine(true);
        title.setEllipsize(TextUtils.TruncateAt.END);
        col.addView(title);

        TextView sub = new TextView(this);
        sub.setText(subText);
        sub.setTextColor(UiHelper.COLOR_MUTED);
        sub.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f);
        sub.setSingleLine(true);
        sub.setEllipsize(TextUtils.TruncateAt.END);
        col.addView(sub);

        card.addView(col, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        card.setOnClickListener(v -> onClick.run());

        if (trailingIcon != null && onTrailing != null) {
            TextView tr = makeMiniBarBtn(trailingIcon);
            tr.setTextColor(UiHelper.COLOR_MUTED);
            tr.setOnClickListener(v -> onTrailing.run());
            card.addView(tr);
        }

        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.bottomMargin = UiHelper.dp(this, 8);
        card.setLayoutParams(lp);
        return card;
    }

    private TextView makeEmptyHint(String msg) {
        TextView tv = new TextView(this);
        tv.setText(msg);
        tv.setTextColor(UiHelper.COLOR_MUTED);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(UiHelper.dp(this, 16), UiHelper.dp(this, 28), UiHelper.dp(this, 16), UiHelper.dp(this, 28));
        return tv;
    }

    private static String formatBytes(long b) {
        if (b < 1024) return b + " B";
        if (b < 1048576) return String.format(Locale.US, "%.1f KB", b / 1024.0);
        return String.format(Locale.US, "%.1f MB", b / 1048576.0);
    }

    private void toast(String msg) {
        Toast.makeText(this, msg, Toast.LENGTH_SHORT).show();
    }

    // ---- Activity Lifecycle & Memory Saving ----

    private void saveNormalSession() {
        List<ProfileDb.SavedTab> out = new ArrayList<>();
        for (BrowserTab t : tabs) {
            if (t.isPrivate) continue;
            out.add(new ProfileDb.SavedTab(
                    t.url == null ? UrlUtil.NEWTAB_URL : t.url,
                    t.title == null ? "New Tab" : t.title,
                    t.id == activeTabId,
                    t.groupId
            ));
        }
        db.saveSession(out, groups);
    }

    @Override
    protected void onPause() {
        super.onPause();
        saveNormalSession();
        BrowserTab active = getActiveTab();
        if (active != null && active.webView != null) {
            active.webView.onPause();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        BrowserTab active = getActiveTab();
        if (active != null && active.webView != null) {
            active.webView.onResume();
        }
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if (level >= TRIM_MEMORY_RUNNING_LOW) {
            sleepInactiveTabs(null);
        }
    }

    @Override
    protected void onDestroy() {
        saveNormalSession();
        for (BrowserTab t : tabs) {
            destroyTabWebView(t);
        }
        if (aiWebView != null) {
            aiWebView.destroy();
            aiWebView = null;
        }
        bgExecutor.shutdownNow();
        if (db != null) db.close();
        super.onDestroy();
    }
}
