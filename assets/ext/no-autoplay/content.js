(function () {
  var interacted = false;
  ['pointerdown', 'touchstart', 'keydown', 'click'].forEach(function (ev) {
    window.addEventListener(ev, function () { interacted = true; }, { capture: true, passive: true });
  });
  document.addEventListener('play', function (e) {
    if (!interacted && e.target && e.target.pause) { try { e.target.pause(); } catch (x) {} }
  }, true);
})();
