#!/usr/bin/env python3 -I
"""Every connector that pulls data from outside, its cadence, and the runner that schedules them (docs/SOURCES.md is generated from SOURCES).

  .venv/bin/python -I py/sources.py run hourly|daily|weekly|all [--only id,id] [--force-heavy] [--dry-run]
  .venv/bin/python -I py/sources.py status        terminal table: age vs cadence, last rows
  .venv/bin/python -I py/sources.py doc           rewrite docs/SOURCES.md

Per-source isolation: each source is its own subprocess and its own obs run (step `import`, item = source id, batch = cadence, metrics
rows_added / rows_changed / rows_deleted from Postgres table stats of schema `live`, duration_s, attempts). One failure never stops the others;
the exit code is 1 when any failed. Download cap: each source is aborted above ZOO_SOURCE_MAX_MB (default 500; per source `cap_mb`); bytes are the default interface's rx delta during the run (upper bound), metric bytes_down.
Network guard: heavy sources are skipped on a metered link (cellular or an iPhone hotspot: default gateway
172.20.10.x, interface pdp_ip*), offline skips every network source, an undetectable link runs heavy ones only before 7:00. Override: ZOO_METERED=1|0.
Sources run elsewhere (own=...) are listed so their freshness shows, but the runner does not start them."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, re, subprocess, time, glob, pgdb, obs

HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
CADENCE_H = {"hourly": 1, "daily": 24, "weekly": 168}
PY = ".venv/bin/python -I"
DB = "registry.db"   # argument kept by the legacy importers; ignored (Postgres)


def S(id, name, pulls, cadence, cmd, heavy=False, net=True, own=None, step="import", item=None, cap_mb=None):
    return dict(id=id, name=name, pulls=pulls, cadence=cadence, cmd=cmd, heavy=heavy, net=net, own=own, step=step, item=item or id, cap_mb=cap_mb)


SOURCES = [
    # ---- hourly
    S("openrouter-live", "OpenRouter live stats", "per-model metadata, prices and per-provider throughput, latency, uptime, quantization (append-only time series)", "hourly",
      f"{PY} py/import_openrouter_live.py {DB}"),
    # ---- daily: models and prices
    S("openrouter-models", "OpenRouter API-only models", "closed / API-only models of the vendors in seeds/api_vendors.csv, registered as models", "daily", "$ZOO add --api"),
    # ---- daily: leaderboards and boards
    S("benchmarks", "Epoch, LMArena, HF, OpenRouter benchmark results", "Epoch AI, LMArena, HF eval results and OpenRouter offerings into eval_results", "daily",
      f"{PY} py/import_benchmarks.py {DB} --full", heavy=True),
    S("artificialanalysis", "Artificial Analysis", "artificialanalysis.ai model leaderboard (indices, speed, price)", "daily", f"{PY} py/import_aa.py {DB}"),
    S("llmstats", "llm-stats.com", "vendor-reported benchmark scores per model (aggregator)", "daily", f"{PY} py/import_llmstats.py {DB}"),
    S("terminal-bench", "Terminal-Bench", "tbench.ai leaderboard", "daily", f"{PY} py/import_tbench.py {DB}"),
    S("swe-boards", "SWE-bench, SWE-rebench, SWE-bench Pro, Aider, LiveCodeBench", "software-engineering leaderboards", "daily", f"{PY} py/import_swe.py {DB}"),
    S("more-boards", "ARC Prize, MathArena, Scale", "further independent leaderboards", "daily", f"{PY} py/import_more.py {DB}"),
    S("boards", "Vals, LiveBench, Scale", "leaderboards that expose data in the page or CSV", "daily", f"{PY} py/import_boards.py {DB}"),
    S("openllm", "Open LLM Leaderboard", "HF open-llm-leaderboard v2 and v1 (lm-eval-harness)", "daily", f"{PY} py/import_openllm.py {DB}", heavy=True),
    S("helm", "Stanford HELM", "crfm-helm-public GCS releases (lite, classic, mmlu, capabilities, safety)", "daily", f"{PY} py/import_helm.py {DB}", heavy=True),
    S("evalplus", "EvalPlus", "HumanEval(+), MBPP(+) pass@1 from evalplus.github.io/results.json", "daily", f"{PY} py/import_evalplus.py {DB}"),
    # ---- daily: derived from data already stored (no network)
    S("model-card-readme", "Model card README tables", "benchmark tables in each open model's own README (raw_imports) into eval_results", "daily", f"{PY} py/import_readme.py {DB}", net=False),
    S("model-card-tables", "Model card generic tables", "benchmark-per-row tables in open models' READMEs into eval_results", "daily", f"{PY} py/import_card_tables.py {DB}", net=False),
    # ---- daily: HF metadata of models (small JSON)
    S("model-specs", "HF config.json specs", "hidden size, layers, params of open models lacking them (config.json + safetensors total) into model_params", "daily",
      f"{PY} py/import_model_specs.py fetch && {PY} py/import_model_specs.py apply"),
    S("hf-models-refresh", "HF model repos (stats)", "downloads, likes, last-modified, gated of EVERY registered open repo each run (150-byte expand= requests, 8 in parallel)", "hourly",
      f"{PY} py/import_hf_models.py refresh", cap_mb=2000),   # cap: rx_bytes counts the whole Mac, so a light job needs headroom
    S("hf-models-discover", "HF new model repos", "repos created in the last 14 days by orgs already in the registry, into seeds/models/hf_candidates.txt (not auto-added)", "daily",
      f"{PY} py/import_hf_models.py discover", cap_mb=2000),
    S("card-datasets", "HF card datasets links", "datasets: list of each open model's card metadata into model_datasets", "daily",
      f"{PY} py/import_card_datasets.py fetch && {PY} py/import_card_datasets.py apply"),
    S("knowledge-cutoff", "Knowledge cutoffs", "provider-stated cutoffs: OpenRouter knowledge_cutoff, Anthropic models page", "daily",
      f"{PY} py/import_knowledge_cutoff.py fetch && {PY} py/import_knowledge_cutoff.py apply"),
    # ---- daily: papers
    S("hf-daily-papers", "HF daily papers", "huggingface.co/api/daily_papers: papers and upvotes, one request per day", "daily", None, own="scripts/daily_new.sh", step="ingest", item="hf-daily"),
    S("arxiv-new", "arXiv AI listing", "arXiv API: new cs.* / stat.ML submissions (the API lags ~2 days, window re-asked)", "daily", None, own="scripts/daily_new.sh", step="ingest", item="arxiv-new"),
    S("paper-metadata", "Paper metadata fetch", "arXiv Atom, HF paper and HF repos metadata of up to 300 papers into library/ (no bodies)", "daily", "$ZOO paper fetch --limit 300"),
    # ---- weekly
    S("openalex-counts", "OpenAlex citation counts", "citations, FWCI, percentile, per year of papers with an arXiv id (100 per request, asked <7 days ago skipped)", "weekly",
      "$ZOO paper counts --limit 3000"),
    S("openalex-refs", "OpenAlex references/citations", "references and citations of linked papers (computer science only)", "weekly", "$ZOO paper discover --source openalex-refs --limit 200"),
    S("hf-cards-papers", "arXiv ids in HF text", "arXiv ids found in model and dataset text already in the DB (no network)", "weekly", "$ZOO paper discover --source hf-cards", net=False),
    S("kaggle-arxiv", "Kaggle arXiv dump (local zip)", "cs.* and stat.ML metadata from library/_discovery/kaggle-arxiv/*.zip; the zip itself is downloaded by hand", "weekly",
      "ls library/_discovery/kaggle-arxiv/*.zip >/dev/null 2>&1 && $ZOO paper discover --source kaggle-arxiv || echo 'no zip: skipped'", heavy=True, net=False),
    S("hf-datasets", "HF dataset cards", "huggingface.co/api/datasets/<id>?full=true: license, languages, size, tasks, tags, papers, relations per registry dataset", "weekly",
      f"{PY} py/import_hf_datasets.py {DB} --refresh", heavy=True, cap_mb=2000),
    S("hf-meta", "HF dataset discovery and metadata", "orgs, licenses, papers, datasets and benchmark-to-dataset links from the HF dataset API", "weekly", f"{PY} py/import_meta.py {DB}", heavy=True, cap_mb=2000),
    S("bench-meta", "HF benchmark cards", "datasets tagged `benchmark`: license, languages, modalities, size, links", "weekly", f"{PY} py/import_bench_meta.py {DB}", heavy=True),
    S("bench-catalog", "Benchmark catalogue discovery", "all public benchmarks from harness indexes (lm-eval, OpenCompass, HELM, inspect_evals, HF)", "weekly", f"{PY} py/import_bench_catalog.py {DB}", heavy=True),
    S("data-provenance", "Data Provenance Initiative", "git pull of Data-Provenance-Collection, then lineage, licences, languages of datasets", "weekly",
      f"git -C data/data_provenance pull -q --ff-only; {PY} py/import_data_provenance.py {DB}"),
]
BY_ID = {s["id"]: s for s in SOURCES}
NOT_SCHEDULED = [   # importers that read seeds / checked-in files only (run by build.sh / update.sh derive steps), or take an argument by hand
    ("import_catalogs.py", "data/catalogs/*.json (opening-up-chatgpt, osai-index)"), ("import_papers.py", "data/research/paper_tables"),
    ("import_dataset_composition.py", "seeds + parsed papers"), ("import_dataset_quality.py", "data/research/dataset_quality"), ("import_languages.py", "seeds + DB (update.sh)"),
    ("import_hf.py", "one HF repo by hand"), ("import_tensors.py", "one repo's safetensors header by hand"), ("import_bench_harness.py", "unpacked harness repos by hand"),
]


# ---------------------------------------------------------------- network guard
def link():
    """('wifi'|'ethernet'|'cellular'|'offline'|'unknown', detail). Env ZOO_METERED=1|0 overrides."""
    e = os.environ.get("ZOO_METERED")
    if e in ("1", "0"): return ("cellular" if e == "1" else "wifi"), "ZOO_METERED=" + e
    try: out = subprocess.run(["route", "-n", "get", "default"], capture_output=True, text=True, timeout=5).stdout
    except Exception: return "unknown", "route failed"
    ifc = (re.search(r"interface:\s*(\S+)", out) or [0, ""])[1]; gw = (re.search(r"gateway:\s*(\S+)", out) or [0, ""])[1]
    if not ifc: return "offline", "no default route"
    if ifc.startswith("pdp_ip") or gw.startswith("172.20.10."): return "cellular", "%s via %s" % (ifc, gw)
    return ("wifi" if ifc.startswith("en") else "unknown"), "%s via %s" % (ifc, gw)


def skip_reason(s, state, hour):
    if not s["net"]: return None
    if state == "offline": return "offline"
    if s["heavy"] and state == "cellular": return "metered link"
    if s["heavy"] and state == "unknown" and hour >= 7: return "link unknown and after 7:00"
    return None


# ---------------------------------------------------------------- runner
def cap_bytes(s): return int(float(s.get("cap_mb") or os.environ.get("ZOO_SOURCE_MAX_MB") or 500) * 1e6)   # per-source download cap, default 500 MB


def rx_bytes():
    """Bytes received on the default interface so far (netstat -ib). Sources run one after another, so the delta over a run is that source's download
    (plus whatever else the Mac downloads meanwhile: an upper bound). None when unreadable."""
    try:
        ifc = (re.search(r"interface:\s*(\S+)", subprocess.run(["route", "-n", "get", "default"], capture_output=True, text=True, timeout=5).stdout) or [0, ""])[1]
        for ln in subprocess.run(["netstat", "-ib", "-I", ifc], capture_output=True, text=True, timeout=5).stdout.splitlines()[1:]:
            f = ln.split()
            if len(f) >= 10 and f[2].startswith("<Link"): return int(f[6] if len(f) == 11 else f[5])   # Ibytes (column shifts when Address is empty)
    except Exception: pass
    return None


def run_capped(cmd, cwd, env, lf, cap):
    """Run cmd in its own process group, sampling rx bytes every 2 s; kill the group when the cap is exceeded. -> (rc, bytes, capped)"""
    import signal
    p = subprocess.Popen(["sh", "-c", cmd], cwd=cwd, env=env, stdout=lf, stderr=subprocess.STDOUT, start_new_session=True); r0 = rx_bytes(); t0 = time.time(); used = 0
    while True:
        try: rc = p.wait(timeout=2); break
        except subprocess.TimeoutExpired: pass
        r = rx_bytes(); used = (r - r0) if (r is not None and r0 is not None) else used
        if used > cap or time.time() - t0 > 7200:
            os.killpg(p.pid, signal.SIGTERM); time.sleep(3)
            try: os.killpg(p.pid, signal.SIGKILL)
            except Exception: pass
            p.wait(); lf.write("!! aborted: %s\n" % ("byte cap %d MB exceeded (%d MB)" % (cap // 1e6, used // 1e6) if used > cap else "timeout")); return 124, used, used > cap
    r = rx_bytes(); used = (r - r0) if (r is not None and r0 is not None) else used
    return rc, max(0, used), False


def _tup(db):
    r = db.execute("select coalesce(sum(n_tup_ins),0), coalesce(sum(n_tup_upd),0), coalesce(sum(n_tup_del),0) from pg_stat_user_tables where schemaname='live'").fetchone()
    return [int(x) for x in r]


def run_one(s, state, force=False):
    """-> dict(id, status ok|error|skipped, secs, added, changed, why)"""
    now = time.localtime(); why = None if force else skip_reason(s, state, now.tm_hour)
    if why: print("-- skip %s: %s" % (s["id"], why), flush=True); return dict(id=s["id"], status="skipped", why=why)
    if not s["cmd"]: return dict(id=s["id"], status="skipped", why="runs from " + s["own"])
    os.makedirs(os.path.join(ROOT, "logs", "sources"), exist_ok=True)
    logrel = "logs/sources/%s-%s.log" % (s["id"], time.strftime("%Y%m%d-%H%M")); zoo = os.environ.get("ZOO") or os.path.expanduser("~/disk/sloppylab/.cache/target/release/zoo")
    env = dict(os.environ); env["ZOO"] = zoo
    env["ZOO_DB_URL"] = "postgresql://rumata@localhost:5433/zoo?options=-csearch_path%3Dlive" if "$ZOO" in s["cmd"] else "postgresql://rumata@localhost:5433/zoo"
    env["PATH"] = os.path.expanduser("~/.cargo/bin") + ":/opt/homebrew/bin:/usr/local/bin:" + env.get("PATH", "")
    db = pgdb.connect(autocommit=True); t0 = time.time(); rc = None; attempts = 0; nbytes = 0
    # Writers queue per target instead of deadlocking: one session-level advisory lock per source id, plus 'paper_load' for anything touching papers
    # (same key as `zoo paper load`). Held on this connection until the run ends.
    for k in sorted({"src:" + s["id"]} | ({"paper_load"} if "paper " in (s["cmd"] or "") else set())): db.execute("select pg_advisory_lock(hashtext(?))", (k,))
    b = _tup(db)
    with obs.run(s["step"], item=s["id"], batch=os.environ.get("OBS_BATCH") or "manual", params={"cmd": s["cmd"], "source": s["id"]}, log=logrel, heartbeat=True) as r:
        with open(os.path.join(ROOT, logrel), "a") as lf:
            for attempts in (1, 2):   # one retry after a pause: 429 / flaky hosts
                lf.write("== %s attempt %d: %s\n" % (time.strftime("%F %T"), attempts, s["cmd"])); lf.flush()
                rc, nb, capped = run_capped(s["cmd"], ROOT, env, lf, cap_bytes(s) - nbytes); nbytes += nb
                if rc == 0 or not s["net"] or capped: break
                if attempts == 1: lf.write("!! exit %s, retry in 90 s\n" % rc); lf.flush(); time.sleep(90)
        time.sleep(1.5); a = _tup(db)   # stats flush
        d = [max(0, a[i] - b[i]) for i in range(3)]
        r.metrics(dict(rows_added=d[0], rows_changed=d[1], rows_deleted=d[2], bytes_down=nbytes, duration_s=round(time.time() - t0, 1), attempts=attempts, exit=rc))
        if rc != 0:
            tail = "".join(open(os.path.join(ROOT, logrel), errors="replace").readlines()[-3:]).strip()[-300:]
            r.end("error", "exit %s: %s" % (rc, tail))
    print("-- %s %s (%ds, +%d rows, ~%d changed, %.1f MB down)" % ("ok" if rc == 0 else "!! FAILED", s["id"], time.time() - t0, d[0], d[1], nbytes / 1e6), flush=True)
    return dict(id=s["id"], status="ok" if rc == 0 else "error", secs=time.time() - t0, added=d[0], changed=d[1])


INTERVAL_S = {"hourly": 55 * 60, "daily": 23 * 3600, "weekly": 6.5 * 86400}
RETRY_S = 3600   # a failing source is retried at most hourly


def due_ids():
    """Sources whose last success is older than their cadence interval (never-run too); failing ones wait RETRY_S after the last attempt. Running ones are left alone."""
    now = time.time(); out = set(); c = obs.connect()
    for r in status(c, now):
        if r["status"] == "running" or r["own"] and not r["cmd"]: continue
        if r["age"] is not None and r["age"] < INTERVAL_S[r["cadence"]]: continue
        if r["status"] == "failing" and r["run"]:
            t = c.execute("select coalesce(ended, started) from runs where id=?", (r["run"],)).fetchone()
            if t and t[0] and now - t[0] < RETRY_S: continue
        out.add(r["id"])
    return out


def run(cadence, only=None, force=False, dry=False):
    state, det = link(); print("sources %s %s: link %s (%s)" % (cadence, time.strftime("%F %T"), state, det), flush=True)
    if cadence == "due": only = (only or {s["id"] for s in SOURCES}) & due_ids(); print("due: %s" % (", ".join(sorted(only)) or "nothing"), flush=True)
    todo = [s for s in SOURCES if (cadence in ("all", "due") or s["cadence"] == cadence) and (not only or s["id"] in only) and (cadence != "due" or only)]
    if cadence == "due":   # light ticks: every due light source, but at most ONE heavy source per tick
        heavy = [s for s in todo if s["heavy"]]; todo = [s for s in todo if not s["heavy"]] + heavy[:1]
    res = []
    for s in todo:
        if dry: print("%-20s heavy=%d net=%d skip=%s  %s" % (s["id"], s["heavy"], s["net"], skip_reason(s, state, time.localtime().tm_hour), s["cmd"])); continue
        try: res.append(run_one(s, state, force))
        except Exception as e: print("!! FAILED %s: %r" % (s["id"], e), flush=True); res.append(dict(id=s["id"], status="error"))
    bad = [r["id"] for r in res if r["status"] == "error"]
    print("done: %d ok, %d skipped, failed: %s" % (sum(r["status"] == "ok" for r in res), sum(r["status"] == "skipped" for r in res), ", ".join(bad) or "none"), flush=True)
    return 1 if bad else 0


# ---------------------------------------------------------------- status (used by #/pipeline and docs)
def fresh_limit(cad): return {"hourly": 2.5, "daily": 36, "weekly": 252}[cad] * 3600


def status(c=None, now=None):
    """One row per source: last success, age against cadence (fresh / stale / failing / running / never), rows of the last run, run id for the log link."""
    now = now or time.time(); c = c or obs.connect(); out = []
    for s in SOURCES:
        q = lambda w: c.execute("select id, status, started, ended, heartbeat, error from runs where step=? and item=? " + w + " order by id desc limit 1", (s["step"], s["item"])).fetchone()
        last = q("and status in ('ok','error','killed')"); ok = q("and status='ok'"); run_ = q("and status='running'")
        m = dict(c.execute("select key, value from metrics where run_id=?", (last[0],)).fetchall()) if last else {}
        age = now - (ok[3] or ok[2]) if ok else None
        if run_ and now - (run_[4] or run_[2]) < obs.DEAD_AFTER_S: st = "running"
        elif last and last[1] != "ok": st = "failing"
        elif age is None: st = "never"
        elif age <= fresh_limit(s["cadence"]): st = "fresh"
        else: st = "stale"
        out.append(dict(id=s["id"], name=s["name"], pulls=s["pulls"], cadence=s["cadence"], heavy=s["heavy"], own=s["own"], cmd=s["cmd"] or s["own"], status=st,
                        last_ok=(ok[3] or ok[2]) if ok else None, age=age, run=last[0] if last else None, ok_run=ok[0] if ok else None, error=(last[5] if last and last[1] != "ok" else None),
                        rows_added=m.get("rows_added"), rows_changed=m.get("rows_changed"), bytes_down=m.get("bytes_down"), secs=m.get("duration_s"), limit=fresh_limit(s["cadence"])))
    return out


def fresh_pct(rows): return sum(r["status"] in ("fresh", "running") for r in rows) / len(rows) if rows else None


def doc():
    rows = {r["id"]: r for r in status()}; L = ["# Sources: every connector that pulls data from outside", "",
        "Generated by `.venv/bin/python -I py/sources.py doc` from `py/sources.py` (SOURCES); do not edit by hand. Each run is recorded in `obs` (step `import`, item = source id), shown at #/pipeline \"Sources\".",
        "Schedules (launchd, `scripts/install-sources.sh`): a 10-min tick (`scripts/sources.sh due`) runs whatever is due by cadence, daily 06:15 (`scripts/update.sh`: sources, then derive steps), weekly Sunday 05:00; `scripts/daily_new.sh` 07:30 (papers + vectors + feed).",
        "Network guard: heavy sources (HF bulk, Kaggle dump, big GCS) are skipped on a metered link (cellular or iPhone hotspot, `ZOO_METERED=1`); offline skips every network source.", "",
        "| Source | What it pulls | Cadence | Command | Last success |", "|---|---|---|---|---|"]
    for s in SOURCES:
        r = rows[s["id"]]; ls = time.strftime("%F %H:%M", time.localtime(r["last_ok"])) if r["last_ok"] else "never recorded"
        cmd = (s["cmd"] or "scripts/daily_new.sh").replace("$ZOO", "zoo").replace(PY, "py").replace(" " + DB, "").replace("|", "\\|")
        L.append("| `%s`%s | %s | %s | `%s` | %s (%s) |" % (s["id"], " (heavy)" if s["heavy"] else "", s["pulls"], s["cadence"], cmd, ls, r["status"]))
    L += ["", "## Not scheduled (offline: seeds and checked-in files, or by hand)", "", "| Script | Input |", "|---|---|"] + ["| `py/%s` | %s |" % x for x in NOT_SCHEDULED]
    L += ["", "## Rust `zoo` sources not scheduled", "", "- `zoo paper discover --source openalex-venues` (seeds/paper_venues.csv, by hand), `--source local` (update.sh), `zoo paper fetch --bulk` (LaTeX bodies, wifi only, by hand), `zoo fetch-files --big` (tokenizer.json, wifi, by hand); `zoo fetch-files --limit 60` runs in update.sh derive steps.", ""]
    open(os.path.join(ROOT, "docs", "SOURCES.md"), "w").write("\n".join(L)); print("wrote docs/SOURCES.md (%d sources)" % len(SOURCES))


if __name__ == "__main__":
    a = sys.argv[1:]
    if not a: sys.exit(__doc__)
    if a[0] == "run":
        only = set(a[a.index("--only") + 1].split(",")) if "--only" in a else None
        sys.exit(run(a[1], only, "--force-heavy" in a, "--dry-run" in a))
    if a[0] == "status":
        rows = status()
        for r in rows: print("%-20s %-7s %-8s age %s  +%s ~%s" % (r["id"], r["cadence"], r["status"], "%.1fh" % (r["age"] / 3600) if r["age"] is not None else "-", r["rows_added"], r["rows_changed"]))
        print("fresh %.0f%%" % (100 * fresh_pct(rows)))
    if a[0] == "doc": doc()
