(function () {
  var words = ['rejeitar', 'recusar', 'somente necess', 'apenas necess', 'reject all', 'reject', 'decline', 'only necessary', 'necessary only', 'refuser', 'tout refuser'];
  var tries = 0;
  function run() {
    var btns = document.querySelectorAll('button,a[role=button],[role=button]');
    for (var i = 0; i < btns.length; i++) {
      var t = (btns[i].innerText || '').trim().toLowerCase();
      if (t && t.length < 40 && words.some(function (w) { return t.indexOf(w) >= 0; })) {
        var box = btns[i].closest('[id*=cookie],[class*=cookie],[id*=consent],[class*=consent],[id*=cmp],[class*=cmp]');
        if (box) { btns[i].click(); return; }
      }
    }
    if (++tries < 4) setTimeout(run, 900);
  }
  setTimeout(run, 600);
})();
