#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod adblock;
mod backup;
mod ext;
mod pages;
mod prefs;
mod server;
mod store;
mod util;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Fullscreen, Window, WindowBuilder};
use wry::{PageLoadEvent, Rect, WebView, WebViewBuilder};

const CHROME_HTML: &str = include_str!("../assets/chrome.html");
const INIT_JS: &str = include_str!("../assets/init.js");
const READER_JS: &str = include_str!("../assets/reader.js");
const BASE_STRIP: f64 = 86.0;
const DARK_CSS: &str = "html{filter:invert(1) hue-rotate(180deg)!important;background:#fff!important}img,video,picture,canvas,svg image,[style*=\"background-image\"]{filter:invert(1) hue-rotate(180deg)!important}";

static DATA: OnceLock<PathBuf> = OnceLock::new();
static DLS: Mutex<Vec<DlItem>> = Mutex::new(Vec::new());
static DL_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
struct DlItem {
    id: u64,
    name: String,
    url: String,
    path: Option<PathBuf>,
    status: &'static str,
    private: bool,
}

enum UserEvent {
    Chrome(String),
    Content(u64, String),
    Started(u64, String),
    Finished(u64, String),
    Title(u64, String),
    NewWindow(u64, String),
    Popup(u64),
    Load(u64, String),
    Toast(String),
    Suggest(u64, Vec<String>),
    Picked(String, Option<PathBuf>),
    DlChanged(Option<String>),
    Tick,
}

fn data_dir() -> PathBuf {
    DATA.get().cloned().unwrap_or_else(|| PathBuf::from("."))
}

fn jstr(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

fn normalize(u: &str) -> String {
    if u == "about:blank" || server::is_home(u) { String::new() } else { u.to_string() }
}

fn page_cfg() -> Value {
    json!({
        "adblock": prefs::get_bool(prefs::ADBLOCK, true),
        "cosmetic": prefs::get_bool(prefs::COSMETIC, true),
        "allowed": prefs::get_list(prefs::ALLOWLIST),
        "user_hosts": adblock::user_hosts(),
        "paranoid": prefs::get_bool(prefs::PARANOID, false),
        "js_allow": prefs::get_list(prefs::JS_ALLOW),
        "js": prefs::get_bool(prefs::JS_ENABLED, true),
        "dnt": prefs::get_bool(prefs::SEND_DNT, true),
        "strip": prefs::get_bool(prefs::STRIP_PARAMS, true),
        "https": prefs::get_bool(prefs::HTTPS_ONLY, true),
    })
}

fn build_init() -> String {
    INIT_JS.replace("__CFG__", &page_cfg().to_string()).replace("__HOSTS__", adblock::hosts_json())
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: wry::dpi::LogicalPosition::new(x, y).into(),
        size: wry::dpi::LogicalSize::new(w.max(1.0), h.max(1.0)).into(),
    }
}

fn hash_pin(salt: &str, pin: &str) -> String {
    let mut h = Sha256::new();
    h.update(salt.as_bytes());
    h.update(pin.as_bytes());
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect::<String>()
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let mut p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let path = Path::new(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "download".into());
    let ext = path.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let mut n = 1;
    while p.exists() {
        p = dir.join(format!("{} ({}){}", stem, n, ext));
        n += 1;
    }
    p
}

fn probe(host: &str, port: u16) -> bool {
    use std::net::ToSocketAddrs;
    match (host, port).to_socket_addrs() {
        Ok(mut it) => it.any(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok()),
        Err(_) => true, // sem DNS: deixa o WebView mostrar o erro dele
    }
}

fn spawn_upgrade(px: EventLoopProxy<UserEvent>, id: u64, http_url: String) {
    std::thread::spawn(move || {
        let host = util::host_of(&http_url).unwrap_or_default();
        let target = if probe(&host, 443) {
            util::upgrade_https(&http_url)
        } else {
            pages::fallback_url(&http_url, &host)
        };
        let _ = px.send_event(UserEvent::Load(id, target));
    });
}

fn fetch_suggestions(q: &str) -> Vec<String> {
    let url = format!("https://duckduckgo.com/ac/?type=list&q={}", util::encode(q));
    let resp = match ureq::get(&url).timeout(Duration::from_secs(3)).set("User-Agent", "YinYangBrowser").call() {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let text = match resp.into_string() {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    v.get(1)
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).take(6).collect())
        .unwrap_or_default()
}

fn nav_allowed(px: &EventLoopProxy<UserEvent>, id: u64, url: &str) -> bool {
    let lower = url.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("about:") || lower.starts_with("blob:") {
        return true;
    }
    for p in ["mailto:", "tel:", "sms:", "geo:"] {
        if lower.starts_with(p) {
            let _ = open::that(url);
            return false;
        }
    }
    if lower.starts_with("browser://") || lower.starts_with("yinyang://") {
        if let Some(u) = util::from_input(url) {
            let _ = px.send_event(UserEvent::Load(id, u));
        }
        return false;
    }
    let scheme = lower.split(':').next().unwrap_or("").to_string();
    let _ = px.send_event(UserEvent::Toast(format!("Yang bloqueou um link para outro app ({}:)", scheme)));
    false
}

fn content_ipc(id: u64, px: &EventLoopProxy<UserEvent>, ui: &Arc<AtomicU64>, body: &str) {
    if body.len() > 400 {
        return;
    }
    let v: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return,
    };
    match v["t"].as_str().unwrap_or("") {
        "ui" => ui.store(util::now_ms().max(0) as u64, Ordering::Relaxed),
        "blk" | "url" | "key" => {
            let _ = px.send_event(UserEvent::Content(id, body.to_string()));
        }
        _ => {}
    }
}

// ---------- janelas e views ----------
struct Host {
    window: Window,
    #[cfg(target_os = "linux")]
    fixed: gtk::Fixed,
}

#[cfg(target_os = "linux")]
fn attach(host: &Host, b: WebViewBuilder<'_>) -> wry::Result<WebView> {
    use wry::WebViewBuilderExtUnix;
    b.build_gtk(&host.fixed)
}

#[cfg(not(target_os = "linux"))]
fn attach(host: &Host, b: WebViewBuilder<'_>) -> wry::Result<WebView> {
    b.build_as_child(&host.window)
}

struct Tab {
    id: u64,
    wv: WebView,
    private: bool,
    url: String,
    title: String,
    loading: bool,
    blocked: u64,
    popups: u64,
    quick: HashSet<String>,
    stale: bool,
}

