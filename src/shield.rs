use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::url_util::extract_host;

/// Bundled ad and tracker domains for Shield.
/// shortcut: static list instead of full EasyList parser, upgrade to adblock-rust if users need cosmetic filters
const BLOCKED_DOMAINS: &[&str] = &[
    // Google / DoubleClick ads & analytics
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "googletagservices.com",
    "adservice.google.com",
    "pagead2.googlesyndication.com",
    // Meta / social trackers
    "connect.facebook.net",
    "pixel.facebook.com",
    "an.facebook.com",
    "analytics.tiktok.com",
    "ads.tiktok.com",
    "ads-twitter.com",
    "static.ads-twitter.com",
    "analytics.twitter.com",
    "px.ads.linkedin.com",
    "snap.licdn.com",
    "tr.snapchat.com",
    "ct.pinterest.com",
    // Major ad networks & exchanges
    "adnxs.com",
    "adsrvr.org",
    "amazon-adsystem.com",
    "criteo.com",
    "criteo.net",
    "outbrain.com",
    "taboola.com",
    "pubmatic.com",
    "rubiconproject.com",
    "openx.net",
    "casalemedia.com",
    "indexww.com",
    "lijit.com",
    "sharethrough.com",
    "smartadserver.com",
    "yieldmo.com",
    "teads.tv",
    "media.net",
    "mgid.com",
    "revcontent.com",
    "propellerads.com",
    "popads.net",
    "popcash.net",
    "exoclick.com",
    "adsterra.com",
    "bidswitch.net",
    "rlcdn.com",
    "demdex.net",
    "krxd.net",
    "bluekai.com",
    "moatads.com",
    "serving-sys.com",
    "adform.net",
    "3lift.com",
    "contextweb.com",
    "spotxchange.com",
    "tremorhub.com",
    "innovid.com",
    "flashtalking.com",
    // Telemetry & session replay trackers
    "hotjar.com",
    "hotjar.io",
    "fullstory.com",
    "mixpanel.com",
    "segment.io",
    "segment.com",
    "amplitude.com",
    "clarity.ms",
    "mouseflow.com",
    "crazyegg.com",
    "optimizely.com",
    "newrelic.com",
    "nr-data.net",
    "bugsnag.com",
    "sentry.io",
    "scorecardresearch.com",
    "quantserve.com",
    "chartbeat.com",
    "chartbeat.net",
    "omtrdc.net",
    "2o7.net",
    "branch.io",
    "app.link",
    "adjust.com",
    "appsflyer.com",
    "kochava.com",
    "braze.com",
    "onesignal.com",
    "permutive.com",
    "zeotap.com",
    "tapad.com",
    "ads.yahoo.com",
    "analytics.yahoo.com",
    "bat.bing.com",
    "ads.reddit.com",
    "events.reddit.com",
    // Additional ad exchanges, popunders, and telemetry beacons
    "2mdn.net",
    "adblade.com",
    "adcolony.com",
    "addthis.com",
    "adgrx.com",
    "adition.com",
    "adkernel.com",
    "admantx.com",
    "admixer.net",
    "adroll.com",
    "adsafeprotected.com",
    "adsymptotic.com",
    "adtech.de",
    "adtechus.com",
    "advertising.com",
    "agkn.com",
    "amazon-adsystem.eu",
    "aniview.com",
    "applovin.com",
    "atdmt.com",
    "betrad.com",
    "bidr.io",
    "bidtellect.com",
    "blueconic.net",
    "bounceexchange.com",
    "bttrack.com",
    "cedexis.com",
    "clickadu.com",
    "clicktale.net",
    "connextra.com",
    "crwdcntrl.net",
    "dotomi.com",
    "doubleverify.com",
    "dyntrk.com",
    "emxdgt.com",
    "everesttech.net",
    "exelator.com",
    "eyeota.net",
    "fastclick.net",
    "fwmrm.net",
    "gumgum.com",
    "hilltopads.net",
    "imrworldwide.com",
    "inmobi.com",
    "intentiq.com",
    "ipredictive.com",
    "kargo.com",
    "kissmetrics.com",
    "liadm.com",
    "liveintent.com",
    "lotame.com",
    "mathtag.com",
    "mediaplex.com",
    "mediavine.com",
    "mookie1.com",
    "mparticle.com",
    "narrative.io",
    "nativo.com",
    "nexac.com",
    "npttech.com",
    "onetrust.com",
    "openadstream.com",
    "parsely.com",
    "pendo.io",
    "pingdom.net",
    "pixel.wp.com",
    "pub.network",
    "quantcount.com",
    "rfihub.com",
    "richaudience.com",
    "rtmark.net",
    "s-onetag.com",
    "sail-horizon.com",
    "sharethis.com",
    "simpli.fi",
    "skimresources.com",
    "sonobi.com",
    "sovrn.com",
    "stickyadstv.com",
    "storygize.net",
    "taboola.map.fastly.net",
    "tapjoy.com",
    "tidaltv.com",
    "trackjs.com",
    "trafficjunky.net",
    "tremorvideo.com",
    "tribalfusion.com",
    "triplelift.com",
    "turn.com",
    "undertone.com",
    "unityads.unity3d.com",
    "vungle.com",
    "yieldlab.net",
    "zemanta.com",
];

pub struct Shield {
    domains: HashSet<&'static str>,
    enabled: AtomicBool,
    blocked_count: AtomicU64,
}

impl Shield {
    pub fn new(enabled: bool) -> Self {
        Self {
            domains: BLOCKED_DOMAINS.iter().copied().collect(),
            enabled: AtomicBool::new(enabled),
            blocked_count: AtomicU64::new(0),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn blocked_count(&self) -> u64 {
        self.blocked_count.load(Ordering::Relaxed)
    }

    pub fn record_blocked(&self) {
        self.blocked_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Returns true if the URL's host (or any parent domain) is in the blocklist.
    pub fn should_block(&self, raw_url: &str) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let Some(host) = extract_host(raw_url) else {
            return false;
        };
        if self.matches_host(&host) {
            self.blocked_count.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        false
    }

    fn matches_host(&self, host: &str) -> bool {
        let mut current = host;
        loop {
            if self.domains.contains(current) {
                return true;
            }
            match current.find('.') {
                Some(idx) => current = &current[idx + 1..],
                None => return false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_exact_and_subdomain_matches() {
        let shield = Shield::new(true);
        assert!(shield.should_block("https://doubleclick.net/pixel.gif"));
        assert!(shield.should_block("https://ads.sub.doubleclick.net/js"));
        assert!(!shield.should_block("https://rust-lang.org/learn"));
        assert_eq!(shield.blocked_count(), 2);
    }

    #[test]
    fn respects_disabled_toggle() {
        let shield = Shield::new(false);
        assert!(!shield.should_block("https://doubleclick.net/pixel.gif"));
        assert_eq!(shield.blocked_count(), 0);
    }
}
