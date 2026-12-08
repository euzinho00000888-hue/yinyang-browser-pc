use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

type Inner = (Map<String, Value>, PathBuf);
static P: OnceLock<Mutex<Inner>> = OnceLock::new();

pub const THEME: &str = "pref_theme";
pub const SEARCH_ENGINE: &str = "pref_search_engine";
pub const CUSTOM_SEARCH: &str = "pref_custom_search_url";
pub const SUGGESTIONS: &str = "pref_suggestions";
pub const ADBLOCK: &str = "pref_adblock";
pub const COSMETIC: &str = "pref_cosmetic";
pub const BLOCK_POPUPS: &str = "pref_block_popups";
pub const HTTPS_ONLY: &str = "pref_https_only";
pub const STRIP_PARAMS: &str = "pref_strip_params";
pub const SEND_DNT: &str = "pref_send_dnt";
pub const JS_ENABLED: &str = "pref_js";
pub const TEXT_ZOOM: &str = "pref_text_zoom";
pub const CLEAR_ON_EXIT: &str = "pref_clear_on_exit";
pub const BREAK_REMINDER: &str = "pref_break_reminder";
pub const SHOW_QUOTE: &str = "pref_home_quote";
pub const RESTORE_TABS: &str = "pref_restore_tabs";
pub const USER_BLOCKLIST: &str = "pref_user_blocklist";
pub const ALLOWLIST: &str = "pref_allowlist_sites";
pub const STAT_BLOCKED: &str = "stat_blocked_total";
pub const STAT_ALLOWED: &str = "stat_allowed_total";
pub const EXT_ENABLED: &str = "ext_enabled_ids";
pub const EXT_DISABLED: &str = "ext_disabled_ids";
pub const PARANOID: &str = "pref_paranoid";
pub const JS_ALLOW: &str = "pref_js_allow_sites";
pub const PANIC_EXIT: &str = "pref_panic_exit";
pub const PIN_HASH: &str = "pref_pin_hash";
pub const PIN_SALT: &str = "pref_pin_salt";

pub fn init(dir: &Path) {
    let path = dir.join("prefs.json");
    let map = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let _ = P.set(Mutex::new((map, path)));
}

fn with<R>(f: impl FnOnce(&mut Inner) -> R) -> R {
    let m = P.get().expect("prefs não iniciadas");
    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut g)
}

fn save(s: &Inner) {
    let text = serde_json::to_string_pretty(&Value::Object(s.0.clone())).unwrap_or_default();
    let _ = std::fs::write(&s.1, text);
}

pub fn get_bool(k: &str, d: bool) -> bool {
    with(|s| s.0.get(k).and_then(|v| v.as_bool()).unwrap_or(d))
}

pub fn get_str(k: &str, d: &str) -> String {
    with(|s| s.0.get(k).and_then(|v| v.as_str().map(|x| x.to_string())).unwrap_or_else(|| d.to_string()))
}

pub fn get_i64(k: &str, d: i64) -> i64 {
    with(|s| s.0.get(k).and_then(|v| v.as_i64()).unwrap_or(d))
}

pub fn get_list(k: &str) -> Vec<String> {
    with(|s| {
        s.0.get(k)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|y| y.to_string())).collect())
            .unwrap_or_default()
    })
}

pub fn set(k: &str, v: Value) {
    with(|s| {
        s.0.insert(k.to_string(), v);
        save(s);
    })
}

pub fn set_list(k: &str, list: &[String]) {
    set(k, Value::Array(list.iter().map(|x| Value::String(x.clone())).collect()));
}

pub fn remove(k: &str) {
    with(|s| {
        s.0.remove(k);
        save(s);
    })
}

pub fn raw(k: &str) -> Option<Value> {
    with(|s| s.0.get(k).cloned())
}