struct App {
    host: Host,
    proxy: EventLoopProxy<UserEvent>,
    chrome: WebView,
    tabs: Vec<Tab>,
    active: u64,
    next_id: u64,
    mode_full: bool,
    chrome_h: f64,
    zen: bool,
    locked: bool,
    blurred_at: Option<Instant>,
    quit: bool,
    down: bool,
    suggest_seq: Arc<AtomicU64>,
    local_sugg: Vec<Value>,
    last_break: Instant,
}

impl App {
    fn new(host: Host, proxy: EventLoopProxy<UserEvent>) -> App {
        let (w, _h) = {
            let s = host.window.inner_size();
            let f = host.window.scale_factor();
            (s.width as f64 / f, s.height as f64 / f)
        };
        let px = proxy.clone();
        let chrome = attach(
            &host,
            WebViewBuilder::new()
                .with_bounds(rect(0.0, 0.0, w, BASE_STRIP))
                .with_html(CHROME_HTML)
                .with_ipc_handler(move |req: wry::http::Request<String>| {
                    let _ = px.send_event(UserEvent::Chrome(req.body().clone()));
                }),
        )
        .expect("não foi possível criar a interface do navegador");
        let has_pin = !prefs::get_str(prefs::PIN_HASH, "").is_empty();
        let mut app = App {
            host,
            proxy,
            chrome,
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            mode_full: false,
            chrome_h: BASE_STRIP,
            zen: false,
            locked: has_pin,
            blurred_at: None,
            quit: false,
            down: false,
            suggest_seq: Arc::new(AtomicU64::new(0)),
            local_sugg: Vec::new(),
            last_break: Instant::now(),
        };
        app.restore_session();
        if app.tabs.is_empty() {
            app.create_tab(None, false);
        }
        app
    }

    // ----- utilidades -----
    fn win_size(&self) -> (f64, f64) {
        let s = self.host.window.inner_size();
        let f = self.host.window.scale_factor();
        (s.width as f64 / f, s.height as f64 / f)
    }

    fn tab_idx(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
    fn tab(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }
    fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    fn push(&self, v: Value) {
        let _ = self.chrome.evaluate_script(&format!("window.yy&&window.yy.on({});", v));
    }
    fn toast(&self, m: &str) {
        self.push(json!({"t": "toast", "m": m}));
    }
    fn eval(&self, id: u64, js: &str) {
        if let Some(t) = self.tab(id) {
            let _ = t.wv.evaluate_script(js);
        }
    }

    fn push_state(&self) {
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .map(|t| {
                json!({
                    "id": t.id, "title": t.title, "url": t.url, "disp": util::display_host(&t.url),
                    "private": t.private, "loading": t.loading, "home": t.url.is_empty(),
                    "secure": util::is_https(&t.url), "blocked": t.blocked + t.popups,
                    "letter": util::first_letter(&t.title, &t.url)
                })
            })
            .collect();
        let act = self.tab(self.active);
        let bookmarked = act.map(|t| !t.url.is_empty() && store::bookmarks().contains(&t.url)).unwrap_or(false);
        let title = act.map(|t| t.title.clone()).unwrap_or_default();
        self.host.window.set_title(&if title.is_empty() { "Yin&Yang".to_string() } else { format!("{} — Yin&Yang", title) });
        self.push(json!({
            "t": "state", "tabs": tabs, "active": self.active,
            "theme": prefs::get_str(prefs::THEME, "system"), "zen": self.zen, "bookmarked": bookmarked,
            "paranoid": prefs::get_bool(prefs::PARANOID, false), "engine": util::current_engine_name()
        }));
    }

    fn layout(&mut self) {
        let (w, h) = self.win_size();
        let full = self.mode_full || self.locked;
        let strip = if self.zen && !full { 0.0 } else { self.chrome_h };
        if full {
            let _ = self.chrome.set_bounds(rect(0.0, 0.0, w, h));
            let _ = self.chrome.set_visible(true);
        } else if strip <= 0.0 {
            let _ = self.chrome.set_visible(false);
        } else {
            let _ = self.chrome.set_bounds(rect(0.0, 0.0, w, strip));
            let _ = self.chrome.set_visible(true);
        }
        for t in &self.tabs {
            let show = t.id == self.active && !full;
            if show {
                let _ = t.wv.set_bounds(rect(0.0, strip, w, (h - strip).max(1.0)));
            }
            let _ = t.wv.set_visible(show);
        }
    }

    // ----- abas -----
    fn build_view(&self, id: u64, private: bool, start: &str, ui: Arc<AtomicU64>) -> Result<WebView, String> {
        let (w, h) = self.win_size();
        let px = self.proxy.clone();
        let init = build_init();
        let b = WebViewBuilder::new()
            .with_bounds(rect(0.0, self.chrome_h, w, (h - self.chrome_h).max(1.0)))
            .with_incognito(private)
            .with_initialization_script(&init)
            .with_url(start)
            .with_ipc_handler({
                let px = px.clone();
                let ui = ui.clone();
                move |req: wry::http::Request<String>| content_ipc(id, &px, &ui, req.body())
            })
            .with_navigation_handler({
                let px = px.clone();
                move |u: String| nav_allowed(&px, id, &u)
            })
            .with_new_window_req_handler({
                let px = px.clone();
                let ui = ui.clone();
                move |u: String| {
                    let web = u.starts_with("http://") || u.starts_with("https://");
                    let last = ui.load(Ordering::Relaxed) as i64;
                    let recent = util::now_ms() - last < 2000;
                    if web && (recent || !prefs::get_bool(prefs::BLOCK_POPUPS, true)) {
                        let _ = px.send_event(UserEvent::NewWindow(id, u));
                    } else {
                        let _ = px.send_event(UserEvent::Popup(id));
                    }
                    false
                }
            })
            .with_document_title_changed_handler({
                let px = px.clone();
                move |t: String| {
                    let _ = px.send_event(UserEvent::Title(id, t));
                }
            })
            .with_on_page_load_handler({
                let px = px.clone();
                move |ev: PageLoadEvent, u: String| {
                    let _ = match ev {
                        PageLoadEvent::Started => px.send_event(UserEvent::Started(id, u)),
                        PageLoadEvent::Finished => px.send_event(UserEvent::Finished(id, u)),
                    };
                }
            })
            .with_download_started_handler({
                let px = px.clone();
                move |url: String, path: &mut PathBuf| {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| "download".to_string());
                    let dir = dirs::download_dir().unwrap_or_else(std::env::temp_dir);
                    let target = unique_path(&dir, &name);
                    *path = target.clone();
                    let did = DL_ID.fetch_add(1, Ordering::Relaxed);
                    if let Ok(mut g) = DLS.lock() {
                        g.push(DlItem { id: did, name: name.clone(), url, path: Some(target), status: "downloading", private });
                    }
                    let _ = px.send_event(UserEvent::DlChanged(Some(format!("Baixando {}…", name))));
                    true
                }
            })
            .with_download_completed_handler({
                let px = px.clone();
                move |url: String, path: Option<PathBuf>, ok: bool| {
                    let mut name = String::new();
                    if let Ok(mut g) = DLS.lock() {
                        if let Some(it) = g.iter_mut().rev().find(|i| i.status == "downloading" && (i.url == url || path.as_ref() == i.path.as_ref())) {
                            it.status = if ok { "done" } else { "failed" };
                            if path.is_some() {
                                it.path = path.clone();
                            }
                            name = it.name.clone();
                        }
                    }
                    let msg = if ok { format!("Download concluído: {}", name) } else { "O download falhou".to_string() };
                    let _ = px.send_event(UserEvent::DlChanged(Some(msg)));
                }
            });
        attach(&self.host, b).map_err(|e| e.to_string())
    }

