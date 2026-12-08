//! Servidor HTTP local (somente 127.0.0.1) que serve a página inicial, os Fóruns
//! (assets embutidos) e as páginas de aviso. O endereço usado é http://localhost:PORTA,
//! que o Firebase Auth já aceita como domínio autorizado.
use crate::{pages, util};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

static PORT: OnceLock<u16> = OnceLock::new();
static ORIGIN: OnceLock<String> = OnceLock::new();
static HTTP_ALLOWED: Mutex<Vec<String>> = Mutex::new(Vec::new());

const FORUM_HTML: &str = include_str!("../assets/foruns/index.html");
const FORUM_JS: &str = include_str!("../assets/foruns/app.js");
const FORUM_CSS: &str = include_str!("../assets/foruns/style.css");

pub fn start() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("não foi possível abrir a porta local");
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let _ = PORT.set(port);
    let _ = ORIGIN.set(format!("http://localhost:{}", port));
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            std::thread::spawn(move || handle(s));
        }
    });
}

pub fn origin() -> &'static str {
    ORIGIN.get().map(|s| s.as_str()).unwrap_or("http://localhost")
}

pub fn forum_url() -> String {
    format!("{}/foruns/index.html", origin())
}

pub fn is_internal(url: &str) -> bool {
    url.starts_with(origin()) && url[origin().len()..].starts_with(|c: char| c == '/' || c == '?' || c == '#') || url == origin()
}

pub fn is_home(url: &str) -> bool {
    url.starts_with(&format!("{}/home", origin()))
}

pub fn is_forum(url: &str) -> bool {
    url.starts_with(&format!("{}/foruns/", origin()))
}

pub fn http_allowed(host: &str) -> bool {
    HTTP_ALLOWED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|h| h == host)
}

pub fn allow_http(host: &str) {
    let mut g = HTTP_ALLOWED.lock().unwrap_or_else(|e| e.into_inner());
    if !g.iter().any(|h| h == host) {
        g.push(host.to_string());
    }
}

struct Resp {
    status: u16,
    ctype: &'static str,
    body: Vec<u8>,
    location: Option<String>,
    csp: Option<&'static str>,
}

fn resp(status: u16, ctype: &'static str, body: Vec<u8>) -> Resp {
    Resp { status, ctype, body, location: None, csp: None }
}

fn status_text(c: u16) -> &'static str {
    match c {
        200 => "OK",
        204 => "No Content",
        302 => "Found",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Method Not Allowed",
    }
}

const PAGE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; form-action 'self'; base-uri 'none'";

fn handle(stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut out = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = line.trim().split(' ').collect();
    let port = *PORT.get().unwrap_or(&0);
    let mut host_ok = false;
    for _ in 0..64 {
        let mut h = String::new();
        if reader.read_line(&mut h).unwrap_or(0) == 0 {
            break;
        }
        if h == "\r\n" || h == "\n" {
            break;
        }
        let low = h.to_lowercase();
        if let Some(v) = low.strip_prefix("host:") {
            let v = v.trim();
            host_ok = v == format!("localhost:{}", port) || v == format!("127.0.0.1:{}", port);
        }
    }
    let r = if parts.len() < 2 || parts[0] != "GET" {
        resp(405, "text/plain; charset=utf-8", b"metodo nao permitido".to_vec())
    } else if !host_ok {
        resp(400, "text/plain; charset=utf-8", b"host invalido".to_vec())
    } else {
        route(parts[1])
    };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n",
        r.status, status_text(r.status), r.ctype, r.body.len()
    );
    if let Some(l) = &r.location {
        head.push_str(&format!("Location: {}\r\n", l.replace(['\r', '\n'], "")));
    }
    if let Some(c) = r.csp {
        head.push_str(&format!("Content-Security-Policy: {}\r\n", c));
    }
    head.push_str("\r\n");
    let _ = out.write_all(head.as_bytes());
    let _ = out.write_all(&r.body);
    let _ = out.flush();
}

fn route(target: &str) -> Resp {
    let u = match url::Url::parse(&format!("http://localhost{}", target)) {
        Ok(u) => u,
        Err(_) => return resp(400, "text/plain; charset=utf-8", b"requisicao invalida".to_vec()),
    };
    let q = |k: &str| -> String { u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned()).unwrap_or_default() };
    match u.path() {
        "/home" | "/home/" => {
            let mut r = resp(200, "text/html; charset=utf-8", pages::home(q("p") == "1", &q("t")).into_bytes());
            r.csp = Some(PAGE_CSP);
            r
        }
        "/go" => match util::from_input(&q("q")) {
            Some(t) => {
                let mut r = resp(302, "text/plain; charset=utf-8", Vec::new());
                r.location = Some(t);
                r
            }
            None => resp(200, "text/plain; charset=utf-8", "Endereço bloqueado por segurança".as_bytes().to_vec()),
        },
        "/__err" => {
            let mut r = resp(200, "text/html; charset=utf-8", pages::fallback(&q("u"), &q("h")).into_bytes());
            r.csp = Some(PAGE_CSP);
            r
        }
        "/__allow-http" => {
            let t = q("u");
            if util::is_http(&t) {
                if let Some(h) = util::host_of(&t) {
                    allow_http(&h);
                }
                let mut r = resp(302, "text/plain; charset=utf-8", Vec::new());
                r.location = Some(t);
                r
            } else {
                resp(400, "text/plain; charset=utf-8", b"url invalida".to_vec())
            }
        }
        "/foruns/" | "/foruns/index.html" => resp(200, "text/html; charset=utf-8", FORUM_HTML.as_bytes().to_vec()),
        "/foruns/app.js" => resp(200, "text/javascript; charset=utf-8", FORUM_JS.as_bytes().to_vec()),
        "/foruns/style.css" => resp(200, "text/css; charset=utf-8", FORUM_CSS.as_bytes().to_vec()),
        "/favicon.ico" => resp(204, "text/plain", Vec::new()),
        _ => resp(404, "text/plain; charset=utf-8", b"nao encontrado".to_vec()),
    }
}
