(function () {
  function lum(c) {
    var m = c && c.match(/\d+(\.\d+)?/g);
    if (!m || m.length < 3) return 1;
    if (m.length >= 4 && parseFloat(m[3]) === 0) return 1;
    return (0.299 * m[0] + 0.587 * m[1] + 0.114 * m[2]) / 255;
  }
  var bg = getComputedStyle(document.body || document.documentElement).backgroundColor;
  if (lum(bg) < 0.4) return; // já é escuro
  var s = document.createElement('style');
  s.setAttribute('data-yy', 'dark');
  s.textContent = 'html{filter:invert(1) hue-rotate(180deg)!important;background:#fff!important}' +
    'img,video,picture,canvas,svg image,[style*="background-image"]{filter:invert(1) hue-rotate(180deg)!important}';
  document.documentElement.appendChild(s);
})();