    fn create_tab(&mut self, start: Option<String>, private: bool) -> Option<u64> {
        let id = self.next_id;
        self.next_id += 1;
        let start = start.unwrap_or_else(|| pages::home_url(private));
        let ui = Arc::new(AtomicU64::new(0));
        match self.build_view(id, private, &start, ui) {
            Ok(wv) => {
                self.tabs.push(Tab {
                    id, wv, private, url: normalize(&start), title: String::new(), loading: true,
                    blocked: 0, popups: 0, quick: HashSet::new(), stale: false,
                });
                self.active = id;
                self.layout();
                self.push_state();
                Some(id)
            }
            Err(e) => {
                self.toast(&format!("Não foi possível criar a aba: {}", e));
                None
            }
        }
    }

    fn rebuild(&mut self, id: u64) {
        let (private, url) = match self.tab(id) {
            Some(t) => (t.private, if t.url.is_empty() { pages::home_url(t.private) } else { t.url.clone() }),
            None => return,
        };
        let ui = Arc::new(AtomicU64::new(0));
        match self.build_view(id, private, &url, ui) {
            Ok(wv) => {
                if let Some(t) = self.tab_mut(id) {
                    t.wv = wv;
                    t.stale = false;
                    t.loading = true;
                }
            }
            Err(e) => self.toast(&format!("Não foi possível recarregar a aba: {}", e)),
        }
    }

    fn select(&mut self, id: u64) {
        let stale = match self.tab(id) {
            Some(t) => t.stale,
            None => return,
        };
        self.active = id;
        if stale {
            self.rebuild(id);
        }
        self.layout();
        self.push_state();
        self.save_session();
    }

