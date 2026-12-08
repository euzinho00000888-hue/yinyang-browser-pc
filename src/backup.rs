use crate::{ext, prefs, store};
use serde_json::{json, Value};

const KEYS: &[&str] = &[
    "pref_theme", "pref_search_engine", "pref_custom_search_url", "pref_suggestions", "pref_adblock", "pref_cosmetic",
    "pref_block_popups", "pref_https_only", "pref_block_3p_cookies", "pref_strip_params", "pref_send_dnt",
    "pref_js", "pref_desktop", "pref_text_zoom", "pref_clear_on_exit", "pref_break_reminder",
    "pref_home_quote", "pref_restore_tabs", "pref_user_blocklist", "pref_allowlist_sites", "ext_enabled_ids",
    "ext_disabled_ids", "pref_paranoid", "pref_screen_share", "pref_js_allow_sites", "pref_panic_shake", "pref_panic_exit",
];

pub fn export_json() -> String {
    let mut settings = serde_json::Map::new();
    for k in KEYS {
        if let Some(v) = prefs::raw(k) {
            let o = match &v {
                Value::Bool(_) => json!({"t": "b", "v": v}),
                Value::Number(n) if n.is_i64() => json!({"t": "l", "v": v}),
                Value::Number(_) => json!({"t": "f", "v": v}),
                Value::String(_) => json!({"t": "s", "v": v}),
                Value::Array(_) => json!({"t": "ss", "v": v}),
                _ => continue,
            };
            settings.insert(k.to_string(), o);
        }
    }
    let marks: Vec<Value> = store::bookmarks().all().iter().map(|s| json!({"t": s.t, "u": s.u, "d": s.d})).collect();
    let root = json!({
        "app": "yinyang-browser", "format": 1, "created": crate::util::now_ms(),
        "settings": settings, "bookmarks": marks, "extensions": ext::export_user_extensions()
    });
    serde_json::to_string_pretty(&root).unwrap_or_default()
}

/// Aceita também backups gerados pelo app Android (mesmo formato).
pub fn import_json(text: &str) -> Result<(usize, usize, usize), String> {
    let root: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if root.get("app").and_then(|v| v.as_str()) != Some("yinyang-browser") {
        return Err("Este arquivo não é um backup do Yin&Yang".into());
    }
    let mut n_settings = 0;
    if let Some(st) = root.get("settings").and_then(|v| v.as_object()) {
        for k in KEYS {
            let o = match st.get(*k) {
                Some(o) => o,
                None => continue,
            };
            let v = match o.get("v") {
                Some(v) => v.clone(),
                None => continue,
            };
            if *k == prefs::CUSTOM_SEARCH {
                if let Some(s) = v.as_str() {
                    if !s.is_empty() && !crate::util::custom_template_valid(s) {
                        continue;
                    }
                }
            }
            if *k == prefs::BREAK_REMINDER {
                // no Android é string; aqui também
            }
            prefs::set(k, v);
            n_settings += 1;
        }
    }
    let mut sites = Vec::new();
    if let Some(a) = root.get("bookmarks").and_then(|v| v.as_array()) {
        for o in a {
            let u = o.get("u").and_then(|v| v.as_str()).unwrap_or("");
            if u.starts_with("http://") || u.starts_with("https://") {
                sites.push(store::Site {
                    t: o.get("t").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    u: u.to_string(),
                    d: o.get("d").and_then(|v| v.as_i64()).unwrap_or(0),
                });
            }
        }
    }
    let marks = store::bookmarks().add_all(sites);
    let exts = root.get("extensions").map(ext::import_user_extensions).unwrap_or(0);
    Ok((n_settings, marks, exts))
}

pub fn export_html() -> String {
    let mut s = String::from("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n");
    for b in store::bookmarks().all() {
        let title = if b.t.trim().is_empty() { &b.u } else { &b.t };
        s.push_str(&format!("    <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n", crate::util::esc(&b.u), b.d / 1000, crate::util::esc(title)));
    }
    s.push_str("</DL><p>\n");
    s
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

fn attr(attrs_lower: &str, attrs: &str, name: &str) -> Option<String> {
    let pat = format!("{}=\"", name);
    let i = attrs_lower.find(&pat)? + pat.len();
    let j = attrs[i..].find('"')? + i;
    Some(attrs[i..j].to_string())
}

pub fn import_html(text: &str) -> usize {
    let lower = text.to_ascii_lowercase();
    let mut sites = Vec::new();
    let mut pos = 0;
    while let Some(i) = lower[pos..].find("<a ") {
        let start = pos + i;
        let tag_end = match lower[start..].find('>') { Some(e) => start + e, None => break };
        let close = match lower[tag_end..].find("</a>") { Some(c) => tag_end + c, None => break };
        let attrs = &text[start + 3..tag_end];
        let attrs_l = attrs.to_ascii_lowercase();
        let title = unescape(text[tag_end + 1..close].trim());
        if let Some(href) = attr(&attrs_l, attrs, "href") {
            let url = unescape(&href);
            if url.starts_with("http://") || url.starts_with("https://") {
                let d = attr(&attrs_l, attrs, "add_date").and_then(|x| x.parse::<i64>().ok()).map(|x| x * 1000).unwrap_or_else(crate::util::now_ms);
                sites.push(store::Site { t: title, u: url, d });
            }
        }
        pos = close + 4;
    }
    store::bookmarks().add_all(sites)
}
