#!/usr/bin/env python3 -I
"""Live catalogue of the Postgres db `zoo` (schema live). Free/OSS only (needs psycopg: run with .venv/bin/python -I). Local only: binds 127.0.0.1.
   zoo/.venv/bin/python -I py/serve.py [port=8765]      ->  http://127.0.0.1:8765
 - every request reads the DB live (cached until registry.db changes)
 - new data arrives by: (a) any importer/loader writing registry.db, (b) dropping research JSON into data/oss_research/ (auto-loaded within seconds),
   (c) POST /api/ingest with a research JSON body (the 'Add data' button in the page)."""
import gzip, os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import os, sys, re, json, time, threading, subprocess, pgdb
from urllib.parse import urlparse, parse_qs
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE); DB = os.environ.get("ZOO_DB_URL") or pgdb.DSN; os.environ["ZOO_DB_URL"] = DB + ("&" if "?" in DB else "?") + "options=-csearch_path%3D" + (os.environ.get("ZOO_SCHEMA") or "live") + ",public"; RES = os.path.join(ROOT, "data", "oss_research"); WEB = os.path.join(ROOT, "web")
sys.path.insert(0, HERE); import export_api, changes_api, export_catalog, papers_api, ideas_api, results_api, graph_api, obs_api, sync_api, search_client, recipe_api, open_api, topics_api, datarank_api, effects_api, learn_api
_lock2 = threading.Lock(); _cache = {"key": None, "data": None}; _lock = threading.Lock(); _log = []; _bench_cache = {}
_kc = None
def dbkey():
    """Change token of the live schema (rows inserted/updated/deleted); replaces the registry.db mtime."""
    global _kc
    with _lock2:
        if _kc is None: _kc = pgdb.connect(autocommit=True, readonly=True)
        try: return (_kc.change_key(),)
        except Exception: _kc = None; raise
_rebuilding = threading.Event(); _built_at = [0.0]; _first = threading.Lock()
def _rebuild(k):
    try:
        cat, ds, ext = export_catalog.build(DB)
        with _lock: _cache.update(key=k, data=(cat, ds, ext)); _built_at[0] = time.time()
    finally: _rebuilding.clear()
def data():
    """Catalogue export. Writers change the DB every few seconds and a build takes 10 s to minutes, so after the first build the
    cached copy is served and a rebuild runs in the background (at most one at a time, at most once a minute)."""
    k = dbkey()
    if _cache["data"] is None:
        with _first:   # first build: one thread builds, the others wait for it
            if _cache["data"] is None: _rebuilding.set(); _rebuild(k)
    elif _cache["key"] != k and not _rebuilding.is_set() and time.time() - _built_at[0] > 60:
        _rebuilding.set(); threading.Thread(target=_rebuild, args=(k,), daemon=True).start()
    return _cache["data"]
def zoo_bin():
    """The Rust binary: $ZOO_BIN, else the cargo release build. The server never builds it: run `cargo build --release` first."""
    if os.environ.get("ZOO_BIN"): return os.environ["ZOO_BIN"]
    for d in (os.environ.get("CARGO_TARGET_DIR"), os.path.join(ROOT, "target"), os.path.join(ROOT, "..", ".cache", "target")):
        if d and os.path.exists(os.path.join(d, "release", "zoo")): return os.path.join(d, "release", "zoo")
    raise RuntimeError("zoo binary not found: set ZOO_BIN or run `cargo build --release`")
