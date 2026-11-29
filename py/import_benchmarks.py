#!/usr/bin/env python3
"""Pull benchmark results for registry models from free, openly licensed sources.

usage: python3 py/import_benchmarks.py registry.db [--sources epoch,lmarena,hf]

Sources (all free, no API key):
  epoch    Epoch AI Benchmarking Hub zip (CC-BY-4.0). Own runs w/ public Inspect logs -> tier A,
           *_external.csv (curated from benchmark maintainers' leaderboards) -> tier B.
  lmarena  lmarena-ai/leaderboard-dataset on HF (CC-BY-4.0), human-preference ratings -> tier B.
  hf       Hugging Face Community Evals (.eval_results/ in model repos). Leaderboard-sourced -> B,
           model card / tech report -> C (self-reported).
Only rows whose model label resolves to a registry model are stored; ranks are computed against
ALL models in the source so "rank 3 of 140" is meaningful.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, csv, hashlib, io, json, re, pgdb, urllib.parse, urllib.request, zipfile

EPOCH_ZIP = "https://epoch.ai/data/benchmark_data.zip"
DS_SERVER = "https://datasets-server.huggingface.co"
HF = "https://huggingface.co"
UA = {"User-Agent": "model-registry-edu"}
EFFORTS = {"none", "minimal", "low", "medium", "high", "xhigh", "max", "unknown", "default"}
VARIANTS = {"base", "instruct", "thinking", "non-thinking", "chat", "fp8", "bf16"}

# Same benchmark, different spellings across sources -> canonical name (extend as you meet new ones)
CANON = {
    ("hf", "Idavidrein/gpqa", "diamond"): ("GPQA diamond", None),
    ("hf", "cais/hle", "hle"): ("Humanity's Last Exam", None),
    ("hf", "datacurve/deep-swe", "deep_swe"): ("DeepSWE", None),
    ("hf", "harborframework/terminal-bench-2.1", "terminalbench_2_1"): ("Terminal-Bench", "2.1"),
    ("hf", "harborframework/terminal-bench", "terminalbench_3"): ("Terminal-Bench", "3.0"),
    ("hf", "harborframework/terminal-bench", "terminalbench_4"): ("Terminal-Bench", "4.0"),
    ("hf", "ScaleAI/SWE-bench_Pro", "SWE_Bench_Pro"): ("SWE-bench Pro", None),
    ("hf", "MathArena/aime_2026", "MathArena/aime_2026"): ("AIME 2026", None),
}


def get(url, binary=False, tries=5):
    import time, urllib.error
    for i in range(tries):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
                data = r.read()
            return data if binary else json.loads(data)
        except (urllib.error.HTTPError, urllib.error.URLError, TimeoutError) as e:
            code = getattr(e, "code", None)
            if i == tries - 1 or (code is not None and code < 500 and code != 429):
                raise
            time.sleep(2 ** i * 2)


def norm(label):
    s = label.lower().strip()
    s = re.sub(r"[()\[\],]", " ", s)
    s = re.sub(r"[\s_/]+", "-", s)
    return re.sub(r"-+", "-", s).strip("-")


def fnum(x):
    try:
        return float(x) if x not in (None, "", "nan") else None
    except ValueError:
        return None


class Registry:
    def __init__(self, db):
        self.db = db
        self.models = q = db.execute("SELECT id, slug FROM models").fetchall()
        self.models = sorted(q, key=lambda r: -len(r[1]))          # longest slug first
        self.src = {n: i for i, n in db.execute("SELECT id, name FROM sources")}
        self.release = {i: d for i, d in db.execute("SELECT id, release_date FROM models WHERE release_date IS NOT NULL")}
        self.skipped = {}
        self.done = set()           # (source_id, model_id) already imported: skipped unless --full

    def resolve(self, source, label, effort=None):
        """label -> (model_id, checkpoint, effort, variant) or None.
        Tokens for reasoning effort / variant / date are stripped; the rest must equal a registry slug exactly.
        A dated label first tries a dedicated checkpoint repo (e.g. deepseek-v4-pro-0813)."""
        n = norm(label)
        slugs = {sl: mid for mid, sl in self.models}
        if not any(n.startswith(sl) for sl in slugs):
            n = re.sub(r"^([a-z]+)-(\d)", r"\1\2", n)          # "qwen-3.8-27b" -> "qwen3.8-27b"
        core, ck, eff, var = [], None, effort, None
        for tok in n.split("-"):
            if tok.isdigit() and len(tok) in (4, 8):
                ck = tok[-4:]
            elif tok in EFFORTS:
                eff = eff or tok
            elif tok in VARIANTS:
                var = tok
            else:
                core.append(tok)
        core = "-".join(core)
        mid = None
        if ck and f"{core}-{ck}" in slugs:
            mid, ck = slugs[f"{core}-{ck}"], None
        elif core in slugs:
            mid = slugs[core]
            rel = self.release.get(mid)
            if ck and rel and ck == rel[5:7] + rel[8:10]:
                ck = None                                   # dated label of the original release
        if mid is None:
            return None
        self.db.execute("INSERT OR REPLACE INTO model_aliases VALUES (?,?,?,?,?,?)", (self.src[source], label, mid, ck, eff, var))
        return mid, ck, eff, var

    def bench(self, source, alias, name, version=None, subset=None, **meta):
        row = self.db.execute("SELECT id FROM benchmarks WHERE name=? AND version IS ? AND subset IS NULL", (name, version)).fetchone()
        if not row:
            cols = ["name", "version"] + list(meta)
            self.db.execute(f"INSERT INTO benchmarks({','.join(cols)}) VALUES ({','.join('?'*len(cols))})",
                            [name, version] + list(meta.values()))
            row = self.db.execute("SELECT last_insert_rowid()").fetchone()
        self.db.execute("INSERT OR REPLACE INTO benchmark_aliases VALUES (?,?,?)", (self.src[source], alias, row[0]))
        return row[0]

    def raw(self, source, ext_id, payload):
        body = payload if isinstance(payload, str) else json.dumps(payload, sort_keys=True)
        h = hashlib.sha256(body.encode()).hexdigest()
        self.db.execute("INSERT OR IGNORE INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES (?,?,?,?)",
                        (self.src[source], ext_id, body, h))
        return self.db.execute("SELECT id FROM raw_imports WHERE payload_sha256=?", (h,)).fetchone()[0]

    def add(self, **r):
        if (r.get("source_id"), r.get("model_id")) in self.done:
            return
        cols = list(r)
        self.db.execute(f"INSERT INTO eval_results({','.join(cols)}) VALUES ({','.join('?'*len(cols))})", list(r.values()))


def ranks(values):
    """values: list of floats (None allowed) -> list of 1-based ranks (desc), ties share rank"""
    vs = sorted([v for v in values if v is not None], reverse=True)
    return [vs.index(v) + 1 if v is not None else None for v in values], len(vs)


# ───────────────────────── Epoch AI
def import_epoch(R):
    src = "epoch_benchmarks"; sid = R.src[src]
    z = zipfile.ZipFile(io.BytesIO(get(EPOCH_ZIP, binary=True)))
    read = lambda name: list(csv.DictReader(io.TextIOWrapper(z.open(name), encoding="utf-8")))
    meta = {m["source_file"]: m for m in read("benchmark_metadata.csv")}
    raw_id = R.raw(src, "benchmark_data.zip#manifest",
                   {"files": sorted(z.namelist()), "benchmark_metadata": list(meta.values())})
    n = 0
    for fname in sorted(z.namelist()):
        if not fname.endswith(".csv") or "/" in fname or "metadata" in fname:
            continue
        rows = read(fname)
        if not rows or "Model version" not in rows[0]:
            continue
        m = meta.get(fname)
        cols = list(rows[0])
        score_col = m["score_column"] if m else cols[1]
        vals = [fnum(r.get(score_col)) for r in rows]
        if all(v is None for v in vals):
            continue
        rk, of = ranks(vals)
        scale = fnum(m["scale"]) if m else (1.0 if max(v for v in vals if v is not None) <= 1.0 else None)
        bname = m["benchmark"] if m else fname.removesuffix(".csv").removesuffix("_external").replace("_", " ")
        external = fname.endswith("_external.csv")
        bid = R.bench(src, fname, bname, None, None, default_metric=score_col, scale=scale,
                      random_baseline=fnum(m["random_baseline"]) if m else None,
                      score_ceiling=fnum(m["score_ceiling"]) if m else None,
                      release_date=(m or {}).get("release_date") or None, superseded_by=(m or {}).get("superseded_by") or None,
                      url="https://epoch.ai/benchmarks")
        for r, v, k in zip(rows, vals, rk):
            if v is None:
                continue
            hit = R.resolve(src, r["Model version"], (r.get("Reasoning effort") or "").lower() or None)
            if not hit:
                continue
            mid, ck, eff, var = hit
            R.add(model_id=mid, benchmark_id=bid, metric=score_col, value=v,
                  value_pct=v * 100 if scale == 1.0 else (v if scale == 100 else None),
                  stderr=fnum(r.get("stderr") or r.get("Accuracy Standard Error")),
                  ci95=fnum(r.get("95% CI half-width") or r.get("Score 95% CI (±)")),
                  n_runs=fnum(r.get("Runs")), rank=k, rank_of=of, checkpoint=ck, variant=var, reasoning_effort=eff,
                  harness=r.get("Harness") or None, mean_output_tokens=fnum(r.get("Mean output tokens")),
                  mean_cost_usd=fnum(r.get("Mean cost (USD)")),
                  eval_date=(r.get("Started at") or "")[:10] or None,
                  source_kind="leaderboard" if external else "independent_run", trust_tier="B" if external else "A",
                  verified=None if external else 1, source_id=sid, origin=r.get("Source") or ("Epoch AI run" if not external else None),
                  url="https://epoch.ai/benchmarks", log_url=r.get("Log viewer") or None,
                  raw_model_label=r["Model version"], notes=r.get("Notes") or None, raw_import_id=raw_id)
            n += 1
    # Epoch Capabilities Index (aggregate across benchmarks, with CI)
    eci = read("epoch_capabilities_index/eci_scores.csv")
    vals = [fnum(r["eci"]) for r in eci]; rk, of = ranks(vals)
    bid = R.bench(src, "eci_scores.csv", "Epoch Capabilities Index", None, None, default_metric="eci", category="aggregate")
    for r, v, k in zip(eci, vals, rk):
        for label in [r["Model"], r["Display name"]] + [x.strip() for x in (r.get("model_versions") or "").split(",") if x.strip()]:
            hit = R.resolve(src, label)
            if hit:
                R.add(model_id=hit[0], benchmark_id=bid, metric="eci", value=v, ci95=(hi - lo) / 2 if (hi := fnum(r["eci_ci_high"])) is not None and (lo := fnum(r["eci_ci_low"])) is not None else None,
                      rank=k, rank_of=of, checkpoint=hit[1], reasoning_effort=hit[2], source_kind="independent_run",
                      trust_tier="A", source_id=sid, origin="Epoch ECI", url="https://epoch.ai/eci", raw_model_label=label,
                      raw_import_id=raw_id)
                n += 1
                break
    print(f"epoch: {n} results")


# ───────────────────────── LMArena
def ds_filter(config, where, split="latest"):
    out, off = [], 0
    while True:
        u = f"{DS_SERVER}/filter?" + urllib.parse.urlencode(
            {"dataset": "lmarena-ai/leaderboard-dataset", "config": config, "split": split, "where": where,
             "offset": off, "length": 100})
        j = get(u)
        out += [r["row"] for r in j["rows"]]
        off += 100
        if off >= j.get("num_rows_total", 0):
            return out


def import_lmarena(R, configs=("text", "webdev", "agent", "vision", "document", "search")):
    src = "lmarena"; sid = R.src[src]; n = 0
    for cfg in configs:
        overall = ds_filter(cfg, "\"category\"='overall'")
        if not overall:
            continue
        raw_id = R.raw(src, f"{cfg}/latest/overall", overall)
        rank_of = len(overall)
        bid = R.bench(src, cfg, f"LMArena {cfg}", None, None,
                      default_metric="task score" if cfg == "agent" else "rating (Bradley-Terry)",
                      category="human_preference", url="https://lmarena.ai/leaderboard")
        names = {}
        for r in overall:
            hit = R.resolve(src, r["model_name"])
            if hit:
                names[r["model_name"]] = hit
        for name, (mid, ck, eff, var) in names.items():
            rows = ds_filter(cfg, f"\"model_name\"='{name}'")    # all categories for this model
            for r in rows:
                agent = "score" in r                                 # agent arena: task-success score, not Elo
                val = r["score"] if agent else r["rating"]
                lo, hi = (r["score_ci_lower"], r["score_ci_upper"]) if agent else (r["rating_lower"], r["rating_upper"])
                votes = int((r.get("session_count") if agent else r.get("vote_count")) or 0)
                R.add(model_id=mid, benchmark_id=bid, subset=r["category"], metric="score" if agent else "rating", value=val,
                      value_pct=None,                         # agent score is relative (can be < 0), ratings are Elo-like
                      ci95=(hi - lo) / 2 if None not in (hi, lo) else None, n_runs=votes,
                      mean_output_tokens=r.get("output_tokens_per_task_p50"), mean_cost_usd=r.get("cost_per_task_p50"),
                      rank=int(r["rank"]) if r["rank"] is not None else None,
                      rank_of=rank_of if r["category"] == "overall" else None,
                      checkpoint=ck, variant=var, reasoning_effort=eff, eval_date=r["leaderboard_publish_date"],
                      source_kind="human_preference", trust_tier="B", source_id=sid, origin="LMArena",
                      url="https://lmarena.ai/leaderboard", raw_model_label=name,
                      notes=(f"{votes} sessions; tokens/cost are per-task medians" if agent else f"{votes} votes"), raw_import_id=raw_id)
                n += 1
    print(f"lmarena: {n} results")


# ───────────────────────── Hugging Face Community Evals
def parse_conditions(notes, source_name):
    t = (notes or "") + " " + (source_name or "")
    eff = None
    m = re.search(r"\((none|minimal|low|medium|high|xhigh|max)\)", t, re.I) or re.search(r"reasoning[-_ ](?:effort[ =:]*)?(none|minimal|low|medium|high|xhigh|max)", t, re.I)
    if m:
        eff = m.group(1).lower()
    stop = {"the", "a", "an", "not", "no", "official", "same", "its", "own", "specified", "unknown"}
    harness = None
    for pat in (r"harness[=:]\s*([\w.-]+)", r"Harness:\s*([\w.-]+)", r"\(([\w .-]+)\)\W+as the harness",
                r"(?:with|using|official)\s+(?:the\s+)?([\w.-]+(?:\s[A-Z][\w.-]+)?)\s+harness",
                r"([\w.-]+) harness", r"harness ([\w.-]+)"):
        m = re.search(pat, t, re.I if "A-Z" not in pat else 0)
        if m and m.group(1).lower() not in stop:
            harness = re.sub(r"[\s-]+", "_", m.group(1).strip().lower()); break
    tools = 1 if re.search(r"\b(with|w/) tools\b", t, re.I) else None
    m = re.search(r"judged by ([\w.-]+)", t, re.I)
    return eff, harness, tools, (m.group(1) if m else None)


def import_hf(R):
    src = "hf_eval_results"; sid = R.src[src]; n = 0
    repos = R.db.execute("""SELECT e.model_id, e.external_id FROM external_ids e JOIN sources s ON s.id=e.source_id
                            WHERE s.name='hf_config'""").fetchall()
    for mid, repo in repos:
        if " " in repo or "#" in repo: continue          # annotated ids like 'X (redirects to Y)'
        try: j = get(f"{HF}/api/models/{repo}?expand[]=evalResults")
        except Exception as ex: print(f"hf: skip {repo}: {ex}"); continue
        raw_id = R.raw(src, f"{repo}#evalResults", j)
        for e in j.get("evalResults", []):
            d = e.get("data"); ds = (d or {}).get("dataset")
            if not d or not ds:
                continue                                  # malformed/odd eval entry
            s = d.get("source") or {}
            key = ("hf", ds.get("id"), ds.get("task_id"))
            name, ver = CANON.get(key, (ds.get("id"), None))
            subset = None if key in CANON else ds.get("task_id")
            bid = R.bench(src, f"{ds.get('id')}#{ds.get('task_id')}", name, ver, None, hf_dataset_id=ds.get("id"))
            eff, harness, tools, judge = parse_conditions(d.get("notes"), s.get("name"))
            self_rep = bool(re.search(r"model card|technical report|tech report|paper", s.get("name") or "", re.I))
            v = fnum(d.get("value"))
            R.add(model_id=mid, benchmark_id=bid, subset=subset, metric=ds.get("task_id"), value=v,
                  value_pct=v if v is not None and 0 <= v <= 100 else None, reasoning_effort=eff, harness=harness,
                  tools=tools, judge=judge, eval_date=(d.get("date") or "")[:10] or None,
                  source_kind="self_reported" if self_rep else "leaderboard", trust_tier="C" if self_rep else "B",
                  verified=int(bool(e.get("verified"))), source_id=sid, origin=s.get("name"), url=s.get("url"),
                  raw_model_label=repo, notes=d.get("notes"), raw_import_id=raw_id)
            n += 1
    print(f"hf: {n} results")


# ───────────────────────── OpenRouter: every provider's price sheet, matched by Hugging Face repo id
def import_openrouter(R):
    src = "openrouter"; sid = R.src[src]
    models = get("https://openrouter.ai/api/v1/models")["data"]
    R.raw(src, "api/v1/models", models)
    by_hf = {}
    for m in models:
        if m.get("hugging_face_id"):
            by_hf.setdefault(m["hugging_face_id"].lower(), []).append(m)
    repos = R.db.execute("""SELECT e.model_id, e.external_id FROM external_ids e JOIN sources s ON s.id=e.source_id WHERE s.name='hf_config'""").fetchall()
    n = 0
    for mid, repo in repos:
        if not getattr(R, "full", False) and R.db.execute("SELECT 1 FROM api_offerings WHERE model_id=? LIMIT 1", (mid,)).fetchone():
            continue                                  # already imported; --full to refresh prices
        R.db.execute("DELETE FROM api_prices WHERE offering_id IN (SELECT id FROM api_offerings WHERE model_id=?)", (mid,))   # FKs come after the build: cascade by hand
        R.db.execute("DELETE FROM api_offerings WHERE model_id=?", (mid,))
        for m in by_hf.get(repo.lower(), []):
            mode = "batch" if m["id"].endswith(":batch") else "standard"
            try:
                eps = get(f"https://openrouter.ai/api/v1/models/{m['id'].split(':')[0]}/endpoints")["data"]["endpoints"]
            except Exception:
                eps = [{"provider_name": "OpenRouter (top provider)", "pricing": m["pricing"], "context_length": m.get("context_length")}]
            if mode == "batch":
                eps = [{"provider_name": "batch", "pricing": m["pricing"], "context_length": m.get("context_length")}]
            for e in eps:
                pr = e["pricing"]
                R.db.execute("""INSERT INTO api_offerings(model_id,provider,api_model_id,is_first_party,context_length,max_output_tokens,
                                  quantization,features,as_of,source_url) VALUES (?,?,?,?,?,?,?,?,date('now'),?)""",
                             (mid, (e.get('provider_name') if mode != 'batch' else "OpenRouter batch"), m["id"],
                              int(repo.split("/")[0].lower().startswith((e.get("provider_name") or "?").lower()[:5])),
                              e.get("context_length"), e.get("max_completion_tokens"), e.get("quantization"),
                              json.dumps({"discount": pr.get("discount"), "mode": mode}), f"https://openrouter.ai/{m['id'].split(':')[0]}"))
                oid = R.db.execute("SELECT last_insert_rowid()").fetchone()[0]
                sheets = [pr] + [dict(o) for o in pr.get("overrides") or []]
                tuples = sorted({(fnum(x.get("prompt")), fnum(x.get("completion")), fnum(x.get("input_cache_read"))) for x in sheets
                                 if fnum(x.get("prompt")) is not None})
                windows = [("any", tuples[0])] if len(tuples) == 1 else [("off_peak", tuples[0]), ("peak", tuples[-1])]
                for win, (pi, po, pc) in windows:
                    for kind, v in (("input", pi), ("output", po), ("cached_input", pc)):
                        if v is not None:
                            R.db.execute("INSERT OR REPLACE INTO api_prices(offering_id,token_kind,time_window,usd_per_mtok) VALUES (?,?,?,?)",
                                         (oid, kind, win, v * 1e6))
                n += 1
    print(f"openrouter: {n} provider offerings")


# ───────────────────────── Epoch AI Models: training compute / tokens / params (CC-BY)
def import_epoch_models(R):
    src = "epoch_benchmarks"; sid = R.src[src]
    rows = list(csv.DictReader(io.StringIO(get("https://epoch.ai/data/all_ai_models.csv", binary=True).decode("utf-8"))))
    n = 0
    for r in rows:
        hit = R.resolve(src, r["Model"])
        if not hit or hit[1]:
            continue
        mid = hit[0]
        C, act, D = fnum(r["Training compute (FLOP)"]), fnum(r.get("Active parameters")), fnum(r["Training dataset size (total)"])
        notes = (r.get("Training compute notes") or "").strip()
        if D is None:
            m = re.search(r"\*\s*([\d.]+)\s*e\s*12\s*tokens", notes, re.I)
            D = float(m.group(1)) * 1e12 if m else (C / (6 * act) if C and act else None)
        if not C and not D:
            continue
        R.db.execute("DELETE FROM training_compute WHERE model_id=? AND basis='epoch'", (mid,))
        R.db.execute("""INSERT INTO training_compute(model_id,scope,basis,method,training_tokens,params_active_used,compute_flop,
                          source_url,notes) VALUES (?,'pretrain','epoch',?,?,?,?,?,?)""",
                     (mid, r.get("Training compute estimation method") or "Epoch estimate", D, act or (C / (6 * D) if C and D else None),
                      C, r.get("Link") or "https://epoch.ai/data/ai-models", f"Epoch AI ({r.get('Confidence')}): {notes[:200]}"))
        n += 1
    print(f"epoch models: {n} training-compute rows")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("db"); ap.add_argument("--sources", default="epoch,lmarena,hf,openrouter,epochmodels")
    ap.add_argument("--full", action="store_true", help="re-import everything (default: skip models that already have results from that source)")
    a = ap.parse_args()
    db = pgdb.connect(a.db, timeout=900)
    R = Registry(db)
    chosen = a.sources.split(",")
    for s, name in (("epoch", "epoch_benchmarks"), ("lmarena", "lmarena"), ("hf", "hf_eval_results")):
        if s in chosen:
            if a.full:
                db.execute("DELETE FROM eval_results WHERE source_id=?", (R.src[name],))
            else:
                R.done |= {(R.src[name], m) for (m,) in db.execute("SELECT DISTINCT model_id FROM eval_results WHERE source_id=?", (R.src[name],))}
    R.full = a.full
    if "epoch" in chosen: import_epoch(R)
    if "lmarena" in chosen: import_lmarena(R)
    if "hf" in chosen: import_hf(R)
    if "openrouter" in chosen: import_openrouter(R)
    if "epochmodels" in chosen: import_epoch_models(R)
    db.commit()


if __name__ == "__main__":
    main()
