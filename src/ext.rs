use crate::{prefs, util};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_FILE: usize = 1_000_000;

#[derive(Clone)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub author: String,
    pub matches: Vec<String>,
    pub excludes: Vec<String>,
    pub run_at: String,
    pub css: String,
    pub js: String,
    pub built_in: bool,
    pub default_enabled: bool,
    pub user_script: bool,
}

static DIR: OnceLock<PathBuf> = OnceLock::new();
static CACHE: Mutex<Option<Vec<Extension>>> = Mutex::new(None);

// (manifest, css, js) das extensões embutidas, em ordem alfabética de pasta
const BUILTIN: &[(&str, &str, &str)] = &[
    (include_str!("../assets/ext/cookie-banners/manifest.json"), include_str!("../assets/ext/cookie-banners/content.css"), include_str!("../assets/ext/cookie-banners/content.js")),
    (include_str!("../assets/ext/free-copy/manifest.json"), include_str!("../assets/ext/free-copy/content.css"), include_str!("../assets/ext/free-copy/content.js")),
    (include_str!("../assets/ext/no-autoplay/manifest.json"), "", include_str!("../assets/ext/no-autoplay/content.js")),
    (include_str!("../assets/ext/yang-dark/manifest.json"), "", include_str!("../assets/ext/yang-dark/content.js")),
    (include_str!("../assets/ext/yin-mono/manifest.json"), include_str!("../assets/ext/yin-mono/content.css"), ""),
];

pub fn init(dir: &Path) {
    let d = dir.join("extensions");
    let _ = std::fs::create_dir_all(&d);
    let _ = DIR.set(d);
}

fn user_dir() -> PathBuf {
    DIR.get().cloned().unwrap_or_else(|| PathBuf::from("extensions"))
}

pub fn invalidate() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn str_list(m: &Value, key: &str) -> Vec<String> {
    m.get(key)
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default()
}

fn build(m: &Value, css: &str, js: &str, built_in: bool, user_script: bool) -> Option<Extension> {
    let id = m.get("id")?.as_str()?.to_string();
    let mut matches = str_list(m, "matches");
    if matches.is_empty() {
        matches.push("<all_urls>".to_string());
    }
    let s = |k: &str, d: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or(d).to_string();
    Some(Extension {
        name: s("name", &id),
        description: s("description", ""),
        version: s("version", "1.0"),
        author: s("author", "—"),
        matches,
        excludes: str_list(m, "excludes"),
        run_at: s("run_at", "document_end"),
        css: css.to_string(),
        js: js.to_string(),
        built_in,
        default_enabled: m.get("default_enabled").and_then(|v| v.as_bool()).unwrap_or(false),
        user_script,
        id,
    })
}