def fit_api(qs):
    """/api/fit?models=a,b&gpu=B200&gpus=&ctx=131072&batch=1[&quant=bf16|fp8|q4&kv=fp8]: the one serving calculation (zoo report fit)."""
    from urllib.parse import parse_qs
    q = {k: v[0] for k, v in parse_qs(qs).items()}
    if not q.get("models") or not q.get("gpu"): return 400, json.dumps({"error": "models and gpu are required"})
    args = [zoo_bin(), "report", "fit", "--model", q["models"], "--gpu", q["gpu"], "--ctx", str(int(q.get("ctx") or 131072)), "--batch", str(int(q.get("batch") or 1))]
    if q.get("gpus"): args += ["--gpus", str(int(q["gpus"]))]
    if q.get("quant"): args += ["--quant", q["quant"]]
    if q.get("kv"): args += ["--kv", q["kv"]]
    r = subprocess.run(args, capture_output=True, text=True, timeout=60)
    if r.returncode != 0: return 400, json.dumps({"error": (r.stderr.strip().splitlines() or ["zoo failed"])[-1]})
    return 200, r.stdout
def log(m): _log.append(time.strftime("%H:%M:%S ") + m); del _log[:-50]; print(m, flush=True)
def ingest(files):
    r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "load_oss.py"), DB] + files, capture_output=True, text=True, cwd=ROOT)
    r2 = subprocess.run([sys.executable, "-I", os.path.join(HERE, "regrade_oss.py"), DB], capture_output=True, text=True, cwd=ROOT)
    log("ingest %s -> %s %s" % ([os.path.basename(f) for f in files], (r.stdout.strip().splitlines() or [r.stderr.strip()[-200:]])[-1], r2.stdout.strip()))
    return r.returncode == 0
def watcher():
    seen = {}
    for f in os.listdir(RES):
        if f.endswith(".json"): seen[f] = os.stat(os.path.join(RES, f)).st_mtime_ns
    while True:
        time.sleep(5)
        new = []
        for f in sorted(os.listdir(RES)):
            if f.endswith(".json"):
                m = os.stat(os.path.join(RES, f)).st_mtime_ns
                if seen.get(f) != m: seen[f] = m; new.append(os.path.join(RES, f))
        if new:
            try: ingest(new)
            except Exception as e: log("ingest error %s" % e)
