/* Theme toggle: auto (follow OS) -> light -> dark. Persists in localStorage "zoo.theme". */
(function () {
  'use strict';
  var KEY = 'zoo.theme', ORDER = ['auto', 'light', 'dark'], ICON = { auto: 'Auto', light: 'Light', dark: 'Dark' };
  function get() { var q=/[?&]theme=(light|dark)/.exec(location.search); if (q) return q[1]; try { var t = localStorage.getItem(KEY); return ORDER.indexOf(t) >= 0 ? t : 'auto'; } catch (e) { return 'auto'; } }
  function apply(t) {
    var r = document.documentElement;
    if (t === 'auto') r.removeAttribute('data-theme'); else r.setAttribute('data-theme', t);
    var b = document.getElementById('theme');
    if (b) { b.textContent = 'Theme: ' + ICON[t]; b.title = 'Colour theme: ' + ICON[t] + ' (click to change)'; }
  }
  function set(t) { try { localStorage.setItem(KEY, t); } catch (e) { /* ignore */ } apply(t); location.reload(); }
  var b = document.getElementById('theme');
  apply(get());
  if (b) b.onclick = function () { set(ORDER[(ORDER.indexOf(get()) + 1) % 3]); };
})();
