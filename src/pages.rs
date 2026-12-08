use crate::{adblock, prefs, server, store, util};
use std::sync::atomic::Ordering;

const QUOTES: &[&str] = &[
    "A jornada de mil milhas começa com um único passo.",
    "Quem conhece os outros é sábio; quem conhece a si mesmo é iluminado.",
    "A água vence a rocha não pela força, mas pela constância.",
    "Onde há luz, há sombra. Um não existe sem o outro.",
    "Faça menos, e nada ficará por fazer.",
    "A suavidade vence a dureza.",
    "Quem se contenta com o que tem é rico.",
    "O silêncio também é uma resposta.",
    "Esvazie a xícara para que ela possa ser preenchida.",
    "Nada é mais flexível que a água, e nada a supera.",
    "No equilíbrio entre o ver e o não ver, mora a calma.",
    "Não force o rio: ele já sabe o caminho do mar.",
    "O sábio não acumula; quanto mais dá, mais tem.",
    "A pressa é o oposto do caminho.",
    "Conhecer o suficiente é a maior riqueza.",
    "Respire. A página pode esperar.",
];

pub fn random_quote() -> &'static str {
    QUOTES[util::rand_index(QUOTES.len())]
}

pub fn home_url(private: bool) -> String {
    format!("{}/home?p={}&t={}", server::origin(), if private { 1 } else { 0 }, prefs::get_str(prefs::THEME, "system"))
}

pub fn fallback_url(http_url: &str, host: &str) -> String {
    format!("{}/__err?u={}&h={}", server::origin(), util::encode(http_url), util::encode(host))
}

const SYMBOL: &str = r##"<svg viewBox="0 0 100 100" width="96" height="96"><circle cx="50" cy="50" r="48" fill="#fff" stroke="#888" stroke-width="2"/><path d="M50,2A48,48 0 0 1 50,98A24,24 0 0 1 50,50A24,24 0 0 0 50,2Z" fill="#000"/><circle cx="50" cy="26" r="7" fill="#000"/><circle cx="50" cy="74" r="7" fill="#fff"/></svg>"##;