class H(BaseHTTPRequestHandler):
    def _send(self, code, body, ct="application/json"):
        b = body if isinstance(body, bytes) else body.encode()
        gz = len(b) > 20000 and "gzip" in (self.headers.get("Accept-Encoding") or "")   # catalogue JSON is 17 MB raw, ~2 MB gzipped
        if gz: b = gzip.compress(b, 1)
        self.send_response(code); self.send_header("Content-Type", ct); self.send_header("Content-Length", str(len(b))); self.send_header("Cache-Control", "no-store")
        if gz: self.send_header("Content-Encoding", "gzip"); self.send_header("Vary", "Accept-Encoding")
        self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        p = self.path.split("?")[0]
        try:
            if p in ("/", "/index.html"): return self._send(200, open(os.path.join(WEB, "index.html"), "rb").read(), "text/html; charset=utf-8")
            if not p.startswith("/api/"):  # static web files (js, css, svg), never outside web/
                f = os.path.realpath(os.path.join(WEB, p.lstrip("/")))
                ct = {".js": "text/javascript", ".html": "text/html", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".json": "application/json"}.get(os.path.splitext(f)[1])
                if ct and f.startswith(os.path.realpath(WEB) + os.sep) and os.path.isfile(f): return self._send(200, open(f, "rb").read(), ct + "; charset=utf-8")
            if p == "/api/export":  # CSV / JSON of a table view, every row with source_url (py/export_api.py): ?t=models|datasets|benchmarks|results|papers|ideas|idea-results&fmt=csv|json
                qs = {k: v[0] for k, v in parse_qs(urlparse(self.path).query).items()}
                try: body, ct, fn = export_api.export(ROOT, DB, qs.get("t", ""), qs.get("fmt", "csv"), dict(qs, _key=dbkey()))
                except KeyError: return self._send(400, '{"error":"unknown table"}')
                b = body.encode(); self.send_response(200); self.send_header("Content-Type", ct); self.send_header("Content-Disposition", 'attachment; filename="%s"' % fn); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b); return
            if p == "/api/bibtex":  # BibTeX of one or many papers: ?id=<arxiv>[,<arxiv>...]
                ids = [x for x in (parse_qs(urlparse(self.path).query).get("id") or [""])[0].split(",") if x]
                b = export_api.bibtex(DB, ids).encode(); self.send_response(200); self.send_header("Content-Type", "application/x-bibtex; charset=utf-8"); self.send_header("Content-Disposition", 'attachment; filename="%s.bib"' % (ids[0] if len(ids) == 1 else "zoo-papers")); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b); return
            if p == "/api/changes":  # what changed between builds (py/changes_api.py): ?days=7&kind=&change=&q=
                qs = {k: v[0] for k, v in parse_qs(urlparse(self.path).query).items()}
                return self._send(200, json.dumps(changes_api.feed(os.environ["ZOO_DB_URL"].split("?")[0], qs.get("days", 7), qs.get("kind", ""), qs.get("q", ""), qs.get("change", "")), separators=(",", ":")))
            if p == "/api/version": return self._send(200, json.dumps({"v": list(dbkey()), "log": _log[-5:]}))
            if p == "/api/catalog": return self._send(200, json.dumps(data()[0], separators=(",", ":")))
            if p == "/api/datasets": return self._send(200, json.dumps(data()[1], separators=(",", ":")))
            if p == "/api/external": return self._send(200, json.dumps(data()[2], separators=(",", ":")))
            if p == "/api/hardware":
                c = pgdb.connect("file:%s?mode=ro" % DB, uri=True); c.row_factory = pgdb.Row
                return self._send(200, json.dumps([dict(r) for r in c.execute("select * from hardware order by memory_gb, name")], separators=(",", ":")))
            if p == "/api/compare":  # head-to-head: the Rust rule (docs/rules/compare.md), shelled out until serve is ported
                q = parse_qs(urlparse(self.path).query); a, b = (q.get("a") or [""])[0], (q.get("b") or [""])[0]
                if not a or not b: return self._send(400, '{"error":"need a and b (model slugs)"}')
                cmd = [zoo_bin(), "report", "compare", a, b, "--json"] + (["--include-self-reported"] if (q.get("self") or ["0"])[0] == "1" else [])
                r = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT)
                return self._send(200, r.stdout) if r.returncode == 0 else self._send(500, json.dumps({"error": r.stderr.strip()[-300:]}))
            if p in ("/api/report/data-setups", "/api/report/data-gaps"):  # ablation setups / never-compared gaps: zoo report data --setups|--gaps --json
                r = subprocess.run([zoo_bin(), "report", "data", "--setups" if p.endswith("setups") else "--gaps", "--json"], capture_output=True, text=True, cwd=ROOT, timeout=120)
                return self._send(200, r.stdout) if r.returncode == 0 else self._send(500, json.dumps({"error": (r.stderr.strip().splitlines() or ["zoo failed"])[-1]}))
            if p in ("/api/report/data", "/api/dataset-compare"):  # dataset ranking / N-way dataset comparison: zoo report data --json / --compare
                q = parse_qs(urlparse(self.path).query); cmd = [zoo_bin(), "report", "data", "--json"]
                if p == "/api/dataset-compare":
                    ids = (q.get("ids") or [""])[0]
                    if not ids: return self._send(400, '{"error":"need ids (comma-separated dataset ids, or l:<label>)"}')
                    cmd += ["--compare", ids]
                r = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT, timeout=120)
                return self._send(200, r.stdout) if r.returncode == 0 else self._send(400, json.dumps({"error": (r.stderr.strip().splitlines() or ["zoo failed"])[-1]}))
            if p == "/api/report/bench":  # quality card per benchmark: zoo report bench --json, cached until the DB changes
                k = dbkey()
                with _lock:
                    hit = _bench_cache.get("key") == k and _bench_cache.get("body")
                if not hit:
                    r = subprocess.run([zoo_bin(), "report", "bench", "--json", "--min-models", "1"], capture_output=True, text=True, cwd=ROOT, timeout=120)
                    if r.returncode != 0: return self._send(500, json.dumps({"error": (r.stderr.strip().splitlines() or ["zoo failed"])[-1]}))
                    hit = r.stdout
                    with _lock: _bench_cache.update(key=k, body=hit)
                return self._send(200, hit)
            if p == "/api/spec-fields":  # the spec catalogue: seeds/spec_fields.csv + spec_groups.csv (what Z.keyLabel and the sheet read)
                import csv
                rd = lambda n: list(csv.DictReader(open(os.path.join(ROOT, "seeds", n), newline="", encoding="utf-8")))
                return self._send(200, json.dumps({"groups": rd("spec_groups.csv"), "fields": rd("spec_fields.csv")}, separators=(",", ":")))
            if p == "/api/specs":  # spec sheet of one model with provenance: zoo report specs --model <slug>
                slug = (parse_qs(urlparse(self.path).query).get("model") or [""])[0]
                if not slug: return self._send(400, '{"error":"need model (slug)"}')
                r = subprocess.run([zoo_bin(), "report", "specs", "--model", slug], capture_output=True, text=True, cwd=ROOT, timeout=60)
                return self._send(200, r.stdout) if r.returncode == 0 else self._send(404, json.dumps({"error": (r.stderr.strip().splitlines() or ["zoo failed"])[-1]}))
            if p == "/api/spec-coverage":  # coverage of the spec catalogue over all models: zoo report specs --coverage --json, cached until the DB changes
                k = dbkey()
                with _lock:
                    hit = _bench_cache.get("speckey") == k and _bench_cache.get("specbody")
                if not hit:
                    r = subprocess.run([zoo_bin(), "report", "specs", "--coverage", "--json"], capture_output=True, text=True, cwd=ROOT, timeout=120)
                    if r.returncode != 0: return self._send(500, json.dumps({"error": (r.stderr.strip().splitlines() or ["zoo failed"])[-1]}))
                    hit = r.stdout
                    with _lock: _bench_cache.update(speckey=k, specbody=hit)
                return self._send(200, hit)
            if p == "/api/fit":
                code, body = fit_api(self.path.partition("?")[2]); return self._send(code, body)
            if p == "/api/concepts":  # seeds/arch_concepts.csv: feature pages (#/feature/<facet>/<value>); the Rust serve must port this
                import csv
                with open(os.path.join(ROOT, "seeds", "arch_concepts.csv"), newline="", encoding="utf-8") as fh: return self._send(200, json.dumps(list(csv.DictReader(fh)), separators=(",", ":")))
            if p == "/api/languages": return self._send(200, json.dumps(export_catalog.build_lang(DB), separators=(",", ":")))  # per language: models claiming / trained / measured, scores; the Rust serve must port it
            if p == "/api/papers":  # one server-side ranked page of papers (py/papers_api.py list_page): ?k=&w=&sort=&have=&ax=&n=; the Rust serve must port it
                qs = parse_qs(urlparse(self.path).query); g = lambda x, d="": (qs.get(x) or [d])[0]
                return self._send(200, papers_api.list_page(DB, ROOT, dbkey(), g("k"), g("w", "24"), g("sort", "now"), g("have"), g("ax"), g("n", "100")))
            if p == "/api/paper-search":  # paper search: meaning (py/search_worker.py, bge-small vectors + cached query expansion) fused with words (papers_fts); ?mode=word forces words only; falls back to words when the index is absent; the Rust serve must port it
                qs = parse_qs(urlparse(self.path).query)
                return self._send(200, json.dumps(papers_api.search(DB, ROOT, (qs.get("q") or [""])[0], sem=search_client.sem, mode=(qs.get("mode") or ["hybrid"])[0]), separators=(",", ":")))
            if p == "/api/paper-library":  # what is downloaded / parsed / labelled + parse quality, read from library/ (not cached: 0.2 s)
                have, q = papers_api.library_state(ROOT)
                db = papers_api._db(DB)
                q["chunks_in_db"] = db.execute("select count(distinct paper_id) from paper_chunks").fetchone()[0]
                return self._send(200, json.dumps({"have": have, "quality": q}, separators=(",", ":")))
            if p == "/api/paper-labels":  # paragraph labels (pilot) for the reading view #/read/<arxiv>
                qs = parse_qs(urlparse(self.path).query)
                body = papers_api.labels(ROOT, (qs.get("id") or [""])[0], (qs.get("v") or [""])[0])
                return self._send(200, body) if body else self._send(404, '{"error":"no paragraph labels for this paper yet"}')
            if p in ("/api/paper", "/api/paper-pdf"):  # one paper (refs, cited by, links) / its library PDF
                ax = (parse_qs(urlparse(self.path).query).get("id") or [""])[0]
                if p == "/api/paper":
                    one = papers_api.build_one(DB, ax)
                    return self._send(200, json.dumps(one, separators=(",", ":"))) if one else self._send(404, '{"error":"paper not found"}')
                f = papers_api.pdf_path(ROOT, ax)
                return self._send(200, open(f, "rb").read(), "application/pdf") if f else self._send(404, '{"error":"no PDF in the library"}')
            if p == "/api/stage":  # metrics of one pipeline stage (#/stage/<id>): py/pipeline_stages.py METRICS, values from py/stage_metrics.py
                import stage_metrics, pipeline_stages
                sid = (parse_qs(urlparse(self.path).query).get("id") or [""])[0]; st = pipeline_stages.STAGES_BY_ID.get(sid)
                if not st: return self._send(404, '{"error":"no such stage"}')
                o = stage_metrics.compute(ROOT, sid); o.update(name=st["name"], what=st["what"], looks=pipeline_stages.LOOKS.get(sid, ""), tool=st["tool"])
                return self._send(200, json.dumps(o, separators=(",", ":"), default=str))
            if p == "/api/new":  # what's new: this week's papers ranked without citations (py/new_feed.py; reports/new_feed.json, built by scripts/daily_new.sh)
                import new_feed
                return self._send(200, json.dumps(new_feed.load(ROOT), separators=(",", ":")))
            if p == "/api/sync": return self._send(200, json.dumps(sync_api.summary(), separators=(",", ":")))   # sync page: sources, tick, coverage bars (py/sync_api.py)
            if p == "/api/obs": return self._send(200, json.dumps(obs_api.summary(ROOT, DB), separators=(",", ":")))  # pipeline observability (py/obs.py, data/obs.db)
            if p == "/api/obs/run":
                one = obs_api.one_run(ROOT, int((qs.get("id") or ["0"])[0] or 0)); return self._send(200 if one else 404, json.dumps(one or {"error": "no such run"}))
            if p == "/api/ideas":  # ranked page of research ideas (py/ideas_api.py list_page): ?q=&status=&sort=&contested=1&basis=&n=; cached by input mtimes; the Rust serve must port it
                qs = parse_qs(urlparse(self.path).query); g = lambda x, d="": (qs.get(x) or [d])[0]
                return self._send(200, json.dumps(ideas_api.list_page(ROOT, DB, g("q"), g("status"), g("sort", "importance"), g("contested") == "1", g("basis"), g("n", "150")), separators=(",", ":")))
            if p == "/api/idea":  # one idea in full (claims, quotes, papers); ?slug=
                r = ideas_api.detail(ROOT, DB, (parse_qs(urlparse(self.path).query).get("slug") or [""])[0])
                return self._send(200, json.dumps(r, separators=(",", ":"))) if r else self._send(404, '{"error":"no such idea"}')
            if p == "/api/graph":  # idea graph (py/graph_api.py): overview, or ?slug= one idea's papers + their models/datasets/benchmarks; the Rust serve must port it
                qs = parse_qs(urlparse(self.path).query); sl = (qs.get("slug") or [""])[0]
                r = graph_api.neighbours(ROOT, DB, sl) if sl else graph_api.overview(ROOT, DB, (qs.get("n") or ["2000"])[0])
                return self._send(200, json.dumps(r, separators=(",", ":"))) if r else self._send(404, '{"error":"no such idea"}')
            if p == "/api/idea-results":  # structured results (numbers) of one idea (py/results_api.py); ?slug=
                return self._send(200, json.dumps(results_api.for_idea(ROOT, DB, (parse_qs(urlparse(self.path).query).get("slug") or [""])[0]), separators=(",", ":")))
            if p == "/api/effects":  # "does it work?" ledger: changes/ideas ranked by measured evidence from ablation tables, conflicts flagged (py/effects_api.py)
                return self._send(200, json.dumps(effects_api.concepts(ROOT, DB), separators=(",", ":")))
            if p == "/api/effect":  # every result of one concept (registry idea slug or c:<name>); ?key=
                return self._send(200, json.dumps(effects_api.one(ROOT, DB, (parse_qs(urlparse(self.path).query).get("key") or [""])[0]), separators=(",", ":")))
            if p == "/api/idea-evidence":  # per idea: results count, median gain, % better (py/results_api.py)
                return self._send(200, json.dumps(results_api.all_summary(ROOT, DB), separators=(",", ":")))
            if p == "/api/paper-ideas":  # ideas and claims one paper contributes (from its paragraph labels); ?id=<arxiv>
                return self._send(200, json.dumps(ideas_api.paper_ideas(ROOT, DB, (parse_qs(urlparse(self.path).query).get("id") or [""])[0]), separators=(",", ":")))
            if p == "/api/datarank":  # dataset ranking at equal compute (#/datarank): DataDecide scales x seeds, decision accuracy, cross-source agreement, mix picker (py/datarank_api.py)
                return self._send(200, json.dumps(datarank_api.cached(DB, ROOT), separators=(",", ":"), default=str))
            if p == "/api/recipe":  # recipe compare (#/recipe): ?models=a,b (slugs; default smollm3-3b,olmo-3-1025-7b) -> stages, mixes, dedup/filter steps per model (py/recipe_api.py)
                ms = ((parse_qs(urlparse(self.path).query).get("models") or [""])[0] or "smollm3-3b,olmo-3-1025-7b").split(",")[:4]
                return self._send(200, json.dumps({"models": recipe_api.build(DB, ROOT, ms), "candidates": recipe_api.candidates(DB, ROOT)}, separators=(",", ":"), default=str))
            if p in ("/api/overlap", "/api/contam", "/api/repeat"):  # corpus overlap / ancestry, contamination evidence, data-repetition evidence (py/overlap_api.py)
                import overlap_api; qs = parse_qs(urlparse(self.path).query); g = lambda x, d="": (qs.get(x) or [d])[0]
                if p == "/api/repeat": r = overlap_api.repeat()
                elif p == "/api/overlap": r = overlap_api.pair(g("a"), g("b")) if g("view") == "pair" else overlap_api.dataset(g("id")) if g("view") == "ds" else overlap_api.corpora()
                elif g("bench"): r = overlap_api.contam_bench(g("bench"))
                elif g("model"): r = overlap_api.contam_model(g("model"))
                elif g("id"): r = overlap_api.contam_one(g("id"))
                else: r = overlap_api.contam_all()
                return self._send(200, json.dumps(r, separators=(",", ":"), default=str)) if r is not None else self._send(404, '{"error":"not found"}')
            if p in ("/api/recipe-card", "/api/recipe-cards"):  # recipe card per reference model (#/recipe-card/<slug>): ?slug= -> py/recipe_card_api.py; /api/recipe-cards = the model list
                import recipe_card_api; sl = (parse_qs(urlparse(self.path).query).get("slug") or [""])[0]
                r = recipe_card_api.reference_models(DB, ROOT) if p == "/api/recipe-cards" else recipe_card_api.card(DB, ROOT, sl)
                return self._send(200 if not (isinstance(r, dict) and r.get("error")) else 404, json.dumps(r, separators=(",", ":"), default=str))
            if p in ("/api/lineage", "/api/mix", "/api/mixes", "/api/steps", "/api/step"):  # lineage DAGs, data-mix composition, pipeline-step pages (py/lineage_api.py)
                import lineage_api; qs = parse_qs(urlparse(self.path).query); g = lambda x, d="": (qs.get(x) or [d])[0]
                if p == "/api/lineage": r = lineage_api.lineage_all(g("kind"), g("comps") == "1") if g("all") == "1" else lineage_api.lineage(g("kind"), g("id"), int(g("depth", "4")), g("comps", "1") != "0")
                elif p == "/api/mix": r = lineage_api.mix(g("id"))
                elif p == "/api/mixes": r = lineage_api.mixes()
                elif p == "/api/steps": r = lineage_api.steps()
                else: r = lineage_api.step(g("type"))
                return self._send(200, json.dumps(r, separators=(",", ":"), default=str)) if r is not None else self._send(404, '{"error":"not found"}')
            if p in ("/api/dcard", "/api/dcindex", "/api/mixtrends"):  # dataset nutrition label, true-OSS audit index, mix trends (py/datacard_api.py)
                import datacard_api; qs = parse_qs(urlparse(self.path).query); g = lambda x, d="": (qs.get(x) or [d])[0]
                r = datacard_api.cards(g("ids") or g("id")) if p == "/api/dcard" else (datacard_api.index() if p == "/api/dcindex" else datacard_api.trends())
                return self._send(200, json.dumps(r, separators=(",", ":"), default=str))
            if p == "/api/idea-queue":  # duplicate-review queue, gold set first
                return self._send(200, json.dumps(ideas_api.queue(ROOT, DB), separators=(",", ":")))
            if p == "/api/dm":  # data-mixing methods, synthetic ledger, reproducibility score (#/mixing, #/synthetic, dataset pages): py/datamethods_api.py
                import datamethods_api; return self._send(200, json.dumps(datamethods_api.build(pgdb.connect("file:%s?mode=ro" % DB, uri=True)), separators=(",", ":"), default=str))
            if p == "/api/open": return self._send(200, open_api.open_cached(ROOT, DB, dbkey()))  # open questions (#/open): ideas x adoption x evidence, untested pairs, divergent benchmarks (py/open_api.py); the Rust serve must port it
            if p == "/api/study":  # Opus study guide for one paper (data/study/<arxiv>.md), shown on #/learn cards
                ax = (parse_qs(urlparse(self.path).query).get("id") or [""])[0]
                f = os.path.join(ROOT, "data", "study", ax + ".md") if re.fullmatch(r"\d{4}\.\d{4,5}", ax or "") else None
                if not f or not os.path.isfile(f): return self._send(404, '{"error":"no study guide"}')
                return self._send(200, json.dumps({"ax": ax, "md": open(f).read()}))
            if p == "/api/learn-next":  # one-paper learning card (#/learn, #/learn/<arxiv>): why next, key ideas, questions, what it changed, 2 options to read next (py/learn_api.py); ?id=<arxiv>
                papers_api.list_page(DB, ROOT, dbkey()); return self._send(200, json.dumps(learn_api.card(ROOT, DB, dbkey(), (parse_qs(urlparse(self.path).query).get("id") or [None])[0]), separators=(",", ":")))
            if p == "/api/learn":  # reading path (#/learn): next unread significant papers, prerequisites first; read status in seeds/paper_read.csv
                if "read=1" in self.path: return self._send(200, json.dumps({"read_list": sorted(open_api.read_set(ROOT))}))
                papers_api.list_page(DB, ROOT, dbkey()); return self._send(200, json.dumps(open_api.learn(ROOT, DB, dbkey()), separators=(",", ":")))
            if p == "/api/topics": return self._send(200, json.dumps(topics_api.index(ROOT), separators=(",", ":")))  # saved topics (#/topics): py/topics_api.py; the Rust serve must port it
            if p == "/api/topic":  # one topic's papers with why-chips and read status (#/topic/<slug>); ?slug=
                r = topics_api.build(ROOT, DB, (parse_qs(urlparse(self.path).query).get("slug") or [""])[0], sem=search_client.sem)
                return self._send(200 if r else 404, json.dumps(r or {"error": "no such topic"}, separators=(",", ":")))
            if p == "/api/divergence": return self._send(200, json.dumps(export_catalog.build_div(DB), separators=(",", ":")))
        except Exception as e: return self._send(500, json.dumps({"error": str(e)}))
        self._send(404, '{"error":"not found"}')
    def do_POST(self):
        if self.path == "/api/idea-decision":  # {a, b, decision: same|child_of|different} -> seeds/idea_decisions.csv
            try:
                j = json.loads(self.rfile.read(min(int(self.headers.get("Content-Length", 0)), 10_000)))
                ok, err = ideas_api.save_decision(ROOT, j.get("a"), j.get("b"), j.get("decision"))
                return self._send(200 if ok else 400, json.dumps({"ok": ok, "error": err}))
            except Exception as e: return self._send(400, json.dumps({"error": str(e)}))
        if self.path in ("/api/topic", "/api/topic-delete"):  # {slug, name, focus?, queries?, seeds?, include?, exclude?} -> seeds/topics.csv
            try:
                j = json.loads(self.rfile.read(min(int(self.headers.get("Content-Length", 0)), 50_000)))
                ok, err = topics_api.save(ROOT, j) if self.path == "/api/topic" else topics_api.delete(ROOT, j.get("slug"))
                return self._send(200 if ok else 400, json.dumps({"ok": ok, "error": err}))
            except Exception as e: return self._send(400, json.dumps({"error": str(e)}))
        if self.path == "/api/paper-read":  # {id: arxiv, read: bool} -> seeds/paper_read.csv
            try:
                j = json.loads(self.rfile.read(min(int(self.headers.get("Content-Length", 0)), 10_000)))
                ok, err = open_api.set_read(ROOT, j.get("id"), j.get("read", True) is not False)
                return self._send(200 if ok else 400, json.dumps({"ok": ok, "error": err}))
            except Exception as e: return self._send(400, json.dumps({"error": str(e)}))
        if self.path != "/api/ingest": return self._send(404, '{"error":"not found"}')
        n = int(self.headers.get("Content-Length", 0))
        if n <= 0 or n > 20_000_000: return self._send(400, '{"error":"bad size"}')
        try:
            j = json.loads(self.rfile.read(n))
            if not ("families" in j or "models" in j): raise ValueError("expected a research JSON with 'family'+'models' or 'families'")
            fn = os.path.join(RES, "ingest_%d.json" % time.time()); json.dump(j, open(fn, "w"))
            ok = ingest([fn]); self._send(200 if ok else 500, json.dumps({"ok": ok, "file": os.path.basename(fn), "log": _log[-1]}))
        except Exception as e: self._send(400, json.dumps({"error": str(e)}))
    def log_message(self, *a): pass
if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8765
    threading.Thread(target=watcher, daemon=True).start()
    def _warm():  # fill the papers / ideas caches so the first page load is fast
        try: papers_api.library_state(ROOT); papers_api.list_page(DB, ROOT, dbkey()); ideas_api.build_index(ROOT, DB)
        except Exception as e: log("warm failed: %s" % e)
    threading.Thread(target=_warm, daemon=True).start()
    log("catalogue on http://127.0.0.1:%d  (db %s)" % (port, DB)); ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
