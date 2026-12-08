(function () {
  if (window.__yyInit) return;
  try { Object.defineProperty(window, '__yyInit', { value: true }); } catch (e) { window.__yyInit = true; }

  var host = (location.hostname || '').toLowerCase();
  if (host === 'localhost' || host === '127.0.0.1') return; // páginas internas (início, Fóruns)

  var CFG0 = __CFG__;
  var HOSTS = new Set(__HOSTS__);
  function C() { return window.__yyCfg || CFG0; }

  // ponte com o navegador (escondida da página quando possível)
  var post = null;
  try {
    if (window.ipc && window.ipc.postMessage) {
      var ipc = window.ipc;
      post = function (s) { ipc.postMessage(s); };
      try { delete window.ipc; } catch (e) {}
    }
  } catch (e) {}
  function send(o) { if (post) { try { post(JSON.stringify(o)); } catch (e) {} } }

  var page = host.replace(/^www\./, '');
  var SECOND = { co: 1, com: 1, org: 1, net: 1, gov: 1, edu: 1, ac: 1 };
  function siteOf(h) {
    h = (h || '').toLowerCase().replace(/^www\./, '');
    var p = h.split('.');
    if (p.length <= 2) return h;
    var take = (p[p.length - 1].length === 2 && SECOND[p[p.length - 2]]) ? 3 : 2;
    return p.slice(-take).join('.');
  }
  function hostOf(u) { try { return new URL(u, location.href).hostname.toLowerCase(); } catch (e) { return ''; } }
  function isBlocked(h) {
    var user = C().user_hosts || [];
    for (;;) {
      if (HOSTS.has(h) || user.indexOf(h) >= 0) return true;
      var i = h.indexOf('.');
      if (i < 0) return false;
      var r = h.slice(i + 1);
      if (r.indexOf('.') < 0) return false;
      h = r;
    }
  }

  // ---- contadores enviados em lotes ----
  var db = 0, da = 0;
  function flush() { if (db || da) { send({ t: 'blk', b: db, a: da }); db = 0; da = 0; } }
  setInterval(flush, 1500);
  addEventListener('pagehide', flush);

  function decide(u) {
    var c = C();
    var rh = hostOf(u);
    if (!rh || rh === host || !page) return false;
    if ((c.allowed || []).indexOf(page) >= 0) return false;
    if (c.paranoid && siteOf(page) !== siteOf(rh)) { db++; return true; }
    if (!c.adblock) return false;
    if (isBlocked(rh)) { db++; return true; }
    da++;
    return false;
  }

  try {
    if (window.fetch) {
      var of = window.fetch;
      window.fetch = function (input) {
        try {
          var u = typeof input === 'string' ? input : (input && input.url) || String(input);
          if (decide(u)) return Promise.reject(new TypeError('Bloqueado pelo Yin&Yang'));
        } catch (e) {}
        return of.apply(this, arguments);
      };
    }
    var xo = XMLHttpRequest.prototype.open;
    XMLHttpRequest.prototype.open = function (m, u) {
      try { if (decide(String(u))) { arguments[1] = 'about:blank'; } } catch (e) {}
      return xo.apply(this, arguments);
    };
    if (navigator.sendBeacon) {
      var ob = navigator.sendBeacon;
      navigator.sendBeacon = function (u) {
        try { if (decide(String(u))) return false; } catch (e) {}
        return ob.apply(navigator, arguments);
      };
    }
    var hook = function (proto, prop) {
      var d = Object.getOwnPropertyDescriptor(proto, prop);
      if (!d || !d.set) return;
      Object.defineProperty(proto, prop, {
        configurable: true, enumerable: d.enumerable, get: d.get,
        set: function (v) { try { if (decide(String(v))) return; } catch (e) {} d.set.call(this, v); }
      });
    };
    [[HTMLScriptElement, 'src'], [HTMLImageElement, 'src'], [HTMLIFrameElement, 'src'],
     [HTMLSourceElement, 'src'], [HTMLEmbedElement, 'src'], [HTMLMediaElement, 'src'], [HTMLLinkElement, 'href']
    ].forEach(function (x) { try { hook(x[0].prototype, x[1]); } catch (e) {} });
    var sa = Element.prototype.setAttribute;
    var SRC = /^(SCRIPT|IMG|IFRAME|SOURCE|EMBED|VIDEO|AUDIO|TRACK)$/;
    Element.prototype.setAttribute = function (n, v) {
      try {
        var ln = String(n).toLowerCase();
        if (((ln === 'src' && SRC.test(this.tagName)) || (ln === 'href' && this.tagName === 'LINK')) && decide(String(v))) return;
      } catch (e) {}
      return sa.apply(this, arguments);
    };
    new MutationObserver(function (list) {
      for (var i = 0; i < list.length; i++) {
        var add = list[i].addedNodes;
        for (var j = 0; j < add.length; j++) {
          var n = add[j];
          if (n.nodeType !== 1 || !n.getAttribute) continue;
          var s = null;
          if (SRC.test(n.tagName)) s = n.getAttribute('src');
          else if (n.tagName === 'LINK') s = n.getAttribute('href');
          if (s && decide(s) && n.parentNode) n.parentNode.removeChild(n);
        }
      }
    }).observe(document, { childList: true, subtree: true });
  } catch (e) {}

  // ---- privacidade ----
  if (CFG0.dnt) {
    try {
      Object.defineProperty(navigator, 'doNotTrack', { get: function () { return '1'; } });
      Object.defineProperty(navigator, 'globalPrivacyControl', { get: function () { return true; } });
    } catch (e) {}
  }
  if (CFG0.paranoid) {
    try {
      ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel', 'RTCSessionDescription'].forEach(function (n) {
        Object.defineProperty(window, n, { value: undefined, configurable: true });
      });
    } catch (e) {}
  }
  // JavaScript desligado (melhor esforço): CSP via <meta> inserida o mais cedo possível
  var jsOk = CFG0.js !== false && (!CFG0.paranoid || (CFG0.js_allow || []).indexOf(page) >= 0);
  if (!jsOk && /^https?:$/.test(location.protocol)) {
    var inserted = false;
    var put = function () {
      if (inserted || !document.documentElement) return;
      var head = document.head || document.querySelector('head');
      if (!head) return;
      inserted = true;
      var m = document.createElement('meta');
      m.httpEquiv = 'Content-Security-Policy';
      m.content = "script-src 'none'";
      head.insertBefore(m, head.firstChild);
    };
    new MutationObserver(put).observe(document, { childList: true, subtree: true });
    put();
  }

  // ---- gesto do usuário (para o bloqueio de pop-ups) e atalhos ----
  var lastUi = 0;
  function ui() { var n = Date.now(); if (n - lastUi > 300) { lastUi = n; send({ t: 'ui' }); } }
  addEventListener('pointerdown', function (e) { if (e.isTrusted) ui(); }, true);
  var FWD = { 'ctrl+t': 1, 'ctrl+w': 1, 'ctrl+l': 1, 'ctrl+f': 1, 'ctrl+d': 1, 'ctrl+shift+n': 1, 'f11': 1,
              'ctrl+shift+delete': 1, 'ctrl+tab': 1, 'ctrl+shift+tab': 1, 'escape': 2 };
  addEventListener('keydown', function (e) {
    if (!e.isTrusted) return;
    ui();
    var k = (e.key || '').toLowerCase();
    var combo = ((e.ctrlKey || e.metaKey) ? 'ctrl+' : '') + (e.shiftKey ? 'shift+' : '') + (e.altKey ? 'alt+' : '') + k;
    if (FWD[combo]) {
      if (FWD[combo] === 1) { e.preventDefault(); e.stopPropagation(); }
      send({ t: 'key', k: combo });
    }
  }, true);

  // ---- mudanças de endereço em apps de página única ----
  var tm = null;
  function urlChanged() { clearTimeout(tm); tm = setTimeout(function () { send({ t: 'url' }); }, 120); }
  try {
    ['pushState', 'replaceState'].forEach(function (f) {
      var o = history[f];
      history[f] = function () { var r = o.apply(this, arguments); urlChanged(); return r; };
    });
    addEventListener('popstate', urlChanged);
    addEventListener('hashchange', urlChanged);
  } catch (e) {}

  // ---- links: limpa rastreadores e sobe http -> https no clique ----
  addEventListener('click', function (e) {
    try {
      var a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
      if (!a || !e.isTrusted) return;
      var u = new URL(a.href);
      var c = C();
      var changed = false;
      if (c.strip) {
        ['utm_source','utm_medium','utm_campaign','utm_term','utm_content','utm_id','fbclid','gclid','dclid','msclkid',
         'mc_eid','igshid','yclid','_hsenc','_hsmi','mkt_tok','ref_src','twclid'].forEach(function (p) {
          if (u.searchParams.has(p)) { u.searchParams.delete(p); changed = true; }
        });
      }
      if (c.https && u.protocol === 'http:' && !/^(localhost|127\.|10\.|192\.168\.)/.test(u.hostname)) { u.protocol = 'https:'; changed = true; }
      if (changed) a.href = u.toString();
    } catch (err) {}
  }, true);
})();