const CSS: &str = r#"
:root{--bg:#fff;--fg:#0a0a0a;--mut:#5c5c5c;--sf:#f3f3f3;--ol:#cfcfcf;--pr:#000;--on:#fff}
html[data-theme=dark]{--bg:#000;--fg:#f5f5f5;--mut:#a0a0a0;--sf:#121212;--ol:#3a3a3a;--pr:#fff;--on:#000}
@media(prefers-color-scheme:dark){html[data-theme=system]{--bg:#000;--fg:#f5f5f5;--mut:#a0a0a0;--sf:#121212;--ol:#3a3a3a;--pr:#fff;--on:#000}}
*{box-sizing:border-box}body{margin:0;min-height:100vh;display:flex;flex-direction:column;align-items:center;font-family:system-ui,sans-serif;background:var(--bg);color:var(--fg)}
.wrap{width:100%;max-width:640px;padding:40px 20px;text-align:center}
.logo{display:inline-block;animation:spin 20s linear infinite}.logo.priv{filter:invert(1)}@keyframes spin{to{transform:rotate(360deg)}}
h1{letter-spacing:.25em;font-weight:300;margin:14px 0 6px}.quote{color:var(--mut);font-style:italic;min-height:1.4em}
form{margin:22px 0}input[type=text]{width:100%;padding:14px 20px;border-radius:28px;border:1px solid var(--ol);background:var(--sf);color:var(--fg);font:inherit;outline:none}
.bal{margin:26px auto 6px;height:10px;border-radius:5px;overflow:hidden;display:flex;border:1px solid var(--ol);max-width:420px}
.bal i{display:block;height:100%}.bal .y{background:#000}.bal .n{background:#fff}html[data-theme=dark] .bal .y{background:#fff}html[data-theme=dark] .bal .n{background:#000}
@media(prefers-color-scheme:dark){html[data-theme=system] .bal .y{background:#fff}html[data-theme=system] .bal .n{background:#000}}
.st{color:var(--mut);font-size:13px}.grid{display:grid;grid-template-columns:repeat(4,1fr);gap:14px;margin-top:30px}
.tile{display:flex;flex-direction:column;align-items:center;gap:6px;text-decoration:none;color:var(--fg);font-size:13px}
.ico{width:52px;height:52px;border-radius:50%;background:var(--sf);border:1px solid var(--ol);display:flex;align-items:center;justify-content:center;font-size:20px;font-weight:600}
.lbl{max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.pi{color:var(--mut);margin-top:30px;line-height:1.5}
.btn{display:inline-block;margin:8px 4px 0;padding:12px 22px;border-radius:24px;background:var(--pr);color:var(--on);text-decoration:none;font-weight:600;border:1px solid transparent}
.btn.alt{background:transparent;color:var(--fg);border-color:var(--ol)}p.m{color:var(--mut);line-height:1.5;word-break:break-word}
"#;

fn theme_attr(theme: &str) -> &'static str {
    match theme {
        "yin" => "light",
        "yang" => "dark",
        _ => "system",
    }
}

fn shell(theme: &str, title: &str, body: &str) -> String {
    let balance = if theme == "balance" {
        "<script>(function(){var h=new Date().getHours();document.documentElement.setAttribute('data-theme',(h>=6&&h<=17)?'light':'dark');})();</script>"
    } else {
        ""
    };
    format!(
        "<!doctype html><html lang=\"pt-BR\" data-theme=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{}</title><style>{}</style>{}</head><body>{}</body></html>",
        theme_attr(theme), util::esc(title), CSS, balance, body
    )
}

pub fn home(private: bool, theme: &str) -> String {
    let engine = util::current_engine_name();
    let quote = if private {
        "Aba Yang: nada fica guardado.".to_string()
    } else if prefs::get_bool(prefs::SHOW_QUOTE, true) {
        random_quote().to_string()
    } else {
        String::new()
    };
    let blocked = adblock::BLOCKED.load(Ordering::Relaxed);
    let allowed = adblock::ALLOWED.load(Ordering::Relaxed);
    let total = blocked + allowed;
    let yang = if total == 0 { 50.0 } else { (blocked as f64 / total as f64 * 100.0).clamp(3.0, 97.0) };
    let mut tiles = String::new();
    if !private {
        let mut list: Vec<(String, String)> = store::bookmarks().all().into_iter().take(8).map(|s| (s.t, s.u)).collect();
        if list.is_empty() {
            list = vec![
                ("Fóruns".into(), server::forum_url()),
                ("DuckDuckGo".into(), "https://duckduckgo.com".into()),
                ("Wikipédia".into(), "https://pt.wikipedia.org".into()),
                ("OpenStreetMap".into(), "https://www.openstreetmap.org".into()),
                ("GitHub".into(), "https://github.com".into()),
                ("Hacker News".into(), "https://news.ycombinator.com".into()),
                ("Archive.org".into(), "https://archive.org".into()),
                ("Proton".into(), "https://proton.me".into()),
            ];
        }
        tiles.push_str("<div class=\"grid\">");
        for (t, u) in list {
            let title = if t.trim().is_empty() { util::display_host(&u) } else { t };
            tiles.push_str(&format!(
                "<a class=\"tile\" href=\"{}\"><span class=\"ico\">{}</span><span class=\"lbl\">{}</span></a>",
                util::esc(&u), util::esc(&util::first_letter(&title, &u)), util::esc(&title)
            ));
        }
        tiles.push_str("</div>");
    } else {
        tiles.push_str("<p class=\"pi\">Aba Yang: histórico, cookies e cache desta aba não ficam guardados. Ao fechar a última aba privada, tudo é descartado.</p>");
    }
    let body = format!(
        "<div class=\"wrap\"><a href=\"{origin}/home?p={p}&t={t}\" class=\"logo{pc}\">{sym}</a><h1>YIN &amp; YANG</h1><div class=\"quote\">{q}</div>\
<form action=\"/go\" method=\"get\"><input type=\"text\" name=\"q\" placeholder=\"Pesquisar com {e}\" autocomplete=\"off\" autofocus></form>\
<div class=\"bal\"><i class=\"y\" style=\"width:{y}%\"></i><i class=\"n\" style=\"width:{n}%\"></i></div>\
<div class=\"st\">☯ Yang bloqueou {b} · Yin permitiu {a}</div>{tiles}</div>",
        origin = server::origin(), p = if private { 1 } else { 0 }, t = util::esc(theme), pc = if private { " priv" } else { "" },
        sym = SYMBOL, q = util::esc(&quote), e = util::esc(&engine), y = yang, n = 100.0 - yang, b = blocked, a = allowed, tiles = tiles
    );
    shell(theme, "Yin&Yang", &body)
}

pub fn fallback(http_url: &str, host: &str) -> String {
    let theme = prefs::get_str(prefs::THEME, "system");
    let body = format!(
        "<div class=\"wrap\">{sym}<h1 style=\"letter-spacing:0;font-weight:600;font-size:22px\">Este site não oferece conexão segura</h1>\
<p class=\"m\">O Yin&amp;Yang tentou abrir <b>{h}</b> com HTTPS e não conseguiu. Continuar em HTTP significa que outras pessoas na rede podem ver e alterar o que você envia e recebe.</p>\
<a class=\"btn alt\" href=\"{o}/home\">Voltar ao início</a><a class=\"btn\" href=\"{o}/__allow-http?u={u}\">Continuar em HTTP</a></div>",
        sym = SYMBOL, h = util::esc(host), o = server::origin(), u = util::encode(http_url)
    );
    shell(&theme, "Conexão não segura", &body)
}
