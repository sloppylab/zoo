# web: the zoo catalogue UI

No framework, no build step, no npm. Plain ES2020 in classic `<script>` files that share one global `Z`. The files are served
as they are by the server (`py/serve.py` now, `zoo serve` later, which embeds them), and by the static site (`zoo export`).

## Files
```
web/index.html          shell only: header, nav, <main id="app">, <script> tags in the order below
web/style.css           all CSS; design tokens as CSS variables, light and dark (prefers-color-scheme)
web/js/core.js          the Z namespace (contract below). Loaded first
web/js/charts.js        Z.chart.*: hand-written SVG charts (no chart library)
web/js/views/<name>.js  one view per file; each calls Z.view(...) once at load
```
**One owner per file.** A view file never edits another view's file, `core.js` or `charts.js`. If you need a helper there,
write it locally in your view and say so in your report, and the caller moves it.

## Routing: all state lives in the URL hash
`#/<view>/<arg>?k=v&k2=v2`. Back and forward work, and every screen is a shareable link.

| Hash | View file | What |
|---|---|---|
| `#/models?q=&sort=&f.<facet>=` | `models.js` | model table (default view) |
| `#/model/<slug>/<tab>` | `model.js` | model page; tabs ov, arch, bench, data, cost, open, lineage |
| `#/datasets`, `#/dataset/<id>` | `datasets.js` | |
| `#/coverage` | `coverage.js` | |
| `#/divergence` | `divergence.js` | |
| `#/oss` | `oss.js` | what "true OSS" means |
| `#/compare/<slug>,<slug>,...` | `compare.js` | side-by-side comparison of 2 to 6 models |
| `#/frontier?bench=&x=params\|active&max=` | `frontier.js` | score vs size, Pareto line |
| `#/bench/<name>`, `#/benches` | `bench.js` | benchmark page; benchmark x benchmark correlation |
| `#/langs`, `#/lang/<code>`, `#/model/<slug>/lang` | `langs.js` | languages: claimed / trained on / measured, kept apart; also the `f.lang=<code>[:claimed\|trained\|measured]` filter |
| `#/gpu?hw=&quant=&ctx=` | `gpu.js` | what fits on which GPU and how fast |
Old hashes from the single-file page (`#<slug>` etc.) redirect to the new ones in `core.js`.

## The Z contract (core.js)
```js
Z.view(name, { title, nav: true|false, render(el, arg, params) })  // register a view; render fills el (may be async)
Z.go(view, arg, params)            // navigate (sets the hash); Z.link(view, arg, params) -> "#/..." string
Z.params()                          // current {view, arg, params}
Z.setParams(patch)                  // merge into the current hash params without adding a history entry
Z.data.catalog()  -> Promise<{models, families, components, counts, ext}>   // fetched once, cached
Z.data.datasets() -> Promise<...>   Z.data.divergence() -> Promise<...>     Z.data.external() -> Promise<...>
Z.data.model(slug) -> Promise<model|undefined>   Z.data.hardware() -> Promise<[{name, memory_gb, mem_bandwidth_tbs, bf16_tflops, fp8_tflops, fp4_tflops, tdp_watts}]>
Z.esc(s)                            // HTML-escape
Z.fmt.num(x, digits) Z.fmt.params(n) /* 1.2B */ Z.fmt.tokens(n) /* 15T */ Z.fmt.pct(x) Z.fmt.date(s) Z.fmt.ago(s)
Z.prov(ev)                          // html: score with provenance tooltip (source, url, kind, tier, date, harness, shots)
Z.pick                              // compare tray: Z.pick.add(slug) .remove(slug) .has(slug) .list(); persisted in localStorage
Z.h(tag, attrs, ...children)        // tiny DOM builder (optional; string HTML with Z.esc is fine too)
```
An eval record in `catalog.models[].evals[]` looks like
`{bench, cat, subset, metric, v, raw, eff, harness, tier, url, src, kind, shot, mir}`.
Results are comparable only when `eff`, `harness` and `shot` match. Use `Z.comparable(a, b)` for that test.

## Charts (charts.js)
```js
Z.chart.scatter(el, { points: [{x, y, label, title, color, href, r}]  /* label = direct label, title = tooltip (defaults to label) */, xLog, yLog, xLabel, yLabel, frontier: true, baseline: y })
Z.chart.heatmap(el, { rows: [...], cols: [...], value(r, c) -> -1..1|null, href(r, c) })
Z.chart.dots(el, { rows: [{label, points: [{x, color, title}]}], xLabel })
Z.chart.bars(el, { rows: [{label, parts: [{v, color, title}]}], stacked: true, xLabel })
```
Every chart has a hover tooltip, clickable marks (`href`), axis labels, and works in light and dark.
Colours come from CSS variables (`--c1`..`--c8`, plus `--open`, `--weights`, `--closed` for openness).

## Checking your work
`scripts/web-check.sh [hash ...]` loads each hash in headless Chrome against the dev server, saves a screenshot to
`$TMPDIR/web-check/` and prints any console error. It must print no errors for your view before you report "done". Look at your screenshots.
Dev server: `ZOO_DB=<path to registry.db> python3 -I py/serve.py 8766` (this worktree's web/ files, the main checkout's DB).
