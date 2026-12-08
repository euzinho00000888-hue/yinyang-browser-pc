# Yin&Yang Browser — PC (Rust)

Port do navegador Android Yin&Yang para Windows, Linux e macOS.
Usa `tao` (janela) + `wry` (WebView do sistema: WebView2 / WebKitGTK / WKWebView).
A barra de abas, a barra de endereço, o menu e os painéis são uma página HTML (`assets/chrome.html`)
que conversa com o Rust por IPC.

## Compilar localmente
Linux: `sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev libssl-dev`
Windows: precisa do WebView2 Runtime (já vem no Windows 11).

    cargo run --release

Dados ficam em `<pasta de dados do usuário>/yinyang-browser` (prefs.json, bookmarks.json, history.json, extensions/).

## Atalhos
Ctrl+T nova aba · Ctrl+Shift+N aba Yang (privada) · Ctrl+W fechar · Ctrl+L endereço · Ctrl+F buscar
Ctrl+D favoritar · Ctrl+Tab trocar aba · F11 modo Zen · Alt+←/→ voltar/avançar · F5 recarregar

## Diferenças em relação ao Android
- Bloqueio de anúncios/rastreadores: feito por JavaScript (fetch, XHR, <script>, <img>, <iframe>, beacons).
  O WebView do desktop não permite interceptar requisições como o Android fazia; scripts estáticos no HTML
  podem passar. Há também esconder espaços de anúncios por CSS.
- Somente HTTPS / limpeza de links: aplicados no que você digita/clica e na carga da página (a 1ª requisição http pode sair antes do redirecionamento em links internos de página).
- Downloads usam o gerenciador do WebView (sem pausar/retomar nem barra de progresso).
- Sem: cookies de terceiros (opção do WebView não exposta), compartilhar tela, biometria (use o PIN), agitar para pânico, modo desktop/mobile.
- Os Fóruns rodam em http://localhost:<porta>. Se o login falhar, autorize `localhost` no Firebase Auth
  e permita `http://localhost:*` nas restrições da chave de API (no Android o domínio era appassets.androidplatform.net).
