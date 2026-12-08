(function () {
  var old = document.getElementById('yy-reader');
  if (old) { old.remove(); document.documentElement.style.overflow = ''; return; }

  var candidates = document.querySelectorAll('article, main, [role=main], .post, .article, .entry-content, #content, .content');
  var best = null, bestScore = 0;
  function score(el) {
    var ps = el.querySelectorAll('p'), n = 0;
    for (var i = 0; i < ps.length; i++) n += (ps[i].innerText || '').length;
    return n;
  }
  for (var i = 0; i < candidates.length; i++) {
    var sc = score(candidates[i]);
    if (sc > bestScore) { best = candidates[i]; bestScore = sc; }
  }
  if (!best) best = document.body;

  var clone = best.cloneNode(true);
  clone.querySelectorAll('script,style,noscript,nav,aside,footer,form,iframe,button,input,select,svg,canvas,video,audio,[class*=share],[class*=comment],[class*=related],[class*=newsletter],[id*=comment]').forEach(function (n) { n.remove(); });
  clone.querySelectorAll('*').forEach(function (n) {
    var keep = { href: 1, src: 1, alt: 1 };
    Array.prototype.slice.call(n.attributes).forEach(function (a) { if (!keep[a.name]) n.removeAttribute(a.name); });
    if (n.tagName === 'A' && /^\s*javascript:/i.test(n.getAttribute('href') || '')) n.removeAttribute('href');
  });

  var root = document.createElement('div');
  root.id = 'yy-reader';
  var dark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
  var size = 19;
  function paint() {
    root.style.cssText = 'position:fixed;inset:0;z-index:2147483647;overflow:auto;-webkit-overflow-scrolling:touch;' +
      'background:' + (dark ? '#000' : '#fff') + ';color:' + (dark ? '#eee' : '#111') + ';font:' + size + 'px/1.7 Georgia,serif;';
  }
  paint();

  var bar = document.createElement('div');
  bar.style.cssText = 'position:sticky;top:0;display:flex;gap:8px;justify-content:flex-end;padding:10px 14px;background:inherit;border-bottom:1px solid #8884;font:14px system-ui,sans-serif';
  function btn(label, fn) {
    var b = document.createElement('button');
    b.textContent = label;
    b.style.cssText = 'padding:8px 14px;border-radius:18px;border:1px solid #888;background:transparent;color:inherit;font:inherit';
    b.onclick = fn;
    bar.appendChild(b);
  }
  btn('A−', function () { size = Math.max(13, size - 2); paint(); });
  btn('A+', function () { size = Math.min(32, size + 2); paint(); });
  btn('☯', function () { dark = !dark; paint(); });
  btn('✕', function () { root.remove(); document.documentElement.style.overflow = ''; });
  root.appendChild(bar);

  var art = document.createElement('div');
  art.style.cssText = 'max-width:680px;margin:0 auto;padding:18px 20px 80px;word-wrap:break-word';
  var h = document.createElement('h1');
  h.textContent = document.title;
  h.style.cssText = 'font:700 1.5em/1.25 system-ui,sans-serif;margin:.4em 0 .8em';
  art.appendChild(h);
  art.appendChild(clone);
  var style = document.createElement('style');
  style.textContent = '#yy-reader img{max-width:100%;height:auto}#yy-reader a{color:inherit;text-decoration:underline}#yy-reader pre{overflow:auto;padding:12px;background:#8882;border-radius:8px}';
  root.appendChild(style);
  root.appendChild(art);
  document.documentElement.style.overflow = 'hidden';
  document.documentElement.appendChild(root);
})();