pub fn all() -> Vec<Extension> {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = g.as_ref() {
        return c.clone();
    }
    let mut list = Vec::new();
    for (m, css, js) in BUILTIN {
        if let Ok(v) = serde_json::from_str::<Value>(m) {
            if let Some(e) = build(&v, css, js, true, false) {
                list.push(e);
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(user_dir()) {
        let mut dirs: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let m = match std::fs::read_to_string(d.join("manifest.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
                Some(m) => m,
                None => continue,
            };
            let rd_file = |key: &str| -> String {
                let name = m.get(key).and_then(|v| v.as_str()).unwrap_or("");
                if name.is_empty() {
                    return String::new();
                }
                let base = Path::new(name).file_name().map(|n| n.to_owned()).unwrap_or_default();
                std::fs::read_to_string(d.join(base)).unwrap_or_default()
            };
            let us = m.get("user_script").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(e) = build(&m, &rd_file("css"), &rd_file("js"), false, us) {
                list.push(e);
            }
        }
    }
    *g = Some(list.clone());
    list
}

pub fn is_enabled(e: &Extension) -> bool {
    if prefs::get_list(prefs::EXT_ENABLED).contains(&e.id) {
        return true;
    }
    if prefs::get_list(prefs::EXT_DISABLED).contains(&e.id) {
        return false;
    }
    e.default_enabled
}

pub fn set_enabled(id: &str, enabled: bool) {
    let mut on = prefs::get_list(prefs::EXT_ENABLED);
    let mut off = prefs::get_list(prefs::EXT_DISABLED);
    on.retain(|x| x != id);
    off.retain(|x| x != id);
    if enabled { on.push(id.to_string()) } else { off.push(id.to_string()) }
    prefs::set_list(prefs::EXT_ENABLED, &on);
    prefs::set_list(prefs::EXT_DISABLED, &off);
}

pub fn matches_url(pattern: &str, url: &str) -> bool {
    if pattern == "<all_urls>" {
        return url.starts_with("http://") || url.starts_with("https://");
    }
    if util::glob(pattern, url) {
        return true;
    }
    if pattern.contains("://*.") {
        return util::glob(&pattern.replacen("://*.", "://", 1), url);
    }
    false
}

pub fn applies_to(e: &Extension, url: &str) -> bool {
    e.matches.iter().any(|p| matches_url(p, url)) && !e.excludes.iter().any(|p| matches_url(p, url))
}

pub fn active_for(url: &str) -> Vec<Extension> {
    all().into_iter().filter(|e| is_enabled(e) && applies_to(e, url)).collect()
}

pub fn scripts_for(url: &str, run_at: &str) -> Vec<String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Vec::new();
    }
    all()
        .into_iter()
        .filter(|e| e.run_at == run_at && is_enabled(e) && applies_to(e, url))
        .map(|e| build_injection(&e))
        .collect()
}

fn jstr(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

pub fn build_injection(e: &Extension) -> String {
    let guard: String = format!(
        "__yy_ext_{}",
        e.id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect::<String>()
    );
    let mut s = format!("(function(){{if(window.{g})return;window.{g}=1;try{{", g = guard);
    if !e.css.trim().is_empty() {
        s.push_str(&format!(
            "var s=document.createElement('style');s.setAttribute('data-yy-ext',{});s.textContent={};(document.head||document.documentElement).appendChild(s);",
            jstr(&e.id),
            jstr(&e.css)
        ));
    }
    if !e.js.trim().is_empty() {
        s.push('\n');
        s.push_str(&e.js);
        s.push('\n');
    }
    s.push_str(&format!("}}catch(err){{console.warn('[Yin&Yang ext]',err);}}}})();"));
    s
}

fn sanitize_id(id: &str) -> String {
    let s: String = id
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_' || c == '-' { c } else { '-' })
        .take(60)
        .collect();
    if s.is_empty() { "ext".to_string() } else { s }
}

fn write_ext(id: &str, mut manifest: Value, css: &str, js: &str) -> Result<(), String> {
    let dir = user_dir().join(id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if let Some(o) = manifest.as_object_mut() {
        o.remove("css");
        o.remove("js");
        if !css.is_empty() {
            std::fs::write(dir.join("content.css"), css).map_err(|e| e.to_string())?;
            o.insert("css".into(), json!("content.css"));
        }
        if !js.is_empty() {
            std::fs::write(dir.join("content.js"), js).map_err(|e| e.to_string())?;
            o.insert("js".into(), json!("content.js"));
        }
    }
    std::fs::write(dir.join("manifest.json"), serde_json::to_string_pretty(&manifest).unwrap_or_default())
        .map_err(|e| e.to_string())?;
    invalidate();
    Ok(())
}

// ---------- userscripts ----------
pub fn parse_userscript(text: &str, fallback: &str) -> Extension {
    let mut meta: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut inside = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("// ==UserScript==") {
            inside = true;
            continue;
        }
        if line.starts_with("// ==/UserScript==") {
            break;
        }
        if !inside || !line.starts_with("// @") {
            continue;
        }
        let body = line.trim_start_matches("// @").trim();
        let (k, v) = match body.split_once(' ') {
            Some((k, v)) => (k.trim().to_lowercase(), v.trim().to_string()),
            None => (body.to_lowercase(), String::new()),
        };
        meta.entry(k).or_default().push(v);
    }
    let first = |k: &str| meta.get(k).and_then(|v| v.first()).cloned().filter(|s| !s.trim().is_empty());
    let name = first("name").unwrap_or_else(|| fallback.to_string());
    let mut matches: Vec<String> = meta
        .get("match").cloned().unwrap_or_default()
        .into_iter()
        .chain(meta.get("include").cloned().unwrap_or_default())
        .filter(|s| !s.trim().is_empty() && !s.starts_with('/'))
        .collect();
    if matches.is_empty() {
        matches.push("<all_urls>".into());
    }
    let run_at = if first("run-at").as_deref() == Some("document-start") { "document_start" } else { "document_end" };
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let mut h: u32 = 5381;
    for b in format!("{}{}", name, text.len()).bytes() {
        h = h.wrapping_mul(33).wrapping_add(b as u32);
    }
    let id = format!("us-{}-{:x}", if slug.is_empty() { "script".to_string() } else { slug }, h);
    let shim = "var unsafeWindow=window;function GM_addStyle(c){var s=document.createElement('style');s.textContent=c;(document.head||document.documentElement).appendChild(s);return s;}function GM_log(){console.log.apply(console,arguments);}\n";
    Extension {
        id,
        name,
        description: first("description").unwrap_or_else(|| "Userscript importado".into()),
        version: first("version").unwrap_or_else(|| "1.0".into()),
        author: first("author").unwrap_or_else(|| "desconhecido".into()),
        matches,
        excludes: meta.get("exclude").cloned().unwrap_or_default(),
        run_at: run_at.to_string(),
        css: String::new(),
        js: format!("{}{}", shim, text),
        built_in: false,
        default_enabled: true,
        user_script: true,
    }
}

fn manifest_of(e: &Extension) -> Value {
    json!({
        "id": e.id, "name": e.name, "description": e.description, "version": e.version, "author": e.author,
        "matches": e.matches, "excludes": e.excludes, "run_at": e.run_at, "user_script": e.user_script,
        "default_enabled": true
    })
}

pub fn install_userscript(text: &str, fallback: &str) -> Result<String, String> {
    let t: String = text.chars().take(MAX_FILE).collect();
    let e = parse_userscript(&t, fallback);
    write_ext(&sanitize_id(&e.id), manifest_of(&e), "", &e.js)?;
    Ok(e.name)
}

pub fn install_fields(name: &str, matches: &str, css: &str, js: &str) -> Result<String, String> {
    if css.trim().is_empty() && js.trim().is_empty() {
        return Err("Informe pelo menos um CSS ou JavaScript".into());
    }
    let ms: Vec<String> = matches
        .split(|c: char| c == '\n' || c == ',' || c == ' ')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let ms = if ms.is_empty() { vec!["<all_urls>".to_string()] } else { ms };
    let id = format!("custom-{}-{:x}", sanitize_id(name), util::now_ms());
    let nm = if name.trim().is_empty() { "Minha extensão" } else { name.trim() };
    let m = json!({"id": id, "name": nm, "description": "Extensão criada no próprio navegador", "version": "1.0",
        "author": "Você", "matches": ms, "run_at": "document_end", "default_enabled": true});
    write_ext(&id, m, &css.chars().take(MAX_FILE).collect::<String>(), &js.chars().take(MAX_FILE).collect::<String>())?;
    Ok(nm.to_string())
}

pub fn install_zip(path: &Path) -> Result<String, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut ar = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut files: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
    let mut count = 0;
    for i in 0..ar.len() {
        let mut ent = ar.by_index(i).map_err(|e| e.to_string())?;
        if ent.is_dir() {
            continue;
        }
        count += 1;
        if count > 20 {
            return Err("Pacote com arquivos demais".into());
        }
        let name = Path::new(ent.name()).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !(name.ends_with(".json") || name.ends_with(".js") || name.ends_with(".css")) {
            continue;
        }
        let mut buf = Vec::new();
        (&mut ent).take(MAX_FILE as u64 + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
        if buf.len() > MAX_FILE {
            return Err(format!("Arquivo grande demais: {}", name));
        }
        files.insert(name, buf);
    }
    let mb = files.get("manifest.json").ok_or("manifest.json não encontrado")?;
    let mut m: Value = serde_json::from_slice(mb).map_err(|e| e.to_string())?;
    let id = sanitize_id(m.get("id").and_then(|v| v.as_str()).ok_or("manifest sem id")?);
    let get = |key: &str| -> String {
        let n = m.get(key).and_then(|v| v.as_str()).unwrap_or("");
        let base = Path::new(n).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        files.get(&base).map(|b| String::from_utf8_lossy(b).to_string()).unwrap_or_default()
    };
    let (css, js) = (get("css"), get("js"));
    if let Some(o) = m.as_object_mut() {
        o.insert("id".into(), json!(id));
        o.insert("default_enabled".into(), json!(true));
    }
    let name = m.get("name").and_then(|v| v.as_str()).unwrap_or(&id).to_string();
    write_ext(&id, m, &css, &js)?;
    Ok(name)
}

pub fn export_user_extensions() -> Value {
    let mut arr = Vec::new();
    if let Ok(rd) = std::fs::read_dir(user_dir()) {
        for d in rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()) {
            if let Ok(m) = std::fs::read_to_string(d.join("manifest.json")) {
                let css = std::fs::read_to_string(d.join("content.css")).unwrap_or_default();
                let js = std::fs::read_to_string(d.join("content.js")).unwrap_or_default();
                arr.push(json!({"manifest": m, "css": css, "js": js}));
            }
        }
    }
    Value::Array(arr)
}

pub fn import_user_extensions(arr: &Value) -> usize {
    let mut n = 0;
    if let Some(a) = arr.as_array() {
        for o in a {
            let m = o.get("manifest").and_then(|v| v.as_str()).and_then(|t| serde_json::from_str::<Value>(t).ok());
            if let Some(mut m) = m {
                if let Some(id) = m.get("id").and_then(|v| v.as_str()).map(sanitize_id) {
                    if let Some(ob) = m.as_object_mut() {
                        ob.insert("id".into(), json!(id));
                    }
                    let css = o.get("css").and_then(|v| v.as_str()).unwrap_or("");
                    let js = o.get("js").and_then(|v| v.as_str()).unwrap_or("");
                    if write_ext(&id, m, css, js).is_ok() {
                        n += 1;
                    }
                }
            }
        }
    }
    n
}

pub fn remove(id: &str) {
    if let Ok(rd) = std::fs::read_dir(user_dir()) {
        for d in rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()) {
            let mid = std::fs::read_to_string(d.join("manifest.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|m| m.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .unwrap_or_default();
            if mid == id {
                let _ = std::fs::remove_dir_all(&d);
            }
        }
    }
    invalidate();
}
