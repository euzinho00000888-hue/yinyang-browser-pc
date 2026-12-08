use crate::prefs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

const HOSTS_TXT: &str = include_str!("../assets/hosts.txt");

const EXTRA: &[&str] = &[
    "doubleclick.net", "googlesyndication.com", "googleadservices.com", "google-analytics.com",
    "googletagmanager.com", "googletagservices.com", "adservice.google.com", "pagead2.googlesyndication.com",
    "scorecardresearch.com", "hotjar.com", "taboola.com", "outbrain.com", "criteo.com", "criteo.net",
    "adnxs.com", "amazon-adsystem.com", "pubmatic.com", "rubiconproject.com", "openx.net",
    "moatads.com", "quantserve.com", "adsrvr.org", "casalemedia.com", "smartadserver.com",
    "advertising.com", "yieldmo.com", "bidswitch.net", "3lift.com", "sharethrough.com", "ads.yahoo.com",
    "analytics.yahoo.com", "ads-twitter.com", "static.ads-twitter.com", "ads.linkedin.com",
    "px.ads.linkedin.com", "mathtag.com", "bluekai.com", "demdex.net", "everesttech.net", "krxd.net",
];

pub static BLOCKED: AtomicU64 = AtomicU64::new(0);
pub static ALLOWED: AtomicU64 = AtomicU64::new(0);
static HOSTS_JSON: OnceLock<String> = OnceLock::new();

pub fn hosts_json() -> &'static str {
    HOSTS_JSON.get_or_init(|| {
        let mut v: Vec<String> = HOSTS_TXT
            .lines()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split(|c: char| c == ' ' || c == '\t').last().map(|s| s.to_string()))
            .filter(|h| h.contains('.') && h != "localhost")
            .collect();
        v.extend(EXTRA.iter().map(|s| s.to_string()));
        serde_json::to_string(&v).unwrap_or_else(|_| "[]".to_string())
    })
}

pub fn load_stats() {
    BLOCKED.store(prefs::get_i64(prefs::STAT_BLOCKED, 0).max(0) as u64, Ordering::Relaxed);
    ALLOWED.store(prefs::get_i64(prefs::STAT_ALLOWED, 0).max(0) as u64, Ordering::Relaxed);
}

pub fn persist_stats() {
    prefs::set(prefs::STAT_BLOCKED, serde_json::json!(BLOCKED.load(Ordering::Relaxed)));
    prefs::set(prefs::STAT_ALLOWED, serde_json::json!(ALLOWED.load(Ordering::Relaxed)));
}

pub fn reset_stats() {
    BLOCKED.store(0, Ordering::Relaxed);
    ALLOWED.store(0, Ordering::Relaxed);
    persist_stats();
}

pub fn user_hosts() -> Vec<String> {
    prefs::get_str(prefs::USER_BLOCKLIST, "")
        .split(|c: char| c == ' ' || c == ',' || c == '\n' || c == ';')
        .map(|s| s.trim().to_lowercase())
        .map(|s| s.strip_prefix("*.").map(|x| x.to_string()).unwrap_or(s))
        .filter(|s| !s.is_empty())
        .collect()
}

fn key(host: &str) -> String {
    host.strip_prefix("www.").unwrap_or(host).to_lowercase()
}

pub fn is_site_allowed(host: &str) -> bool {
    prefs::get_list(prefs::ALLOWLIST).contains(&key(host))
}

pub fn set_site_allowed(host: &str, allowed: bool) {
    let k = key(host);
    let mut l = prefs::get_list(prefs::ALLOWLIST);
    l.retain(|x| x != &k);
    if allowed {
        l.push(k);
    }
    prefs::set_list(prefs::ALLOWLIST, &l);
}

const COSMETIC_CSS: &str = "ins.adsbygoogle,.adsbygoogle,[id^='google_ads_iframe'],[id^='div-gpt-ad'],[data-ad-slot],iframe[src*='doubleclick.net'],iframe[src*='googlesyndication'],.ad-banner,.ad-slot,.advertisement,.sponsored-ad,[aria-label='Advertisement'],[aria-label='Publicidade'],.taboola,#taboola-below-article,.OUTBRAIN,.ob-widget,.trc_related_container{display:none!important;visibility:hidden!important;height:0!important}";

pub fn cosmetic_script() -> String {
    let css = serde_json::to_string(COSMETIC_CSS).unwrap_or_default();
    format!(
        "(function(){{if(window.__yyCosmetic)return;window.__yyCosmetic=1;var s=document.createElement('style');s.setAttribute('data-yy','cosmetic');s.textContent={};(document.head||document.documentElement).appendChild(s);}})();",
        css
    )
}
