['copy', 'cut', 'paste', 'contextmenu', 'selectstart', 'dragstart'].forEach(function (ev) {
  document.addEventListener(ev, function (e) { e.stopImmediatePropagation(); }, true);
});
