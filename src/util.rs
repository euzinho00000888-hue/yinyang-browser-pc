use url::Url;

pub struct Engine {
    pub id: &'static str,
    pub name: &'static str,
    pub search: &'static str,
}

pub const ENGINES: &[Engine] = &[
    Engine { id: "ddg", name: "DuckDuckGo", search: "https://duckduckgo.com/?q=%s" },
    Engine { id: "brave", name: "Brave Search", search: "https://search.brave.com/search?q=%s" },
    Engine { id: "startpage", name: "Startpage", search: "https://www.startpage.com/do/search?q=%s" },
    Engine { id: "ecosia", name: "Ecosia", search: "https://www.ecosia.org/search?q=%s" },
    Engine { id: "qwant", name: "Qwant", search: "https://www.qwant.com/?q=%s" },
    Engine { id: "google", name: "Google", search: "https://www.google.com/search?q=%s" },
    Engine { id: "bing", name: "Bing", search: "https://www.bing.com/search?q=%s" },
];

const TRACKING: &[&str] = &[
    "utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content", "utm_id", "fbclid", "gclid",
    "dclid", "msclkid", "mc_eid", "igshid", "yclid", "_hsenc", "_hsmi", "mkt_tok", "ref_src", "twclid",
];

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn rand_index(n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(0);
    nanos % n
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

pub fn encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>()
}

pub fn host_of(u: &str) -> Option<String> {
    Url::parse(u).ok().and_then(|x| x.host_str().map(|h| h.to_lowercase()))
}

pub fn is_http(u: &str) -> bool {
    u.len() >= 7 && u[..7].eq_ignore_ascii_case("http://")
}

pub fn is_https(u: &str) -> bool {
    u.len() >= 8 && u[..8].eq_ignore_ascii_case("https://")
}

pub fn upgrade_https(u: &str) -> String {
    if is_http(u) { format!("https://{}", &u[7..]) } else { u.to_string() }
}

pub fn is_local_host(h: &str) -> bool {
    if h == "localhost" || h.ends_with(".local") || h.starts_with("127.") || h.starts_with("192.168.") || h.starts_with("10.") {
        return true;
    }
    if let Some(rest) = h.strip_prefix("172.") {
        if let Some(n) = rest.split('.').next().and_then(|x| x.parse::<u32>().ok()) {
            return (16..=31).contains(&n);
        }
    }
    false
}

const SECOND_LEVEL: &[&str] = &["co", "com", "org", "net", "gov", "edu", "ac"];

pub fn site_of(host: &str) -> String {
    let h = host.to_lowercase();
    let h = h.strip_prefix("www.").unwrap_or(&h).to_string();
    let parts: Vec<&str> = h.split('.').collect();
    if parts.len() <= 2 {
        return h;
    }
    let last = parts[parts.len() - 1];
    let prev = parts[parts.len() - 2];
    let take = if last.len() == 2 && SECOND_LEVEL.contains(&prev) { 3 } else { 2 };
    parts[parts.len() - take..].join(".")
}

pub fn strip_tracking(url: &str) -> String {
    let mut u = match Url::parse(url) {
        Ok(u) => u,
        Err(_) => return url.to_string(),
    };
    if u.scheme() != "http" && u.scheme() != "https" {
        return url.to_string();
    }
    let has = u.query_pairs().any(|(k, _)| TRACKING.contains(&k.to_lowercase().as_str()));
    if !has {
        return url.to_string();
    }
    let pairs: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| !TRACKING.contains(&k.to_lowercase().as_str()))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if pairs.is_empty() {
        u.set_query(None);
    } else {
        let mut qp = u.query_pairs_mut();
        qp.clear();
        for (k, v) in pairs.iter() {
            qp.append_pair(k, v);
        }
    }
    u.to_string()
}

/// Casamento simples com curinga `*` (sem regex).
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn authority_of(input: &str) -> &str {
    let end = input.find(|c: char| c == '/' || c == '?' || c == '#').unwrap_or(input.len());
    &input[..end]
}

fn split_port(auth: &str) -> &str {
    if let Some((h, p)) = auth.rsplit_once(':') {
        if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) {
            return h;
        }
    }
    auth
}

fn is_host_like(input: &str) -> bool {
    let host = split_port(authority_of(input));
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    if !labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')) {
        return false;
    }
    let tld = labels[labels.len() - 1];
    tld.len() >= 2 && tld.chars().all(|c| c.is_alphabetic())
}

fn is_local_like(input: &str) -> bool {
    let host = split_port(authority_of(input));
    if host == "localhost" {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()))
}

pub fn custom_template_valid(t: &str) -> bool {
    let t = t.trim();
    (t.starts_with("https://") || t.starts_with("http://")) && t.contains("%s") && t.len() > 12
}

pub fn current_search_template() -> String {
    let id = crate::prefs::get_str("pref_search_engine", "ddg");
    if id == "custom" {
        let c = crate::prefs::get_str("pref_custom_search_url", "");
        if custom_template_valid(&c) {
            return c.trim().to_string();
        }
    }
    ENGINES.iter().find(|e| e.id == id).unwrap_or(&ENGINES[0]).search.to_string()
}

pub fn current_engine_name() -> String {
    let id = crate::prefs::get_str("pref_search_engine", "ddg");
    if id == "custom" && custom_template_valid(&crate::prefs::get_str("pref_custom_search_url", "")) {
        return "Personalizado".to_string();
    }
    ENGINES.iter().find(|e| e.id == id).unwrap_or(&ENGINES[0]).name.to_string()
}

pub fn search_url(q: &str) -> String {
    current_search_template().replace("%s", &encode(q))
}

pub fn from_input(raw: &str) -> Option<String> {
    let input = raw.trim();
    if input.is_empty() {
        return None;
    }
    let lower = input.to_lowercase();
    let trimmed = lower.trim_end_matches('/');
    if trimmed == "browser://foruns" || trimmed == "yinyang://foruns" || trimmed == "browser://forums" {
        return Some(crate::server::forum_url());
    }
    if trimmed == "browser://home" || trimmed == "yinyang://home" {
        return Some(crate::pages::home_url(false));
    }
    for s in ["javascript:", "data:", "file:", "content:", "intent:", "blob:"] {
        if lower.starts_with(s) {
            return None;
        }
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(input.to_string());
    }
    if !input.contains(' ') {
        if is_local_like(input) {
            return Some(format!("http://{}", input));
        }
        if is_host_like(input) {
            return Some(format!("https://{}", input));
        }
    }
    Some(search_url(input))
}

pub fn display_host(url: &str) -> String {
    if url.is_empty() || crate::server::is_home(url) {
        return String::new();
    }
    if crate::server::is_forum(url) {
        return "browser://foruns".to_string();
    }
    if crate::server::is_internal(url) {
        return String::new();
    }
    match host_of(url) {
        Some(h) => h.strip_prefix("www.").unwrap_or(&h).to_string(),
        None => url.to_string(),
    }
}

pub fn first_letter(title: &str, url: &str) -> String {
    let s = if title.trim().is_empty() { display_host(url) } else { title.trim().to_string() };
    match s.chars().next() {
        Some(c) => c.to_uppercase().to_string(),
        None => "☯".to_string(),
    }
}
