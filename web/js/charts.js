/* Hand-written SVG charts: Z.chart.scatter / heatmap / dots / bars. No dependencies. */
window.Z = window.Z || {};
(function () {
  'use strict';
  var NS = 'http://www.w3.org/2000/svg';
  var DARK = { c: ['#3987e5', '#d95926', '#199e70', '#c98500', '#d55181', '#0ca30c', '#9085e9', '#e66767'],
    fg: '#e6e8ee', mute: '#8d93a3', grid: '#2a2f3c', bg: '#0f1117',
    open: '#199e70', weights: '#c98500', closed: '#e66767', pos: '#3987e5', neg: '#e66767', mid: '#383835' };
  var LIGHT = { c: ['#2a78d6', '#eb6834', '#1baf7a', '#eda100', '#e87ba4', '#008300', '#6250d6', '#e34948'],
    fg: '#1b1d24', mute: '#5f6475', grid: '#e3e5ea', bg: '#ffffff',
    open: '#1baf7a', weights: '#eda100', closed: '#e34948', pos: '#2a78d6', neg: '#e34948', mid: '#f0efec' };

  function isDark() {
    try {
      var m = /rgba?\((\d+)[ ,]+(\d+)[ ,]+(\d+)(?:[ ,/]+([\d.]+))?/.exec(getComputedStyle(document.body).backgroundColor);
      if (m && (m[4] === undefined || +m[4] > 0)) return (0.299 * m[1] + 0.587 * m[2] + 0.114 * m[3]) < 128;
    } catch (e) { /* ignore */ }
    var t = document.documentElement.getAttribute('data-theme');
    if (t) return t === 'dark';
    return !!(window.matchMedia && matchMedia('(prefers-color-scheme: dark)').matches);
  }
  var P = DARK;
  function theme() { P = isDark() ? DARK : LIGHT; }
  /* css colour with fallback; accepts 'c3', 'fg', ... or a raw colour string */
  function C(name) {
    var m = /^c([1-8])$/.exec(name);
    if (m) return 'var(--' + name + ',' + P.c[m[1] - 1] + ')';
    if (P[name] && typeof P[name] === 'string') return 'var(--' + name + ',' + P[name] + ')';
    return name;
  }

  function h(tag, attrs, kids) {
    var e = document.createElementNS(NS, tag);
    if (attrs) for (var k in attrs) {
      var v = attrs[k];
      if (v == null) continue;
      if (k === 'text') e.textContent = v; else e.setAttribute(k, v);
    }
    if (kids) kids.forEach(function (c) { if (c) e.appendChild(c); });
    return e;
  }
  function T(x, y, text, o) {
    o = o || {};
    return h('text', { x: x, y: y, text: text, 'text-anchor': o.anchor || 'start', 'font-size': o.size || 11,
      fill: C(o.fill || 'mute'), 'dominant-baseline': o.base || 'auto', transform: o.rot ? 'rotate(' + o.rot + ' ' + x + ' ' + y + ')' : null,
      style: o.halo ? 'paint-order:stroke;stroke:' + C('bg') + ';stroke-width:3px;stroke-linejoin:round' : null,
      'font-weight': o.weight, 'pointer-events': 'none' });
  }
  var cv;
  function tw(s, size) {
    try {
      cv = cv || document.createElement('canvas').getContext('2d');
      cv.font = (size || 11) + 'px system-ui, sans-serif';
      return cv.measureText(s).width;
    } catch (e) { return String(s).length * 6.2 * (size || 11) / 11; }
  }
  function clip(s, n) { s = String(s); return s.length > n ? s.slice(0, n - 1) + '…' : s; }

  /* number formatting */
  function fmt(v) {
    if (v == null || isNaN(v)) return '';
    var a = Math.abs(v), s;
    function r(x) { return String(+x.toPrecision(3)); }
    if (a >= 1e12) s = r(v / 1e12) + 'T';
    else if (a >= 1e9) s = r(v / 1e9) + 'B';
    else if (a >= 1e6) s = r(v / 1e6) + 'M';
    else if (a >= 1e4) s = r(v / 1e3) + 'K';
    else if (a >= 100) s = String(Math.round(v));
    else s = r(v);
    return s;
  }
  function niceStep(span, n) {
    var raw = span / n, p = Math.pow(10, Math.floor(Math.log10(raw))), f = raw / p;
    return (f < 1.5 ? 1 : f < 3 ? 2 : f < 7 ? 5 : 10) * p;
  }
  function linScale(lo, hi, a, b, nice, nt) {
    if (lo === hi) { lo -= 1; hi += 1; }
    var ticks = [], st = niceStep(hi - lo, nt || 6);
    if (nice) { lo = Math.floor(lo / st) * st; hi = Math.ceil(hi / st) * st; }
    for (var t = Math.ceil(lo / st - 1e-9) * st; t <= hi + st * 1e-9; t += st) ticks.push(+t.toPrecision(12));
    var f = function (v) { return a + (v - lo) / (hi - lo) * (b - a); };
    f.lo = lo; f.hi = hi; f.ticks = ticks; return f;
  }
  function logScale(lo, hi, a, b) {
    lo = lo * 0.7; hi = hi * 1.3;
    var l0 = Math.log10(lo), l1 = Math.log10(hi), span = l1 - l0, mult = span <= 1.5 ? [1, 2, 5] : span <= 3.2 ? [1, 3] : [1], ticks = [];
    for (var d = Math.floor(l0); d <= Math.ceil(l1); d++) mult.forEach(function (m) {
      var v = m * Math.pow(10, d); if (v >= lo && v <= hi) ticks.push(v);
    });
    if (span > 7) ticks = ticks.filter(function (v, i) { return i % 2 === 0; });
    var f = function (v) { return a + (Math.log10(v) - l0) / (l1 - l0) * (b - a); };
    f.lo = lo; f.hi = hi; f.ticks = ticks; return f;
  }

  /* one shared tooltip */
  var tip;
  function tipEl() {
    if (tip && document.body.contains(tip)) return tip;
    tip = document.createElement('div');
    tip.className = 'zc-tip'; tip.setAttribute('role', 'tooltip');
    tip.style.cssText = 'position:fixed;z-index:9999;pointer-events:none;display:none;max-width:280px;padding:7px 10px;' +
      'border-radius:6px;font:12px/1.4 system-ui,sans-serif;box-shadow:0 4px 16px rgba(0,0,0,.35);' +
      'background:var(--panel,' + P.bg + ');color:var(--fg,' + P.fg + ');border:1px solid var(--grid,' + P.grid + ')';
    document.body.appendChild(tip);
    return tip;
  }
  function hideTip() { if (tip) tip.style.display = 'none'; }
  function showTip(d, px, py, rect) {
    var t = tipEl();
    t.style.background = 'var(--panel,' + P.bg + ')'; t.style.color = C('fg'); t.style.borderColor = C('grid');
    t.textContent = '';
    if (d.title) {
      var hd = document.createElement('div'); hd.style.cssText = 'font-weight:600;display:flex;align-items:center;gap:6px';
      if (d.color) { var k = document.createElement('span'); k.style.cssText = 'width:10px;height:3px;border-radius:2px;flex:none;background:' + d.color; hd.appendChild(k); }
      var tt = document.createElement('span'); tt.textContent = d.title; hd.appendChild(tt); t.appendChild(hd);
    }
    (d.rows || []).forEach(function (r) {
      var row = document.createElement('div'); row.style.cssText = 'display:flex;gap:10px;justify-content:space-between';
      var a = document.createElement('span'); a.textContent = r[0]; a.style.color = C('mute');
      var b = document.createElement('span'); b.textContent = r[1]; b.style.fontWeight = '600';
      row.appendChild(a); row.appendChild(b); t.appendChild(row);
    });
    t.style.display = 'block';
    var w = t.offsetWidth, ht = t.offsetHeight, vw = window.innerWidth, vh = window.innerHeight, x, y;
    if (rect) { x = rect.left + rect.width / 2 - w / 2; y = rect.top - ht - 8; if (y < 4) y = rect.bottom + 8; }
    else { x = px + 14; y = py + 14; if (x + w > vw - 4) x = px - w - 14; if (y + ht > vh - 4) y = py - ht - 14; }
    t.style.left = Math.max(4, Math.min(x, vw - w - 4)) + 'px'; t.style.top = Math.max(4, y) + 'px';
  }
  function go(href) {
    if (typeof href !== 'string') return;
    if (href.charAt(0) === '#') location.hash = href; else window.open(href, '_blank', 'noopener');
  }
  /* turn an svg group into an interactive mark */
  function mark(g, d, href, label) {
    g.setAttribute('tabindex', '0');
    g.setAttribute('class', 'zc-mark' + (href ? ' zc-link' : ''));
    g.setAttribute('role', href ? 'link' : 'img');
    g.setAttribute('aria-label', label || d.title || '');
    g.insertBefore(h('title', { text: label || d.title || '' }), g.firstChild);
    g.addEventListener('pointerenter', function (e) { showTip(d, e.clientX, e.clientY); });
    g.addEventListener('pointermove', function (e) { showTip(d, e.clientX, e.clientY); });
    g.addEventListener('pointerleave', hideTip);
    g.addEventListener('focus', function () { showTip(d, 0, 0, g.getBoundingClientRect()); });
    g.addEventListener('blur', hideTip);
    if (href) {
      g.addEventListener('click', function () { go(href); });
      g.addEventListener('keydown', function (e) { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); go(href); } });
    }
    return g;
  }
  function injectCss() {
    if (document.getElementById('zc-style')) return;
    var s = document.createElement('style'); s.id = 'zc-style';
    s.textContent = '.zc-root{position:relative;min-width:0}.zc-root svg{display:block;max-width:100%;overflow:visible}' +
      '.zc-root text{font-family:system-ui,-apple-system,"Segoe UI",sans-serif}' +
      '.zc-mark{outline:none}.zc-link{cursor:pointer}' +
      '.zc-mark:hover .zc-vis,.zc-mark:focus-visible .zc-vis{stroke:' + 'var(--fg,#e6e8ee)' + ';stroke-width:2px}' +
      '.zc-legend{display:flex;flex-wrap:wrap;gap:4px 14px;margin:0 0 6px;font:11px system-ui,sans-serif;color:var(--mute,#8d93a3)}' +
      '.zc-legend span{display:inline-flex;align-items:center;gap:5px}.zc-legend i{width:9px;height:9px;border-radius:50%;display:inline-block}';
    document.head.appendChild(s);
  }
  function legend(el, items, square) {
    if (!items || !items.length) return;
    var d = document.createElement('div'); d.className = 'zc-legend';
    items.forEach(function (it) {
      var s = document.createElement('span'), i = document.createElement('i');
      i.style.background = C(it.color); if (square) i.style.borderRadius = '2px';
      var t = document.createElement('span'); t.textContent = it.label;
      s.appendChild(i); s.appendChild(t); d.appendChild(s);
    });
    el.appendChild(d);
  }
  function axisTitle(svg, text, x, y, rot) { if (text) svg.appendChild(T(x, y, text, { anchor: 'middle', size: 12, rot: rot })); }

  /* chart lifecycle: renders into el, re-renders on width change */
  function make(el, opts, draw) {
    injectCss();
    var o = opts || {}, lastW = -1, raf = 0, ro = null;
    function render() {
      theme(); hideTip();
      el.textContent = ''; el.classList.add('zc-root');
      var W = Math.max(240, Math.floor(el.clientWidth) || 600);
      lastW = Math.floor(el.clientWidth);
      draw(el, W, o);
    }
    render();
    if (window.ResizeObserver) {
      ro = new ResizeObserver(function () {
        if (Math.floor(el.clientWidth) === lastW) return;
        cancelAnimationFrame(raf); raf = requestAnimationFrame(render);
      });
      ro.observe(el);
    }
    return {
      update: function (n) { o = Object.assign({}, o, n || {}); render(); },
      destroy: function () { if (ro) ro.disconnect(); cancelAnimationFrame(raf); hideTip(); el.textContent = ''; }
    };
  }

  function mkSvg(W, H) {
    return h('svg', { width: W, height: H, viewBox: '0 0 ' + W + ' ' + H, role: 'group' });
  }
  function hasVal(v) { return v != null && !isNaN(v); }

  /* ---------------- scatter ---------------- */
  function scatter(el, opts) {
    return make(el, opts, function (el, W, o) {
      var pts = (o.points || []).filter(function (p) { return hasVal(p.x) && hasVal(p.y) && (!o.xLog || p.x > 0) && (!o.yLog || p.y > 0); });
      legend(el, o.legend);
      var H = o.height || Math.max(300, Math.min(480, Math.round(W * 0.58)));
      var ml = o.yLabel ? 62 : 48, mr = 16, mt = 12, mb = o.xLabel ? 48 : 30;
      var svg = mkSvg(W, H); el.appendChild(svg);
      if (!pts.length) { svg.appendChild(T(W / 2, H / 2, 'no data', { anchor: 'middle' })); return; }
      var xs = pts.map(function (p) { return p.x; }), ys = pts.map(function (p) { return p.y; });
      if (hasVal(o.baseline)) ys.push(o.baseline);
      var xmin = Math.min.apply(null, xs), xmax = Math.max.apply(null, xs), ymin = Math.min.apply(null, ys), ymax = Math.max.apply(null, ys);
      var X = o.xLog ? logScale(xmin, xmax, ml, W - mr) : linScale(xmin - (xmax - xmin) * 0.04, xmax + (xmax - xmin) * 0.04, ml, W - mr, true);
      var Y = o.yLog ? logScale(ymin, ymax, H - mb, mt) : linScale(ymin - (ymax - ymin) * 0.06, ymax + (ymax - ymin) * 0.08, H - mb, mt, true);
      var g = h('g'); svg.appendChild(g);
      Y.ticks.forEach(function (t) {
        g.appendChild(h('line', { x1: ml, x2: W - mr, y1: Y(t), y2: Y(t), stroke: C('grid'), 'stroke-width': 1 }));
        g.appendChild(T(ml - 8, Y(t), fmt(t), { anchor: 'end', base: 'central' }));
      });
      X.ticks.forEach(function (t) {
        g.appendChild(h('line', { x1: X(t), x2: X(t), y1: mt, y2: H - mb, stroke: C('grid'), 'stroke-width': 1, 'stroke-opacity': 0.5 }));
        g.appendChild(T(X(t), H - mb + 16, fmt(t), { anchor: 'middle' }));
      });
      g.appendChild(h('line', { x1: ml, x2: W - mr, y1: H - mb, y2: H - mb, stroke: C('mute'), 'stroke-width': 1 }));
      axisTitle(svg, o.xLabel, (ml + W - mr) / 2, H - 8);
      axisTitle(svg, o.yLabel, 14, (mt + H - mb) / 2, -90);
      if (hasVal(o.baseline)) {
        var by = Y(o.baseline);
        g.appendChild(h('line', { x1: ml, x2: W - mr, y1: by, y2: by, stroke: C('mute'), 'stroke-width': 1.5, 'stroke-dasharray': '5 4' }));
        g.appendChild(T(W - mr - 4, by - 5, 'random', { anchor: 'end', halo: true }));
      }
      /* frontier: running maximum of y scanning x ascending */
      var front = [];
      if (o.frontier) {
        var sorted = pts.slice().sort(function (a, b) { return a.x - b.x || b.y - a.y; }), best = -Infinity;
        sorted.forEach(function (p) { if (p.y > best) { front.push(p); best = p.y; } });
        if (front.length > 1) {
          var d = front.map(function (p, i) { return (i ? 'L' : 'M') + X(p.x) + ' ' + Y(p.y); }).join('');
          g.appendChild(h('path', { d: d, fill: 'none', stroke: C('fg'), 'stroke-width': 2, 'stroke-opacity': 0.55, 'stroke-linejoin': 'round' }));
        }
      }
      var onF = new Set(front);
      var order = pts.filter(function (p) { return !onF.has(p); }).concat(front);
      order.forEach(function (p) {
        var r = p.r || 5, col = C(p.color || 'c1'), cx = X(p.x), cy = Y(p.y);
        var rows = [[(o.xLabel || 'x'), fmt(p.x)], [(o.yLabel || 'y'), fmt(p.y)]];
        var d = { title: p.title || p.label || '', color: col, rows: rows };
        var m = h('g', null, [
          h('circle', { cx: cx, cy: cy, r: Math.max(r + 6, 12), fill: 'transparent' }),
          h('circle', { 'class': 'zc-vis', cx: cx, cy: cy, r: r, fill: col, stroke: C('bg'), 'stroke-width': 2, 'fill-opacity': onF.has(p) || !front.length ? 1 : 0.85 })
        ]);
        g.appendChild(mark(m, d, p.href, (p.title || p.label || '') + ': ' + (o.xLabel || 'x') + ' ' + fmt(p.x) + ', ' + (o.yLabel || 'y') + ' ' + fmt(p.y)));
      });
      /* direct labels on frontier points (or on every point with labelAll) where there is room */
      var boxes = [];
      order.forEach(function (p) { boxes.push([X(p.x) - 6, Y(p.y) - 6, X(p.x) + 6, Y(p.y) + 6]); });
      (o.labelAll ? order : front).forEach(function (p) {
        if (!p.label) return;
        var s = clip(p.label, 24), w = tw(s, 11), cx = X(p.x), cy = Y(p.y), selfBox = [cx - 6, cy - 6, cx + 6, cy + 6];
        var cands = [[8, -8, 'start'], [-8, -8, 'end'], [8, 14, 'start'], [-8, 14, 'end']];
        for (var i = 0; i < cands.length; i++) {
          var c = cands[i], x0 = c[2] === 'start' ? cx + c[0] : cx + c[0] - w, b = [x0 - 2, cy + c[1] - 11, x0 + w + 2, cy + c[1] + 3];
          if (b[0] < ml || b[2] > W - mr || b[1] < mt || b[3] > H - mb) continue;
          var clash = boxes.some(function (q) { return !(q[0] === selfBox[0] && q[1] === selfBox[1]) && b[0] < q[2] && b[2] > q[0] && b[1] < q[3] && b[3] > q[1]; });
          if (clash) continue;
          boxes.push(b); g.appendChild(T(cx + c[0], cy + c[1], s, { anchor: c[2], fill: 'fg', halo: true })); break;
        }
      });
    });
  }

  /* ---------------- heatmap ---------------- */
  function hexRgb(x) { return [parseInt(x.substr(1, 2), 16), parseInt(x.substr(3, 2), 16), parseInt(x.substr(5, 2), 16)]; }
  function mix(a, b, t) {
    a = hexRgb(a); b = hexRgb(b);
    return 'rgb(' + [0, 1, 2].map(function (i) { return Math.round(a[i] + (b[i] - a[i]) * t); }).join(',') + ')';
  }
  function heatColor(v) { return v >= 0 ? mix(P.mid, P.pos, Math.min(1, v)) : mix(P.mid, P.neg, Math.min(1, -v)); }
  /* readable text on a heat cell: pick the ink with the higher contrast against the cell's rgb */
  function inkOn(rgb) {
    var m = /(\d+),(\d+),(\d+)/.exec(rgb); if (!m) return 'fg';
    var L = [1, 2, 3].map(function (i) { var c = m[i] / 255; return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4); });
    var lum = 0.2126 * L[0] + 0.7152 * L[1] + 0.0722 * L[2];
    return lum > 0.18 ? '#101319' : '#ffffff';
  }
  var gid = 0;
  function lab(x) { return x && typeof x === 'object' ? String(x.label || x.name || x.id || '') : String(x); }
  function heatmap(el, opts) {
    return make(el, opts, function (el, W, o) {
      var rows = o.rows || [], cols = o.cols || [];
      var rl = rows.map(lab), cl = cols.map(lab);
      var ml = Math.min(180, Math.max.apply(null, rl.map(function (s) { return tw(s, 11); }).concat([20])) + 12);
      var maxc = Math.max.apply(null, cl.map(function (s) { return tw(s, 11); }).concat([20]));
      var mt = Math.min(150, maxc * 0.707 + 14), mr = Math.min(120, (cl.length ? tw(cl[cl.length - 1], 11) * 0.707 : 0) + 8);
      var cell = Math.max(18, Math.min(60, Math.floor((W - ml - mr) / Math.max(1, cols.length))));
      var gw = cell * cols.length, gh = cell * rows.length, H = mt + gh + 46;
      var svg = mkSvg(Math.max(W, ml + gw + mr), H); el.appendChild(svg);
      var showNum = cell >= 36;
      cl.forEach(function (s, j) {
        svg.appendChild(T(ml + j * cell + cell / 2 - 3, mt - 6, clip(s, 26), { rot: -45, anchor: 'start' }));
      });
      rows.forEach(function (r, i) {
        svg.appendChild(T(ml - 8, mt + i * cell + cell / 2, clip(rl[i], 28), { anchor: 'end', base: 'central' }));
        cols.forEach(function (c, j) {
          var v = o.value ? o.value(r, c) : null, x = ml + j * cell, y = mt + i * cell;
          if (!hasVal(v)) {
            svg.appendChild(h('rect', { x: x + 1, y: y + 1, width: cell - 2, height: cell - 2, rx: 3, fill: 'none', stroke: C('grid'), 'stroke-width': 1, 'stroke-dasharray': '2 3' }));
            return;
          }
          var href = o.href ? o.href(r, c) : null, col = heatColor(v);
          var m = h('g', null, [h('rect', { 'class': 'zc-vis', x: x + 1, y: y + 1, width: cell - 2, height: cell - 2, rx: 3, fill: col })]);
          if (showNum) m.appendChild(T(x + cell / 2, y + cell / 2, v.toFixed(2), { anchor: 'middle', base: 'central', size: 10, fill: inkOn(col) }));
          svg.appendChild(mark(m, { title: rl[i] + ' × ' + cl[j], color: col, rows: [['r', v.toFixed(2)]] }, href, rl[i] + ' by ' + cl[j] + ': ' + v.toFixed(2)));
        });
      });
      /* legend: diverging gradient */
      var id = 'zc-hg' + (++gid), lw = Math.min(220, Math.max(120, gw)), lx = ml, ly = mt + gh + 14;
      var grad = h('linearGradient', { id: id, x1: 0, x2: 1, y1: 0, y2: 0 }, [-1, -0.5, 0, 0.5, 1].map(function (v, i) {
        return h('stop', { offset: i * 25 + '%', 'stop-color': heatColor(v) });
      }));
      svg.appendChild(h('defs', null, [grad]));
      svg.appendChild(h('rect', { x: lx, y: ly, width: lw, height: 8, rx: 4, fill: 'url(#' + id + ')' }));
      [[-1, '-1'], [0, '0'], [1, '+1']].forEach(function (t) {
        svg.appendChild(T(lx + (t[0] + 1) / 2 * lw, ly + 21, t[1], { anchor: t[0] < 0 ? 'start' : t[0] > 0 ? 'end' : 'middle' }));
      });
      svg.appendChild(T(lx + lw + 10, ly + 8, o.legendLabel || 'correlation', {}));
    });
  }

  /* ---------------- dots ---------------- */
  function dots(el, opts) {
    return make(el, opts, function (el, W, o) {
      var rows = o.rows || [], rl = rows.map(function (r) { return String(r.label); });
      legend(el, o.legend);
      var ml = Math.min(200, Math.max.apply(null, rl.map(function (s) { return tw(s, 11); }).concat([20])) + 14), mr = 18, mt = 8, mb = o.xLabel ? 46 : 28, rh = 32;
      var H = mt + rows.length * rh + mb, svg = mkSvg(W, H); el.appendChild(svg);
      var xs = [];
      rows.forEach(function (r) { (r.points || []).forEach(function (p) { if (hasVal(p.x) && (!o.xLog || p.x > 0)) xs.push(p.x); }); });
      if (!xs.length) { svg.appendChild(T(W / 2, H / 2, 'no data', { anchor: 'middle' })); return; }
      var lo = Math.min.apply(null, xs), hi = Math.max.apply(null, xs), pad = (hi - lo) * 0.05 || 1;
      var X = o.xLog ? logScale(lo, hi, ml, W - mr) : linScale(lo - pad, hi + pad, ml, W - mr, true);
      X.ticks.forEach(function (t) {
        svg.appendChild(h('line', { x1: X(t), x2: X(t), y1: mt, y2: H - mb, stroke: C('grid'), 'stroke-width': 1 }));
        svg.appendChild(T(X(t), H - mb + 16, fmt(t), { anchor: 'middle' }));
      });
      axisTitle(svg, o.xLabel, (ml + W - mr) / 2, H - 8);
      rows.forEach(function (r, i) {
        var cy = mt + i * rh + rh / 2;
        svg.appendChild(h('line', { x1: ml, x2: W - mr, y1: cy, y2: cy, stroke: C('grid'), 'stroke-width': 1, 'stroke-opacity': 0.6 }));
        svg.appendChild(T(ml - 10, cy, clip(rl[i], 30), { anchor: 'end', base: 'central', fill: 'fg' }));
        var pts = (r.points || []).filter(function (p) { return hasVal(p.x); }).sort(function (a, b) { return a.x - b.x; });
        var lastX = -1e9, k = 0;
        pts.forEach(function (p) {
          var cx = X(p.x);
          k = cx - lastX < 10 ? k + 1 : 0; lastX = cx;
          var dy = k === 0 ? 0 : (k % 2 ? -1 : 1) * Math.ceil(k / 2) * 5, col = C(p.color || 'c1');
          var m = h('g', null, [
            h('circle', { cx: cx, cy: cy + dy, r: 12, fill: 'transparent' }),
            h('circle', { 'class': 'zc-vis', cx: cx, cy: cy + dy, r: 5, fill: col, stroke: C('bg'), 'stroke-width': 2 })
          ]);
          var title = p.title || rl[i];
          svg.appendChild(mark(m, { title: title, color: col, rows: [[rl[i], fmt(p.x)]].concat(o.xLabel ? [] : []) }, p.href, title + ': ' + fmt(p.x)));
        });
      });
    });
  }

  /* ---------------- bars ---------------- */
  function barPath(x, y, w, h_, r, roundRight) {
    r = Math.min(r, w / 2, h_ / 2);
    if (!roundRight || r <= 0) return 'M' + x + ' ' + y + 'h' + w + 'v' + h_ + 'h' + (-w) + 'z';
    return 'M' + x + ' ' + y + 'h' + (w - r) + 'a' + r + ' ' + r + ' 0 0 1 ' + r + ' ' + r + 'v' + (h_ - 2 * r) +
      'a' + r + ' ' + r + ' 0 0 1 ' + (-r) + ' ' + r + 'h' + (-(w - r)) + 'z';
  }
  function bars(el, opts) {
    return make(el, opts, function (el, W, o) {
      var rows = o.rows || [], stacked = o.stacked !== false, rl = rows.map(function (r) { return String(r.label); });
      legend(el, o.legend, true);
      var ml = Math.min(200, Math.max.apply(null, rl.map(function (s) { return tw(s, 11); }).concat([20])) + 14), mr = 52, mt = 6, mb = o.xLabel ? 46 : 28;
      var maxParts = Math.max.apply(null, rows.map(function (r) { return (r.parts || []).length; }).concat([1]));
      var bh = stacked ? 18 : 11, gap = 2, groupH = stacked ? bh : maxParts * bh + (maxParts - 1) * gap, rh = groupH + 16;
      var H = mt + rows.length * rh + mb, svg = mkSvg(W, H); el.appendChild(svg);
      var mx = 0;
      rows.forEach(function (r) {
        var ps = (r.parts || []).map(function (p) { return Math.max(0, p.v || 0); });
        mx = Math.max(mx, stacked ? ps.reduce(function (a, b) { return a + b; }, 0) : Math.max.apply(null, ps.concat([0])));
      });
      var X = linScale(0, mx || 1, ml, W - mr, true);
      X.ticks.forEach(function (t) {
        svg.appendChild(h('line', { x1: X(t), x2: X(t), y1: mt, y2: H - mb, stroke: C('grid'), 'stroke-width': 1 }));
        svg.appendChild(T(X(t), H - mb + 16, fmt(t), { anchor: 'middle' }));
      });
      axisTitle(svg, o.xLabel, (ml + W - mr) / 2, H - 8);
      rows.forEach(function (r, i) {
        var y0 = mt + i * rh + (rh - groupH) / 2, parts = r.parts || [], acc = 0, tot = 0;
        svg.appendChild(T(ml - 10, y0 + groupH / 2, clip(rl[i], 30), { anchor: 'end', base: 'central', fill: 'fg' }));
        var nz = parts.map(function (p, k) { return (p.v || 0) > 0 ? k : -1; }).filter(function (k) { return k >= 0; });
        var lastK = nz.length ? nz[nz.length - 1] : -1;
        parts.forEach(function (p, k) {
          var v = Math.max(0, p.v || 0), col = C(p.color || ('c' + (k % 8 + 1))), title = p.title || rl[i];
          tot += v;
          var x, w, y, last;
          if (stacked) { x = X(acc); w = X(acc + v) - x; y = y0; last = k === lastK; acc += v; if (!last && w > 2) w -= 2; }
          else { x = ml; w = X(v) - ml; y = y0 + k * (bh + gap); last = true; }
          if (v <= 0 || w <= 0) return;
          var m = h('g', null, [
            h('rect', { x: x, y: y - 3, width: Math.max(w, 10), height: bh + 6, fill: 'transparent' }),
            h('path', { 'class': 'zc-vis', d: barPath(x, y, w, bh, 4, last), fill: col })
          ]);
          svg.appendChild(mark(m, { title: title, color: col, rows: [[rl[i], fmt(v)]] }, p.href, title + ': ' + fmt(v)));
          if (!stacked) svg.appendChild(T(x + w + 5, y + bh / 2, fmt(v), { base: 'central', size: 10 }));
        });
        if (stacked) svg.appendChild(T(X(acc) + 6, y0 + bh / 2, fmt(tot), { base: 'central', size: 10 }));
      });
    });
  }

  /* ---- HTML/CSS charts: diverging bars and a split bar. Generic: any signed per-row quantity. ----
     Z.chart.diverging(el,{rows,pos:{name,color},neg:{name,color},max,axisLabel})
       row: {label(html), v(signed; + goes right toward pos), lo,hi (whisker, same units), left,right (html printed at the ends),
             note(html, right column), chip(html, after label), group(heading), title, flag(bool)}
       color = CSS colour, e.g. 'var(--c1)'.   Z.chart.splitBar(el,{parts:[{n,color,label}],gap}) */
  function esc2(s) { return String(s == null ? '' : s).replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); }
  function injectDiv() {
    if (document.getElementById('zd-style')) return;
    var s = document.createElement('style'); s.id = 'zd-style';
    s.textContent = [
      '.zd{display:grid;grid-template-columns:250px 46px minmax(180px,1fr) 46px 150px;gap:0 8px;align-items:center;font-size:13px;min-width:710px}',
      '.zd-wrap{overflow-x:auto}',
      '.zd-hd{display:contents;color:var(--mute);font-size:11px}.zd-hd .l{grid-column:3;display:flex;justify-content:space-between;padding-bottom:3px}',
      '.zd-hd b{font-weight:600;display:inline-flex;align-items:center;gap:5px}.zd-hd i{width:9px;height:9px;border-radius:50%;display:inline-block}',
      '.zd-g{grid-column:1/-1;margin:12px 0 2px;padding-bottom:3px;border-bottom:1px solid var(--line);font-size:11px;letter-spacing:.05em;text-transform:uppercase;color:var(--mute);font-weight:600;display:flex;justify-content:space-between}',
      '.zd-r{display:contents}.zd-r>*{padding:3px 0;border-bottom:1px solid var(--soft)}',
      '.zd-r>.zd-v:empty{border-bottom-color:transparent}.zd-lb{line-height:1.25;overflow-wrap:anywhere}.zd-lb small{color:var(--mute);font-size:11px;margin-left:4px}',
      '.zd-v{font-family:var(--font-mono,ui-monospace,monospace);font-size:12px;color:var(--mute)}.zd-v.l{text-align:right}.zd-v.on{color:var(--ink);font-weight:700}',
      '.zd-tr{position:relative;height:16px;background:var(--soft);border-radius:3px;padding:0!important;margin:3px 0}',
      '.zd-tr:before{content:"";position:absolute;left:50%;top:-2px;bottom:-2px;border-left:1px solid var(--ink);opacity:.55;z-index:2}',
      '.zd-tr i{position:absolute;top:2px;bottom:2px;min-width:2px}.zd-tr i.p{left:50%;border-radius:0 4px 4px 0}.zd-tr i.n{right:50%;border-radius:4px 0 0 4px}',
      '.zd-tr u{position:absolute;top:50%;height:1px;background:var(--ink);opacity:.8;z-index:1}.zd-tr u:before,.zd-tr u:after{content:"";position:absolute;top:-3px;height:7px;border-left:1px solid var(--ink)}.zd-tr u:before{left:0}.zd-tr u:after{right:0}',
      '.zd-r.off>*{opacity:.65}.zd-r.off .zd-tr{background:repeating-linear-gradient(135deg,var(--soft) 0 5px,var(--line) 5px 7px)}.zd-r.off .zd-lb,.zd-r.off .zd-lb a{color:var(--mute)}',
      '.zd-nt{font-size:11px;color:var(--mute);font-family:var(--font-mono,ui-monospace,monospace);white-space:nowrap;text-align:right}',
      '.zd-chip{display:inline-block;background:var(--soft);border:1px solid var(--line);border-radius:9px;padding:0 6px;font-size:10px;color:var(--mute);margin-left:5px;white-space:nowrap;vertical-align:1px;cursor:help}',
      '.zd-chip.warn{border-color:var(--part);color:var(--part)}',
      '.zd-sp{display:flex;gap:2px;height:30px;font-size:13px;font-weight:700;font-family:var(--font-mono,ui-monospace,monospace)}',
      '.zd-sp span{display:flex;align-items:center;justify-content:center;min-width:0;color:#fff;overflow:hidden}.zd-sp span:first-child{border-radius:6px 2px 2px 6px}.zd-sp span:last-child{border-radius:2px 6px 6px 2px}.zd-sp span.t{color:var(--ink)}'
    ].join('\n');
    document.head.appendChild(s);
  }
  function diverging(el, o) {
    injectDiv();
    var rows = o.rows || [], pos = o.pos || {}, neg = o.neg || {};
    var L = o.max || Math.max.apply(null, rows.map(function (r) {
      return Math.max(Math.abs(r.v || 0), Math.abs(r.lo || 0), Math.abs(r.hi || 0));
    }).concat([1e-9])) * 1.08;
    function x(v) { return 50 + Math.max(-L, Math.min(L, v)) / L * 50; }
    var h = '<div class="zd-wrap"><div class="zd"><div class="zd-hd"><span></span><span></span><span class="l"><b><i style="background:' + neg.color + '"></i>' + esc2(neg.name) + ' leads</b><b>' + esc2(pos.name) + ' leads<i style="background:' + pos.color + '"></i></b></span><span></span><span></span></div>';
    var last = null;
    rows.forEach(function (r) {
      if (r.group != null && r.group !== last) { last = r.group; h += '<div class="zd-g"><span>' + r.group + '</span><span>' + (r.groupNote || '') + '</span></div>'; }
      var v = r.off ? null : r.v, bar = '';
      if (v != null && isFinite(v) && v !== 0) {
        bar = v > 0 ? '<i class="p" style="width:' + (x(v) - 50).toFixed(2) + '%;background:' + pos.color + '"></i>' : '<i class="n" style="width:' + (50 - x(v)).toFixed(2) + '%;background:' + neg.color + '"></i>';
      }
      var wh = (r.lo != null && r.hi != null) ? '<u style="left:' + x(r.lo).toFixed(2) + '%;width:' + (x(r.hi) - x(r.lo)).toFixed(2) + '%"></u>' : '';
      h += '<div class="zd-r' + (r.off ? ' off' : '') + '"' + (r.title ? ' title="' + esc2(r.title) + '"' : '') + '><div class="zd-lb">' + r.label + (r.chip || '') + '</div>' +
        '<div class="zd-v l' + (v < 0 ? ' on' : '') + '">' + (r.left == null ? '' : r.left) + '</div><div class="zd-tr" role="img" aria-label="' + esc2(r.aria || r.title || '') + '">' + bar + wh + '</div>' +
        '<div class="zd-v' + (v > 0 ? ' on' : '') + '">' + (r.right == null ? '' : r.right) + '</div><div class="zd-nt">' + (r.note || '') + '</div></div>';
    });
    el.innerHTML = h + '</div></div>';
  }
  function splitBar(el, o) {
    injectDiv();
    var parts = (o.parts || []).filter(function (p) { return p.n > 0; });
    el.innerHTML = '<div class="zd-sp" role="img" aria-label="' + esc2(o.aria || '') + '">' + parts.map(function (p) {
      return '<span class="' + (p.cls || '') + '" style="flex:' + p.n + ' 1 0;background:' + p.color + '" title="' + esc2(p.title || '') + '">' + esc2(p.label == null ? p.n : p.label) + '</span>';
    }).join('') + '</div>';
  }

  Z.chart = { scatter: scatter, heatmap: heatmap, dots: dots, bars: bars, diverging: diverging, splitBar: splitBar };
})();