    fn close_tab(&mut self, id: u64) {
        let idx = match self.tab_idx(id) {
            Some(i) => i,
            None => return,
        };
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.create_tab(None, false);
        } else if self.active == id {
            let n = self.tabs[idx.min(self.tabs.len() - 1)].id;
            self.select(n);
        } else {
            self.push_state();
        }
        self.save_session();
    }

    fn load(&mut self, id: u64, url: &str) {
        if let Some(t) = self.tab_mut(id) {
            t.url = normalize(url);
            t.loading = true;
            let _ = t.wv.load_url(url);
        }
        self.push_state();
    }

    /// Navegação pedida pelo usuário: limpa rastreadores e sobe para HTTPS antes de pedir a página.
    fn navigate_user(&mut self, id: u64, url: String) {
        let mut u = url;
        if prefs::get_bool(prefs::STRIP_PARAMS, true) {
            u = util::strip_tracking(&u);
        }
        if util::is_http(&u) && prefs::get_bool(prefs::HTTPS_ONLY, true) {
            let host = util::host_of(&u).unwrap_or_default();
            if !util::is_local_host(&host) && !server::http_allowed(&host) {
                if let Some(t) = self.tab_mut(id) {
                    t.loading = true;
                }
                spawn_upgrade(self.proxy.clone(), id, u);
                self.push_state();
                return;
            }
        }
        self.load(id, &u);
    }

    fn go_home(&mut self, id: u64) {
        let private = self.tab(id).map(|t| t.private).unwrap_or(false);
        let u = pages::home_url(private);
        self.load(id, &u);
    }

    // ----- sessão -----
    fn save_session(&self) {
        let path = data_dir().join("session.json");
        if !prefs::get_bool(prefs::RESTORE_TABS, true) {
            let _ = std::fs::remove_file(path);
            return;
        }
        let urls: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| !t.private && !t.url.is_empty() && (t.url.starts_with("http://") || t.url.starts_with("https://")))
            .filter(|t| !server::is_internal(&t.url) || server::is_forum(&t.url))
            .map(|t| t.url.clone())
            .collect();
        let active = self.tab(self.active).filter(|t| !t.private).map(|t| t.url.clone()).unwrap_or_default();
        let _ = std::fs::write(path, json!({"urls": urls, "active": active}).to_string());
    }

    fn restore_session(&mut self) {
        if !prefs::get_bool(prefs::RESTORE_TABS, true) {
            return;
        }
        let text = match std::fs::read_to_string(data_dir().join("session.json")) {
            Ok(t) => t,
            Err(_) => return,
        };
        let v: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => return,
        };
        let active = v["active"].as_str().unwrap_or("").to_string();
        let mut active_id = 0;
        if let Some(a) = v["urls"].as_array() {
            for u in a.iter().filter_map(|x| x.as_str()).take(30) {
                // o endereço da porta local muda a cada execução: reescreve os Fóruns
                let url = if server::is_forum(u) || u.contains("/foruns/") && u.starts_with("http://localhost") {
                    server::forum_url()
                } else {
                    u.to_string()
                };
                if let Some(id) = self.create_tab(Some(url), false) {
                    if u == active {
                        active_id = id;
                    }
                }
            }
        }
        if active_id != 0 {
            self.active = active_id;
        }
        if !self.tabs.is_empty() {
            self.layout();
            self.push_state();
        }
    }

    // ----- eventos -----
    fn on_focus(&mut self, focused: bool) {
        if !focused {
            self.blurred_at = Some(Instant::now());
        } else if !self.locked && !prefs::get_str(prefs::PIN_HASH, "").is_empty() {
            if self.blurred_at.map(|t| t.elapsed() > Duration::from_secs(20)).unwrap_or(false) {
                self.locked = true;
                self.layout();
                self.push(json!({"t": "lock", "on": true}));
            }
        }
    }

    fn on_event(&mut self, ev: UserEvent) {
        match ev {
            UserEvent::Chrome(body) => self.on_chrome(&body),
            UserEvent::Content(id, body) => {
                let v: Value = match serde_json::from_str(&body) {
                    Ok(v) => v,
                    Err(_) => return,
                };
                match v["t"].as_str().unwrap_or("") {
                    "blk" => {
                        let b = v["b"].as_u64().unwrap_or(0).min(5000);
                        let a = v["a"].as_u64().unwrap_or(0).min(5000);
                        if let Some(t) = self.tab_mut(id) {
                            t.blocked += b;
                        }
                        adblock::BLOCKED.fetch_add(b, Ordering::Relaxed);
                        adblock::ALLOWED.fetch_add(a, Ordering::Relaxed);
                        if b > 0 {
                            self.push_state();
                        }
                    }
                    "url" => {
                        let cur = self.tab(id).and_then(|t| t.wv.url().ok());
                        if let Some(u) = cur {
                            if let Some(t) = self.tab_mut(id) {
                                t.url = normalize(&u);
                            }
                            self.push_state();
                        }
                    }
                    "key" => {
                        if id == self.active {
                            let k = v["k"].as_str().unwrap_or("").to_string();
                            self.hotkey(&k);
                        }
                    }
                    _ => {}
                }
            }
            UserEvent::Started(id, url) => {
                let n = normalize(&url);
                if let Some(t) = self.tab_mut(id) {
                    let changed = util::host_of(&t.url) != util::host_of(&n);
                    t.url = n;
                    t.loading = true;
                    t.quick.clear();
                    if changed {
                        t.blocked = 0;
                        t.popups = 0;
                    }
                }
                let web = (util::is_http(&url) || util::is_https(&url)) && !server::is_internal(&url);
                if web {
                    let mut js = format!("window.__yyCfg={};", page_cfg());
                    for s in ext::scripts_for(&url, "document_start") {
                        js.push_str(&s);
                        js.push('\n');
                    }
                    self.eval(id, &js);
                    let host = util::host_of(&url).unwrap_or_default();
                    if util::is_http(&url) && prefs::get_bool(prefs::HTTPS_ONLY, true) && !util::is_local_host(&host) && !server::http_allowed(&host) {
                        spawn_upgrade(self.proxy.clone(), id, url.clone());
                    } else if prefs::get_bool(prefs::STRIP_PARAMS, true) {
                        let c = util::strip_tracking(&url);
                        if c != url {
                            self.load(id, &c);
                        }
                    }
                }
                self.push_state();
            }
            UserEvent::Finished(id, url) => {
                let (private, title) = match self.tab_mut(id) {
                    Some(t) => {
                        t.loading = false;
                        t.url = normalize(&url);
                        (t.private, t.title.clone())
                    }
                    None => return,
                };
                if (util::is_http(&url) || util::is_https(&url)) && !server::is_internal(&url) {
                    let host = util::host_of(&url).unwrap_or_default();
                    let mut js = String::new();
                    if prefs::get_bool(prefs::ADBLOCK, true) && prefs::get_bool(prefs::COSMETIC, true) && !adblock::is_site_allowed(&host) {
                        js.push_str(&adblock::cosmetic_script());
                        js.push('\n');
                    }
                    for s in ext::scripts_for(&url, "document_start") {
                        js.push_str(&s);
                        js.push('\n');
                    }
                    for s in ext::scripts_for(&url, "document_end") {
                        js.push_str(&s);
                        js.push('\n');
                    }
                    if !js.is_empty() {
                        self.eval(id, &js);
                    }
                    if !private {
                        let t = if title.trim().is_empty() { util::display_host(&url) } else { title };
                        store::history().add(store::Site { t, u: url.clone(), d: util::now_ms() });
                    }
                }
                if let Some(t) = self.tab(id) {
                    let _ = t.wv.zoom(prefs::get_i64(prefs::TEXT_ZOOM, 100) as f64 / 100.0);
                }
                self.push_state();
                self.save_session();
            }
            UserEvent::Title(id, title) => {
                if let Some(t) = self.tab_mut(id) {
                    t.title = title;
                }
                self.push_state();
            }
            UserEvent::NewWindow(id, url) => {
                let private = self.tab(id).map(|t| t.private).unwrap_or(false);
                if let Some(nid) = self.create_tab(Some("about:blank".to_string()), private) {
                    self.navigate_user(nid, url);
                }
            }
            UserEvent::Popup(id) => {
                if let Some(t) = self.tab_mut(id) {
                    t.popups += 1;
                }
                self.push_state();
            }
            UserEvent::Load(id, url) => self.load(id, &url),
            UserEvent::Toast(m) => self.toast(&m),
            UserEvent::Suggest(seq, list) => {
                if seq == self.suggest_seq.load(Ordering::SeqCst) {
                    let mut items = self.local_sugg.clone();
                    for s in list {
                        items.push(json!({"u": s, "local": false}));
                    }
                    self.push(json!({"t": "suggest", "items": items}));
                }
            }
            UserEvent::Picked(purpose, path) => {
                if let Some(p) = path {
                    self.on_picked(&purpose, &p);
                }
            }
            UserEvent::DlChanged(msg) => {
                if let Some(m) = msg {
                    self.toast(&m);
                }
                self.push(json!({"t": "refresh_panel"}));
            }
            UserEvent::Tick => self.on_tick(),
        }
    }

    fn on_tick(&mut self) {
        adblock::persist_stats();
        let mins = prefs::get_str(prefs::BREAK_REMINDER, "0").parse::<u64>().unwrap_or(0);
        if mins > 0 && self.last_break.elapsed() >= Duration::from_secs(mins * 60) {
            self.last_break = Instant::now();
            self.toast("Pausa Zen: respire fundo, alongue-se e devolva o foco. ☯");
        }
        if prefs::get_str(prefs::THEME, "system") == "balance" {
            self.push_state();
        }
    }

    fn hotkey(&mut self, k: &str) {
        match k {
            "ctrl+t" => {
                if self.create_tab(None, false).is_some() {
                    self.push(json!({"t": "focusurl"}));
                }
            }
            "ctrl+shift+n" => {
                if self.create_tab(None, true).is_some() {
                    self.push(json!({"t": "focusurl"}));
                }
            }
            "ctrl+w" => {
                let id = self.active;
                self.close_tab(id);
            }
            "ctrl+l" => {
                if self.zen {
                    self.set_zen(false);
                }
                self.push(json!({"t": "focusurl"}));
            }
            "ctrl+f" => {
                if self.zen {
                    self.set_zen(false);
                }
                self.push(json!({"t": "find_open"}));
            }
            "ctrl+d" => self.toggle_bookmark(),
            "f11" => {
                let z = !self.zen;
                self.set_zen(z);
            }
            "escape" => {
                if self.zen {
                    self.set_zen(false);
                }
            }
            "ctrl+shift+delete" => self.do_act("panic_confirm", &Value::Null),
            "ctrl+tab" | "ctrl+shift+tab" => {
                if self.tabs.len() > 1 {
                    let i = self.tab_idx(self.active).unwrap_or(0);
                    let n = if k == "ctrl+tab" { (i + 1) % self.tabs.len() } else { (i + self.tabs.len() - 1) % self.tabs.len() };
                    let id = self.tabs[n].id;
                    self.select(id);
                }
            }
            _ => {}
        }
    }

    fn set_zen(&mut self, on: bool) {
        self.zen = on;
        self.host.window.set_fullscreen(if on { Some(Fullscreen::Borderless(None)) } else { None });
        self.layout();
        self.push_state();
    }

    fn toggle_bookmark(&mut self) {
        let (url, title) = match self.tab(self.active) {
            Some(t) if !t.url.is_empty() => (t.url.clone(), if t.title.is_empty() { util::display_host(&t.url) } else { t.title.clone() }),
            _ => return,
        };
        let bm = store::bookmarks();
        if bm.contains(&url) {
            bm.remove(&url);
            self.toast("Favorito removido");
        } else {
            bm.add(store::Site { t: title, u: url, d: util::now_ms() });
            self.toast("Adicionado aos favoritos");
        }
        self.push_state();
    }

    fn suggestions(&mut self, q: &str) {
        let q = q.trim().to_string();
        let mut items: Vec<Value> = Vec::new();
        if q.is_empty() {
            for s in store::history().all().into_iter().take(6) {
                items.push(json!({"u": s.u, "local": true}));
            }
        } else {
            let ql = q.to_lowercase();
            let mut seen = HashSet::new();
            for s in store::bookmarks().all().into_iter().chain(store::history().all()) {
                if (s.u.to_lowercase().contains(&ql) || s.t.to_lowercase().contains(&ql)) && seen.insert(s.u.clone()) {
                    items.push(json!({"u": s.u, "local": true}));
                    if items.len() >= 4 {
                        break;
                    }
                }
            }
        }
        self.local_sugg = items.clone();
        self.push(json!({"t": "suggest", "items": items}));
        let seq = self.suggest_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let private = self.tab(self.active).map(|t| t.private).unwrap_or(false);
        if q.chars().count() >= 2 && prefs::get_bool(prefs::SUGGESTIONS, true) && !private && !q.contains("://") {
            let px = self.proxy.clone();
            let cur = self.suggest_seq.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                if cur.load(Ordering::SeqCst) != seq {
                    return;
                }
                let list = fetch_suggestions(&q);
                let _ = px.send_event(UserEvent::Suggest(seq, list));
            });
        }
    }

    // ----- comandos da interface -----
    fn on_chrome(&mut self, body: &str) {
        let v: Value = match serde_json::from_str(body) {
            Ok(v) => v,
            Err(_) => return,
        };
        let c = v["c"].as_str().unwrap_or("").to_string();
        let sv = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if self.locked && c != "unlock" && c != "ready" && c != "layout" {
            return;
        }
        let active = self.active;
        match c.as_str() {
            "ready" => {
                self.push_state();
                if self.locked {
                    self.push(json!({"t": "lock", "on": true}));
                }
            }
            "nav" | "open" => {
                let q = if c == "nav" { sv("q") } else { sv("u") };
                match util::from_input(&q) {
                    Some(u) => self.navigate_user(active, u),
                    None => self.toast("Endereço bloqueado por segurança"),
                }
            }
            "back" => self.eval(active, "history.back();"),
            "forward" => self.eval(active, "history.forward();"),
            "reload" => self.eval(active, "location.reload();"),
            "stop" => {
                self.eval(active, "window.stop();");
                if let Some(t) = self.tab_mut(active) {
                    t.loading = false;
                }
                self.push_state();
            }
            "home" => self.go_home(active),
            "newtab" => {
                if self.create_tab(None, v["private"].as_bool().unwrap_or(false)).is_some() {
                    self.push(json!({"t": "focusurl"}));
                }
            }
            "select" => {
                let id = v["id"].as_u64().unwrap_or(0);
                self.select(id);
            }
            "close" => {
                let id = v["id"].as_u64().unwrap_or(0);
                self.close_tab(id);
            }
            "closeall" => {
                self.tabs.clear();
                self.create_tab(None, false);
            }
            "typed" => self.suggestions(&sv("q")),
            "layout" => {
                self.mode_full = v["mode"].as_str() == Some("full");
                let h = v["h"].as_f64().unwrap_or(BASE_STRIP);
                self.chrome_h = h.clamp(40.0, 900.0);
                self.layout();
            }
            "act" => {
                let a = sv("a");
                self.do_act(&a, &v);
            }
            "find" => {
                let q = sv("q");
                let dir = sv("dir");
                let js = if dir == "clear" || q.is_empty() {
                    "window.getSelection&&window.getSelection().removeAllRanges();".to_string()
                } else {
                    format!("window.find({},false,{},true);", jstr(&q), dir == "prev")
                };
                self.eval(active, &js);
            }
            "panel" => self.send_panel(&sv("p")),
            "lib_del" => {
                if sv("kind") == "history" { store::history().remove(&sv("u")) } else { store::bookmarks().remove(&sv("u")) }
                self.send_panel("library");
                self.push_state();
            }
            "lib_clear" => {
                if sv("kind") == "history" { store::history().clear() } else { store::bookmarks().clear() }
                self.send_panel("library");
                self.push_state();
            }
            "dl_open" | "dl_folder" => {
                let id = v["id"].as_u64().unwrap_or(0);
                let p = DLS.lock().ok().and_then(|g| g.iter().find(|i| i.id == id).and_then(|i| i.path.clone()));
                if let Some(p) = p {
                    if c == "dl_open" {
                        let _ = open::that(&p);
                    } else if let Some(parent) = p.parent() {
                        let _ = open::that(parent);
                    }
                }
            }
            "dl_clear" => {
                if let Ok(mut g) = DLS.lock() {
                    g.retain(|i| i.status == "downloading");
                }
                self.send_panel("downloads");
            }
            "ext_toggle" => {
                ext::set_enabled(&sv("id"), v["on"].as_bool().unwrap_or(false));
                self.send_panel("extensions");
            }
            "ext_remove" => {
                ext::remove(&sv("id"));
                self.send_panel("extensions");
            }
            "ext_create" => {
                match ext::install_fields(&sv("name"), &sv("matches"), &sv("css"), &sv("js")) {
                    Ok(n) => self.toast(&format!("Extensão criada: {}", n)),
                    Err(e) => self.toast(&e),
                }
                self.send_panel("extensions");
            }
            "ext_import" => self.pick("ext_import", false, "", "Extensões", &["zip", "yyext", "js"]),
            "set" => self.apply_set(&sv("k"), v["v"].clone()),
            "pin" => {
                let pin = sv("pin");
                if pin.is_empty() {
                    prefs::remove(prefs::PIN_HASH);
                    prefs::remove(prefs::PIN_SALT);
                    self.toast("Bloqueio por PIN removido");
                } else if pin.chars().count() < 4 {
                    self.toast("Use pelo menos 4 caracteres");
                } else {
                    let salt = format!("{:x}", util::now_ms());
                    prefs::set(prefs::PIN_HASH, json!(hash_pin(&salt, &pin)));
                    prefs::set(prefs::PIN_SALT, json!(salt));
                    self.toast("PIN salvo");
                }
                self.send_panel("settings");
            }
            "unlock" => {
                let salt = prefs::get_str(prefs::PIN_SALT, "");
                let ok = hash_pin(&salt, &sv("pin")) == prefs::get_str(prefs::PIN_HASH, "x");
                if ok {
                    self.locked = false;
                    self.layout();
                    self.push(json!({"t": "lock", "on": false}));
                } else {
                    self.push(json!({"t": "lock", "on": true, "err": "PIN incorreto"}));
                }
            }
            "backup" => match sv("a").as_str() {
                "export" => self.pick("backup_export", true, "yinyang-backup.json", "Backup", &["json"]),
                "import" => self.pick("backup_import", false, "", "Backup", &["json"]),
                "bm_export" => self.pick("bm_export", true, "favoritos.html", "Favoritos", &["html"]),
                "bm_import" => self.pick("bm_import", false, "", "Favoritos", &["html", "htm"]),
                _ => {}
            },
            "reset_stats" => {
                adblock::reset_stats();
                self.toast("Contador zerado ☯");
            }
            "clear_allow" => {
                prefs::set_list(prefs::ALLOWLIST, &[]);
                self.refresh_cfg();
                self.toast("Proteção reativada em todos os sites");
            }
            "clear_history" => {
                store::history().clear();
                self.toast("Pronto ☯");
            }
            "clear_site_data" => {
                let _ = self.chrome.clear_all_browsing_data();
                self.toast("Pronto ☯");
            }
            "shield_set" => {
                let on = v["on"].as_bool().unwrap_or(true);
                let host = self.tab(active).and_then(|t| util::host_of(&t.url)).unwrap_or_default();
                if !host.is_empty() {
                    if sv("w") == "protect" {
                        adblock::set_site_allowed(&host, !on);
                        self.refresh_cfg();
                        self.eval(active, "location.reload();");
                    } else {
                        let key = host.strip_prefix("www.").unwrap_or(&host).to_string();
                        let mut l = prefs::get_list(prefs::JS_ALLOW);
                        l.retain(|x| x != &key);
                        if on {
                            l.push(key);
                        }
                        prefs::set_list(prefs::JS_ALLOW, &l);
                        self.rebuild_active();
                    }
                }
            }
            "key" => {
                let k = sv("k");
                self.hotkey(&k);
            }
            _ => {}
        }
    }

    fn rebuild_active(&mut self) {
        for t in self.tabs.iter_mut() {
            t.stale = true;
        }
        let id = self.active;
        self.rebuild(id);
        self.layout();
        self.push_state();
    }

    fn refresh_cfg(&self) {
        let js = format!("window.__yyCfg={};", page_cfg());
        for t in &self.tabs {
            let _ = t.wv.evaluate_script(&js);
        }
    }

    fn toggle_quick(&mut self, key: &str, css: &str) {
        let id = self.active;
        let mut on = false;
        if let Some(t) = self.tab_mut(id) {
            on = !t.quick.contains(key);
            if on {
                t.quick.insert(key.to_string());
            } else {
                t.quick.remove(key);
            }
        }
        let sid = format!("yy-qs-{}", key);
        let js = if on {
            format!("(function(){{if(document.getElementById('{id}'))return;var s=document.createElement('style');s.id='{id}';s.textContent={css};document.documentElement.appendChild(s);}})();", id = sid, css = jstr(css))
        } else {
            format!("(function(){{var e=document.getElementById('{}');if(e)e.remove();}})();", sid)
        };
        self.eval(id, &js);
    }

    fn do_act(&mut self, a: &str, v: &Value) {
        let id = self.active;
        match a {
            "bookmark" => self.toggle_bookmark(),
            "reader" => self.eval(id, READER_JS),
            "dark" => self.toggle_quick("dark", DARK_CSS),
            "mono" => self.toggle_quick("mono", "html{filter:grayscale(1)!important}"),
            "print" => {
                if let Some(t) = self.tab(id) {
                    let _ = t.wv.print();
                }
            }
            "zen" => self.set_zen(true),
            "panic" => self.panic(),
            "panic_confirm" => self.push(json!({"t": "toast", "m": "Pânico: use Menu → Pânico para confirmar"})),
            "clear" => {
                self.clear_data();
                self.toast("Equilíbrio restaurado ☯");
            }
            "paranoid" => {
                let on = !prefs::get_bool(prefs::PARANOID, false);
                self.apply_set(prefs::PARANOID, json!(on));
                self.toast(if on { "Modo paranoico ligado: JavaScript só nos sites liberados e sem conteúdo de terceiros" } else { "Modo paranoico desligado" });
            }
            "theme" => {
                let dark = v["dark"].as_bool().unwrap_or(false);
                prefs::set(prefs::THEME, json!(if dark { "yin" } else { "yang" }));
                self.push_state();
            }
            _ => {}
        }
    }

    fn clear_data(&mut self) {
        store::history().clear();
        let _ = self.chrome.clear_all_browsing_data();
    }

    fn panic(&mut self) {
        self.clear_data();
        self.tabs.clear();
        let _ = std::fs::remove_file(data_dir().join("session.json"));
        if let Ok(mut g) = DLS.lock() {
            for it in g.iter().filter(|i| i.private) {
                if let Some(p) = &it.path {
                    let _ = std::fs::remove_file(p);
                }
            }
            g.retain(|i| !i.private);
        }
        if prefs::get_bool(prefs::PANIC_EXIT, true) {
            self.quit = true;
        } else {
            self.create_tab(None, false);
        }
    }

    fn apply_set(&mut self, k: &str, val: Value) {
        const BOOLS: &[&str] = &[
            "pref_home_quote", "pref_suggestions", "pref_adblock", "pref_cosmetic", "pref_block_popups", "pref_https_only",
            "pref_strip_params", "pref_send_dnt", "pref_paranoid", "pref_panic_exit", "pref_js", "pref_restore_tabs", "pref_clear_on_exit",
        ];
        if BOOLS.contains(&k) {
            if let Some(b) = val.as_bool() {
                prefs::set(k, json!(b));
            }
        } else {
            match k {
                "pref_theme" => {
                    let s = val.as_str().unwrap_or("system");
                    if ["system", "yin", "yang", "balance"].contains(&s) {
                        prefs::set(k, json!(s));
                    }
                }
                "pref_break_reminder" => {
                    let s = val.as_str().unwrap_or("0");
                    if ["0", "20", "45", "60"].contains(&s) {
                        prefs::set(k, json!(s));
                        self.last_break = Instant::now();
                    }
                }
                "pref_search_engine" => {
                    let s = val.as_str().unwrap_or("ddg");
                    if s == "custom" || util::ENGINES.iter().any(|e| e.id == s) {
                        prefs::set(k, json!(s));
                    }
                }
                "pref_custom_search_url" => {
                    let s = val.as_str().unwrap_or("").trim().to_string();
                    if s.is_empty() {
                        prefs::set(k, json!(""));
                        if prefs::get_str(prefs::SEARCH_ENGINE, "ddg") == "custom" {
                            prefs::set(prefs::SEARCH_ENGINE, json!("ddg"));
                        }
                    } else if util::custom_template_valid(&s) {
                        prefs::set(k, json!(s));
                        prefs::set(prefs::SEARCH_ENGINE, json!("custom"));
                        self.toast("Mecanismo personalizado salvo e selecionado");
                    } else {
                        self.toast("URL inválida: precisa começar com http:// ou https:// e conter %s");
                    }
                    self.send_panel("settings");
                }
                "pref_user_blocklist" => prefs::set(k, json!(val.as_str().unwrap_or(""))),
                "pref_text_zoom" => {
                    let z = val.as_i64().unwrap_or(100).clamp(50, 200);
                    prefs::set(k, json!(z));
                    for t in &self.tabs {
                        let _ = t.wv.zoom(z as f64 / 100.0);
                    }
                }
                _ => return,
            }
        }
        match k {
            "pref_paranoid" | "pref_js" | "pref_send_dnt" => self.rebuild_active(),
            _ => self.refresh_cfg(),
        }
        self.push_state();
    }

    // ----- painéis -----
    fn send_panel(&self, p: &str) {
        let data: Value = match p {
            "library" => json!({
                "bookmarks": store::bookmarks().all().iter().map(|s| json!({"t": s.t, "u": s.u})).collect::<Vec<_>>(),
                "history": store::history().all().iter().take(300).map(|s| json!({"t": s.t, "u": s.u})).collect::<Vec<_>>(),
            }),
            "downloads" => {
                let items: Vec<Value> = DLS
                    .lock()
                    .map(|g| g.iter().rev().map(|i| json!({"id": i.id, "name": i.name, "status": i.status, "private": i.private})).collect())
                    .unwrap_or_default();
                json!({"items": items})
            }
            "extensions" => {
                let items: Vec<Value> = ext::all()
                    .iter()
                    .map(|e| json!({
                        "id": e.id, "name": e.name, "description": e.description, "version": e.version,
                        "author": e.author, "built_in": e.built_in, "enabled": ext::is_enabled(e)
                    }))
                    .collect();
                json!({"items": items})
            }
            "settings" => {
                let b = |k: &str, d: bool| json!(prefs::get_bool(k, d));
                json!({
                    "values": {
                        "pref_theme": prefs::get_str(prefs::THEME, "system"),
                        "pref_home_quote": b("pref_home_quote", true), "pref_break_reminder": prefs::get_str(prefs::BREAK_REMINDER, "0"),
                        "pref_search_engine": prefs::get_str(prefs::SEARCH_ENGINE, "ddg"),
                        "pref_custom_search_url": prefs::get_str(prefs::CUSTOM_SEARCH, ""),
                        "pref_suggestions": b("pref_suggestions", true), "pref_adblock": b("pref_adblock", true),
                        "pref_cosmetic": b("pref_cosmetic", true), "pref_user_blocklist": prefs::get_str(prefs::USER_BLOCKLIST, ""),
                        "pref_block_popups": b("pref_block_popups", true), "pref_https_only": b("pref_https_only", true),
                        "pref_strip_params": b("pref_strip_params", true), "pref_send_dnt": b("pref_send_dnt", true),
                        "pref_paranoid": b("pref_paranoid", false), "pref_panic_exit": b("pref_panic_exit", true),
                        "pref_js": b("pref_js", true), "pref_text_zoom": prefs::get_i64(prefs::TEXT_ZOOM, 100),
                        "pref_restore_tabs": b("pref_restore_tabs", true), "pref_clear_on_exit": b("pref_clear_on_exit", false),
                        "has_pin": !prefs::get_str(prefs::PIN_HASH, "").is_empty()
                    },
                    "engines": util::ENGINES.iter().map(|e| json!({"id": e.id, "name": e.name})).collect::<Vec<_>>(),
                    "custom_ok": util::custom_template_valid(&prefs::get_str(prefs::CUSTOM_SEARCH, "")),
                })
            }
            "shield" => self.shield_data(),
            _ => return,
        };
        self.push(json!({"t": "panel", "p": p, "data": data}));
    }

    fn shield_data(&self) -> Value {
        match self.tab(self.active) {
            Some(t) if !t.url.is_empty() => {
                let host = util::host_of(&t.url).unwrap_or_default();
                let key = host.strip_prefix("www.").unwrap_or(&host).to_string();
                let paranoid = prefs::get_bool(prefs::PARANOID, false);
                let conn = if util::is_https(&t.url) {
                    "🔒 Conexão segura (HTTPS)"
                } else if util::is_http(&t.url) {
                    "⚠ Conexão não segura (HTTP)"
                } else {
                    "Página interna"
                };
                let counts = format!(
                    "Nesta página: {} rastreadores/anúncios bloqueados{}",
                    t.blocked,
                    if t.popups > 0 { format!(" e {} pop-up(s).", t.popups) } else { ".".to_string() }
                );
                let names: Vec<String> = ext::active_for(&t.url).into_iter().map(|e| e.name).collect();
                json!({
                    "home": false, "host": util::display_host(&t.url),
                    "conn": format!("{}{}", conn, if paranoid { " · modo paranoico" } else { "" }),
                    "counts": counts, "paranoid": paranoid,
                    "protect": !adblock::is_site_allowed(&host),
                    "js": prefs::get_bool(prefs::JS_ENABLED, true) && prefs::get_list(prefs::JS_ALLOW).contains(&key),
                    "exts": if names.is_empty() { "Nenhuma extensão ativa nesta página.".to_string() } else { format!("Extensões ativas: {}", names.join(", ")) }
                })
            }
            _ => json!({
                "home": true, "host": "Escudo Yang", "conn": "Proteção geral do navegador",
                "counts": format!("Total bloqueado: {} rastreadores e anúncios.", adblock::BLOCKED.load(Ordering::Relaxed)),
                "exts": ""
            }),
        }
    }

    // ----- arquivos -----
    fn pick(&self, purpose: &'static str, save: bool, name: &str, filter: &'static str, exts: &'static [&'static str]) {
        let px = self.proxy.clone();
        let name = name.to_string();
        std::thread::spawn(move || {
            let mut d = rfd::FileDialog::new().add_filter(filter, exts);
            if save {
                d = d.set_file_name(name);
            }
            let r = if save { d.save_file() } else { d.pick_file() };
            let _ = px.send_event(UserEvent::Picked(purpose.to_string(), r));
        });
    }

    fn on_picked(&mut self, purpose: &str, p: &Path) {
        let fail = |e: String| format!("Não foi possível concluir: {}", e);
        let msg = match purpose {
            "ext_import" => {
                let is_js = p.extension().map(|e| e.to_string_lossy().to_lowercase() == "js").unwrap_or(false);
                let r = if is_js {
                    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|t| ext::install_userscript(&t, &stem))
                } else {
                    ext::install_zip(p)
                };
                self.send_panel("extensions");
                match r { Ok(n) => format!("Extensão instalada: {}", n), Err(e) => fail(e) }
            }
            "backup_export" => match std::fs::write(p, backup::export_json()) { Ok(_) => "Backup salvo".to_string(), Err(e) => fail(e.to_string()) },
            "bm_export" => match std::fs::write(p, backup::export_html()) { Ok(_) => "Favoritos exportados".to_string(), Err(e) => fail(e.to_string()) },
            "backup_import" => match std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|t| backup::import_json(&t)) {
                Ok((s, b, e)) => {
                    self.refresh_cfg();
                    self.push_state();
                    format!("Backup importado: {} configurações, {} favoritos e {} extensões", s, b, e)
                }
                Err(e) => fail(e),
            },
            "bm_import" => match std::fs::read_to_string(p) {
                Ok(t) => format!("{} favoritos importados", backup::import_html(&t)),
                Err(e) => fail(e.to_string()),
            },
            _ => return,
        };
        self.toast(&msg);
    }

    fn shutdown(&mut self) {
        if self.down {
            return;
        }
        self.down = true;
        self.save_session();
        adblock::persist_stats();
        if prefs::get_bool(prefs::CLEAR_ON_EXIT, false) {
            self.clear_data();
        }
    }
}

