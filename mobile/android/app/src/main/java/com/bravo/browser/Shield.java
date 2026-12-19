package com.bravo.browser;

import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;

/**
 * Built-in ad and tracker blocker matching desktop Bravo's src/shield.rs.
 * Thread-safe for calls from WebView's IO thread (shouldInterceptRequest).
 */
public final class Shield {
    private static final Set<String> BLOCKED_DOMAINS = new HashSet<>(Arrays.asList(
            // Google / DoubleClick ads & analytics
            "doubleclick.net", "googlesyndication.com", "googleadservices.com",
            "google-analytics.com", "googletagmanager.com", "googletagservices.com",
            "adservice.google.com", "pagead2.googlesyndication.com",
            // Meta / social trackers
            "connect.facebook.net", "pixel.facebook.com", "an.facebook.com",
            "analytics.tiktok.com", "ads.tiktok.com", "ads-twitter.com",
            "static.ads-twitter.com", "analytics.twitter.com", "px.ads.linkedin.com",
            "snap.licdn.com", "tr.snapchat.com", "ct.pinterest.com",
            // Major ad networks & exchanges
            "adnxs.com", "adsrvr.org", "amazon-adsystem.com", "criteo.com",
            "criteo.net", "outbrain.com", "taboola.com", "pubmatic.com",
            "rubiconproject.com", "openx.net", "casalemedia.com", "indexww.com",
            "lijit.com", "sharethrough.com", "smartadserver.com", "yieldmo.com",
            "teads.tv", "media.net", "mgid.com", "revcontent.com",
            "propellerads.com", "popads.net", "popcash.net", "exoclick.com",
            "adsterra.com", "bidswitch.net", "rlcdn.com", "demdex.net",
            "krxd.net", "bluekai.com", "moatads.com", "serving-sys.com",
            "adform.net", "3lift.com", "contextweb.com", "spotxchange.com",
            "tremorhub.com", "innovid.com", "flashtalking.com",
            // Telemetry & session replay trackers
            "hotjar.com", "hotjar.io", "fullstory.com", "mixpanel.com",
            "segment.io", "segment.com", "amplitude.com", "clarity.ms",
            "mouseflow.com", "crazyegg.com", "optimizely.com", "newrelic.com",
            "nr-data.net", "bugsnag.com", "sentry.io", "scorecardresearch.com",
            "quantserve.com", "chartbeat.com", "chartbeat.net", "omtrdc.net",
            "2o7.net", "branch.io", "app.link", "adjust.com", "appsflyer.com",
            "kochava.com", "braze.com", "onesignal.com", "permutive.com",
            "zeotap.com", "tapad.com", "ads.yahoo.com", "analytics.yahoo.com",
            "bat.bing.com", "ads.reddit.com", "events.reddit.com",
            // Additional ad exchanges, popunders, and telemetry beacons
            "2mdn.net", "adblade.com", "adcolony.com", "addthis.com", "adgrx.com",
            "adition.com", "adkernel.com", "admantx.com", "admixer.net", "adroll.com",
            "adsafeprotected.com", "adsymptotic.com", "adtech.de", "adtechus.com",
            "advertising.com", "agkn.com", "amazon-adsystem.eu", "aniview.com",
            "applovin.com", "atdmt.com", "betrad.com", "bidr.io", "bidtellect.com",
            "blueconic.net", "bounceexchange.com", "bttrack.com", "cedexis.com",
            "clickadu.com", "clicktale.net", "connextra.com", "crwdcntrl.net",
            "dotomi.com", "doubleverify.com", "dyntrk.com", "emxdgt.com",
            "everesttech.net", "exelator.com", "eyeota.net", "fastclick.net",
            "fwmrm.net", "gumgum.com", "hilltopads.net", "imrworldwide.com",
            "inmobi.com", "intentiq.com", "ipredictive.com", "kargo.com",
            "kissmetrics.com", "liadm.com", "liveintent.com", "lotame.com",
            "mathtag.com", "mediaplex.com", "mediavine.com", "mookie1.com",
            "mparticle.com", "narrative.io", "nativo.com", "nexac.com",
            "npttech.com", "onetrust.com", "openadstream.com", "parsely.com",
            "pendo.io", "pingdom.net", "pixel.wp.com", "pub.network",
            "quantcount.com", "rfihub.com", "richaudience.com", "rtmark.net",
            "s-onetag.com", "sail-horizon.com", "sharethis.com", "simpli.fi",
            "skimresources.com", "sonobi.com", "sovrn.com", "stickyadstv.com",
            "storygize.net", "taboola.map.fastly.net", "tapjoy.com", "tidaltv.com",
            "trackjs.com", "trafficjunky.net", "tremorvideo.com", "tribalfusion.com",
            "triplelift.com", "turn.com", "undertone.com", "unityads.unity3d.com",
            "vungle.com", "yieldlab.net", "zemanta.com"
    ));

    private final AtomicBoolean enabled;
    private final AtomicLong blockedCount = new AtomicLong(0);

    public Shield(boolean initialEnabled) {
        this.enabled = new AtomicBoolean(initialEnabled);
    }

    public boolean isEnabled() {
        return enabled.get();
    }

    public void setEnabled(boolean value) {
        enabled.set(value);
    }

    public long getBlockedCount() {
        return blockedCount.get();
    }

    public boolean shouldBlock(String rawUrl) {
        if (!enabled.get()) return false;
        String host = UrlUtil.extractHost(rawUrl);
        if (host == null) return false;
        if (matchesHost(host)) {
            blockedCount.incrementAndGet();
            return true;
        }
        return false;
    }

    public static boolean matchesHost(String host) {
        String current = host;
        while (current != null && !current.isEmpty()) {
            if (BLOCKED_DOMAINS.contains(current)) return true;
            int dot = current.indexOf('.');
            if (dot < 0) return false;
            current = current.substring(dot + 1);
        }
        return false;
    }
}