fn main() {
    let dir = dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("yinyang-browser");
    let _ = std::fs::create_dir_all(&dir);
    let _ = DATA.set(dir.clone());
    #[cfg(target_os = "windows")]
    {
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir.join("webview2"));
    }
    prefs::init(&dir);
    store::init(&dir);
    ext::init(&dir);
    adblock::load_stats();
    server::start();

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Yin&Yang")
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 840.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(640.0, 420.0))
        .build(&event_loop)
        .expect("não foi possível criar a janela");

    #[cfg(target_os = "linux")]
    let host = {
        use gtk::prelude::*;
        use tao::platform::unix::WindowExtUnix;
        let vbox = window.default_vbox().expect("janela sem vbox");
        // O ScrolledWindow impede que o tamanho dos WebViews trave o redimensionamento da janela.
        let scrolled = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        scrolled.set_policy(gtk::PolicyType::External, gtk::PolicyType::External);
        let fixed = gtk::Fixed::new();
        scrolled.add(&fixed);
        vbox.pack_start(&scrolled, true, true, 0);
        scrolled.show_all();
        Host { window, fixed }
    };
    #[cfg(not(target_os = "linux"))]
    let host = Host { window };

    let mut app = App::new(host, proxy.clone());
    let tp = proxy.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(30));
        if tp.send_event(UserEvent::Tick).is_err() {
            break;
        }
    });

    event_loop.run(move |event, _target, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                app.shutdown();
                *flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => app.layout(),
            Event::WindowEvent { event: WindowEvent::Focused(f), .. } => app.on_focus(f),
            Event::UserEvent(ev) => app.on_event(ev),
            _ => {}
        }
        if app.quit {
            app.shutdown();
            *flow = ControlFlow::Exit;
        }
    });
}
