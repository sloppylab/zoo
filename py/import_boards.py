#!/usr/bin/env python3
"""Pull benchmark results from free independent leaderboards that expose their data in the page / CSV.

usage: python3 -I py/import_boards.py registry.db [--sources vals,livebench[,scale]]

Sources (no API key; trust tier B, source_kind independent_run, or leaderboard for self-reported rows):
  vals       Vals.ai benchmarks: every /benchmarks/<slug> page embeds its full result table as Astro island props.
  scale      Scale Labs SEAL leaderboards (labs.scale.com/leaderboard/*): server-rendered ranking rows, one request per tab.
  livebench  LiveBench (livebench.ai/v1/table_<date>.csv, categories_<date>.json, cost_<date>.csv).
Not imported (checked, stale / unreachable): HF livebench/model_judgment (frozen Nov 2024), BigCodeBench and EvalPlus
results.json (last entry 2025-04, no registry models).
Only rows whose label resolves to a registry model are stored (no models are created); ranks are computed over ALL rows of
the page. Idempotent: deletes and re-inserts only the eval_results/aliases of its own sources.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, hashlib, html, json, re, pgdb, time, urllib.error, urllib.request

UA = {"User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36"}
EFFORTS = {"none", "minimal", "low", "medium", "high", "xhigh", "max", "unknown", "default"}
VARIANTS = {"base", "instruct", "thinking", "non-thinking", "chat", "fp8", "bf16"}
VALS = "https://www.vals.ai"
SCALE = "https://labs.scale.com/leaderboard"
LB = "https://livebench.ai"
LB_RELEASE = "2026_06_25"            # newest v1 table that is served (checked day by day up to today)

SOURCES = {  # name: (priority, base_url, notes)
    "vals_ai": (29, "https://www.vals.ai/benchmarks", "Vals.ai independent evaluations; data embedded in benchmark pages"),
    "scale_seal": (30, "https://labs.scale.com/leaderboard", "Scale AI SEAL leaderboards (own private/held-out evals)"),
    "livebench": (31, "https://livebench.ai", "LiveBench contamination-free benchmark; table_<date>.csv"),
}

# Scale boards: slug -> (title, benchmark name, version, category, higher_is_better, tabs {tab: (bench name, version, subset)})
SCALE_BOARDS = {
    "hss": ("Humanity's Sixth Sense", None, "multimodal", 1, None),
    "distressbench": ("DistressBench", None, "safety", 1, None),
    "hle-diamond": ("HLE Diamond", None, "knowledge", 1, None),
    "drugdiscoverybench": ("DrugDiscoveryBench", None, "healthcare", 1, None),
    "hil": ("HiL-Bench", None, "agents", 1, None),
    "mcp_atlas": ("MCP Atlas", None, "agents", 1, None),
    "swe_bench_pro_public_v2": ("SWE-bench Pro", "public-v2", "coding", 1,
                                {"full": "Full", "hard": "HARD"}),
    "swe_bench_pro_public": ("SWE-bench Pro", None, "coding", 1, {"public": None, "private": "private"}),
    "swe-atlas": ("SWE Atlas", None, "coding", 1,
                  {"overall": ("SWE Atlas", None), "qna": ("SWE Atlas - Codebase QnA", None),
                   "testwriting": ("SWE Atlas - Test Writing", None), "refactoring": ("SWE Atlas - Refactoring", None)}),
    "audiomc": ("AudioMultiChallenge", None, "multimodal", 1, {"text": "text output", "audio": "audio output"}),
    "prbench": ("Professional Reasoning Benchmark", None, "reasoning", 1, {"finance": "Finance", "legal": "Legal"}),
    "rli": ("Remote Labor Index", None, "agents", 1, None),
    "multichallenge": ("Multi-Challenge", None, "chat", 1, {"large": "large", "small": "small"}),
    "fortress": ("FORTRESS", None, "safety", 0, None),
}


def get(url, tries=4, binary=False):
    for i in range(tries):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
                data = r.read()
            return data if binary else data.decode("utf-8", "replace")
        except (urllib.error.HTTPError, urllib.error.URLError, TimeoutError) as e:
            code = getattr(e, "code", None)
            if i == tries - 1 or (code is not None and code < 500 and code != 429):
                raise
            time.sleep(2 ** i * 2)


def norm(label):
    s = label.lower().strip()
    s = re.sub(r"[()\[\],*]", " ", s)
    s = re.sub(r"[\s_/]+", "-", s)
    return re.sub(r"-+", "-", s).strip("-")


def alnum(s):
    return re.sub(r"[^a-z0-9]", "", (s or "").lower())


def fnum(x):
    try:
        return float(x) if x not in (None, "", "nan") else None
    except (ValueError, TypeError):
        return None


def ranks(values, higher=True):
    vs = sorted([v for v in values if v is not None], reverse=higher)
    return [vs.index(v) + 1 if v is not None else None for v in values], len(vs)


class Registry:
    def __init__(self, db):
        self.db = db
        self.models = sorted(db.execute("SELECT id, slug FROM models").fetchall(), key=lambda r: -len(r[1]))
        self.slugs = {sl: mid for mid, sl in self.models}
        self.release = {i: d for i, d in db.execute("SELECT id, release_date FROM models WHERE release_date IS NOT NULL")}
        self.bench_rows = None
        self.matched = {}                   # source -> set(model_id)
        self.counts = {}

    def src_id(self, name):
        return self.db.execute("SELECT id FROM sources WHERE name=?", (name,)).fetchone()[0]

    def resolve(self, source, label, effort=None):
        """label -> (model_id, checkpoint, effort, variant) or None (same rules as import_benchmarks.Registry.resolve)"""
        n = norm(label)
        if not any(n.startswith(sl) for sl in self.slugs):
            n = re.sub(r"^([a-z]+)-(\d)", r"\1\2", n)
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
        if ck and f"{core}-{ck}" in self.slugs:
            mid, ck = self.slugs[f"{core}-{ck}"], None
        elif core in self.slugs:
            mid = self.slugs[core]
            rel = self.release.get(mid)
            if ck and rel and ck == rel[5:7] + rel[8:10]:
                ck = None
        if mid is None:
            return None
        self.db.execute("INSERT OR REPLACE INTO model_aliases VALUES (?,?,?,?,?,?)",
                        (self.src_id(source), label, mid, ck, eff, var))
        self.matched.setdefault(source, set()).add(mid)
        return mid, ck, eff, var

    def bench(self, source, alias, name, version=None, reuse_unversioned=False, alt_version=None, **meta):
        """case-insensitive reuse of an existing benchmark row (ignoring punctuation / spacing), else create"""
        rows = self.db.execute("SELECT id, name, version FROM benchmarks WHERE subset IS NULL").fetchall()
        ver = version or alt_version
        tries = [lambda n, v: alnum(n) == alnum(name) and alnum(v) == alnum(version)]          # exact name + version
        if ver:                                                                                  # name carries the version
            tries += [lambda n, v: v is None and alnum(n) == alnum(f"{name} {ver}"),
                      lambda n, v: v is None and alnum(n) == alnum(f"{name} v{ver}")]
        if reuse_unversioned:
            tries.append(lambda n, v: v is None and alnum(n) == alnum(name))
        hit = next((i for t in tries for i, n, v in rows if t(n, v)), None)
        if hit is None:
            cols = ["name", "version"] + list(meta)
            self.db.execute(f"INSERT INTO benchmarks({','.join(cols)}) VALUES ({','.join('?' * len(cols))})",
                            [name, version] + list(meta.values()))
            hit = self.db.execute("SELECT last_insert_rowid()").fetchone()[0]
        self.db.execute("INSERT OR REPLACE INTO benchmark_aliases VALUES (?,?,?)", (self.src_id(source), alias, hit))
        return hit

    def raw(self, source, ext_id, payload):
        body = payload if isinstance(payload, str) else json.dumps(payload, sort_keys=True)
        h = hashlib.sha256(body.encode()).hexdigest()
        sid = self.src_id(source)
        self.db.execute("INSERT OR IGNORE INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES (?,?,?,?)",
                        (sid, ext_id, body, h))
        return self.db.execute("SELECT id FROM raw_imports WHERE source_id=? AND external_id=? AND payload_sha256=?",
                               (sid, ext_id, h)).fetchone()[0]

    def add(self, source, **r):
        cols = list(r)
        self.db.execute(f"INSERT INTO eval_results({','.join(cols)}) VALUES ({','.join('?' * len(cols))})", list(r.values()))
        self.counts[source] = self.counts.get(source, 0) + 1


# ───────────────────────── Vals.ai
def astro_props(page):
    def un(x):
        if isinstance(x, list):
            if len(x) == 2 and x[0] == 0:
                return un(x[1])
            if len(x) == 2 and x[0] == 1:
                return [un(i) for i in x[1]]
            return [un(i) for i in x]
        if isinstance(x, dict):
            return {k: un(v) for k, v in x.items()}
        return x
    return [un(json.loads(html.unescape(m.group(1)))) for m in re.finditer(r"<astro-island[^>]*props=\"([^\"]*)\"", page)]


VERSION_TAIL = re.compile(r"\s*\(?\bv?(\d+(?:\.\d+)*)\)?$")
FAMILY_NAME = {"legal_agent_benchmark": "Harvey's Legal Agent Benchmark", "terminal_bench": "Terminal-Bench",
               "swebench_multimodal": "SWE-bench/SWE-bench_Multimodal"}
REUSE_UNVERSIONED = {"vals_index", "vibe_code_bench"}      # newest version == the unversioned row other sources fill


def vtuple(v):
    return tuple(int(x) for x in re.findall(r"\d+", v or "0"))


def vals_names(pages):
    """pages: list of metadata dicts -> {slug: (name, version, reuse_unversioned, alt_version)}.
    Families with several pages (versions of one benchmark) get a shared name + the version; single pages keep the title."""
    fam = {}
    for md in pages:
        fam.setdefault(md.get("family") or md["slug"], []).append(md)
    out = {}
    for f, mds in fam.items():
        mds.sort(key=lambda m: vtuple(m.get("version")))
        for i, md in enumerate(mds):
            title = md["benchmark"]
            base = VERSION_TAIL.sub("", title).strip() or title
            if len(mds) == 1:
                out[md["slug"]] = (FAMILY_NAME.get(f, base), None, False, md.get("version"))
            else:
                name = FAMILY_NAME.get(f) or VERSION_TAIL.sub("", mds[-1]["benchmark"]).strip()
                out[md["slug"]] = (name, str(md.get("version")), i == len(mds) - 1 and f in REUSE_UNVERSIONED, None)
    return out


def import_vals(R):
    src = "vals_ai"; sid = R.src_id(src); n = 0
    index = get(f"{VALS}/benchmarks")
    slugs = re.findall(r'"url":"https://www\.vals\.ai/benchmarks/([A-Za-z0-9_.-]+)"', index)
    seen, queue, dead, got = set(), list(dict.fromkeys(slugs)), [], []
    while queue:
        slug = queue.pop(0)
        if slug in seen:
            continue
        seen.add(slug)
        try:
            page = get(f"{VALS}/benchmarks/{slug}")
        except Exception as e:
            dead.append(slug); continue
        props = astro_props(page)
        view = next((p["benchmarkView"] for p in props if isinstance(p, dict) and "benchmarkView" in p), None)
        recs = next((p["records"] for p in props if isinstance(p, dict) and "records" in p), [])
        for p in props:                                              # older versions of the same benchmark
            if isinstance(p, dict) and isinstance(p.get("versions"), list):
                queue += [v["slug"] for v in p["versions"] if v["slug"] not in seen]
        if view:
            got.append((slug, view, recs))
    names = vals_names([dict(v["metadata"], slug=sl) for sl, v, _ in got])
    for slug, view, recs in got:
        md = view["metadata"]
        overall = (view.get("tasks") or {}).get("overall") or {}
        by_model = {}
        for r in recs:
            by_model.setdefault(r["model"], []).append(r)
        entries = []
        for key, o in overall.items():
            if key in by_model:
                for r in by_model[key]:
                    entries.append(dict(key=key, eff=r.get("effort"), default=r.get("is_default"), score=r["score"], se=r.get("se"),
                                        cost=r.get("cost_per_test"), tok=r.get("tokens"), lat=(r.get("latency_s") or {}).get("mean"),
                                        harness=None))
            else:
                entries.append(dict(key=key, eff=None, default=None, score=o.get("accuracy"), se=o.get("stderr"),
                                    cost=o.get("cost_per_test"), tok=None, lat=o.get("latency"), harness=o.get("harness")))
        vals = [fnum(e["score"]) for e in entries]
        rk, of = ranks(vals)
        title = md["benchmark"]
        name, ver, reuse, alt = names[slug]
        raw_id = R.raw(src, f"benchmarks/{slug}", {"metadata": md, "overall": overall, "records": recs})
        bid = None
        for e, v, k in zip(entries, vals, rk):
            if v is None:
                continue
            label = e["key"]
            hit = R.resolve(src, label.split("/")[-1], e["eff"])
            if not hit:
                continue
            if bid is None:
                bid = R.bench(src, slug, name, ver, reuse, alt, default_metric="accuracy", scale=100.0, category=None,
                              url=f"{VALS}/benchmarks/{slug}")
            mid, ck, eff, var = hit
            tok = e["tok"] or {}
            note = f"Vals {title}"
            if tok:
                note += f"; tokens/test in={tok.get('input')} out={tok.get('output')} reasoning={tok.get('reasoning')}"
            if e["default"]:
                note += "; default effort"
            R.add(src, model_id=mid, benchmark_id=bid, metric="accuracy", value=v, value_pct=v, stderr=fnum(e["se"]),
                  rank=k, rank_of=of, checkpoint=ck, variant=var, reasoning_effort=eff,
                  harness=(md.get("harness") or e["harness"] or "").lower().replace("-", "_") or None,
                  mean_cost_usd=fnum(e["cost"]), eval_date=md.get("updated"), source_kind="independent_run", trust_tier="B",
                  source_id=sid, origin="Vals.ai", url=f"{VALS}/benchmarks/{slug}", raw_model_label=label, notes=note,
                  raw_import_id=raw_id)
            n += 1
    print(f"vals: {n} results from {len(seen) - len(dead)} pages; unreachable pages: {dead or 'none'}")


# ───────────────────────── Scale SEAL
LABEL = re.compile(r"^(?P<name>.*?)(?:\s+\((?P<h>[^)]*)\))?(?:\s+(?P<eff>none|minimal|low|medium|high|xhigh|max))?$", re.I)


def scale_rows(page):
    out = []
    parts = re.split(r'(?=data-model-name="true")', page)[1:]
    for p in parts:
        m = re.match(r'data-model-name="true"[^>]*>(.*?)</p>', p, re.S)
        if not m:
            continue
        label = html.unescape(re.sub(r"<[^>]+>", "", m.group(1))).strip()
        s = re.search(r'<span class="text-ink">\s*(-?[\d.]+)\s*</span>', p)
        if not s:
            continue
        ci = re.search(r'text-neutral-600">±(?:<!-- -->)?\s*([\d.]+)', p)
        extra = re.search(r"Calib Err:.*?([\d.]+)", re.sub(r"<[^>]+>", " ", p[:1500]))
        row = dict(label=label, score=float(s.group(1)), ci=float(ci.group(1)) if ci else None,
                   calib=float(extra.group(1)) if extra else None)
        if row not in out:
            out.append(row)
    return out


def parse_label(label):
    star = label.endswith("*")
    m = LABEL.match(label.rstrip("*").strip())
    name, h, eff = m.group("name"), m.group("h"), (m.group("eff") or "").lower() or None
    if h and h.lower() in EFFORTS:
        eff, h = eff or h.lower(), None
    elif h and h.lower() in VARIANTS:
        name, h = f"{name} {h}", None
    return name.strip(), (re.sub(r"[\s-]+", "_", h.strip().lower()) if h else None), eff, star


def import_scale(R):
    src = "scale_seal"; sid = R.src_id(src); n = 0; dead = []
    for slug, (title, ver, cat, hib, tabs) in SCALE_BOARDS.items():
        variants = [(None, None)] if not tabs else list(tabs.items())
        for tab, sub in variants:
            url = f"{SCALE}/{slug}" + (f"?tab={tab}" if tab else "")
            try:
                page = get(url)
            except Exception:
                dead.append(url); continue
            rows = scale_rows(page)
            if not rows:
                continue
            bname, bver, subset = title, ver, sub
            if slug == "swe-atlas":
                (bname, bver), subset = sub, None
            raw_id = R.raw(src, slug + (f"#{tab}" if tab else ""), rows)
            vals = [r["score"] for r in rows]
            rk, of = ranks(vals, bool(hib))
            bid = None
            for r, k in zip(rows, rk):
                name, harness, eff, star = parse_label(r["label"])
                hit = R.resolve(src, name, eff)
                if not hit:
                    continue
                if bid is None:
                    bid = R.bench(src, slug, bname, bver, default_metric="score", scale=100.0, category=cat,
                                  higher_is_better=hib, url=f"{SCALE}/{slug}")
                mid, ck, eff2, var = hit
                note = f"Scale {title}" + (f" [{tab}]" if tab else "")
                if r["ci"] is not None:
                    note += f"; +/-{r['ci']} as published"
                if r["calib"] is not None:
                    note += f"; calibration error {r['calib']}"
                if star:
                    note += "; marked * on the leaderboard"
                R.add(src, model_id=mid, benchmark_id=bid, subset=subset, metric="score", value=r["score"], value_pct=r["score"],
                      ci95=r["ci"], rank=k, rank_of=of, checkpoint=ck, variant=var, reasoning_effort=eff2, harness=harness,
                      source_kind="leaderboard" if star else "independent_run", trust_tier="B", source_id=sid,
                      origin="Scale Labs SEAL", url=url, raw_model_label=r["label"], notes=note, raw_import_id=raw_id)
                n += 1
    print(f"scale: {n} results; unreachable pages: {dead or 'none'}")


# ───────────────────────── LiveBench
def import_livebench(R):
    import csv, io
    src = "livebench"; sid = R.src_id(src)
    try:
        table = get(f"{LB}/v1/table_{LB_RELEASE}.csv")
        cats = json.loads(get(f"{LB}/v1/categories_{LB_RELEASE}.json"))
    except Exception as e:
        print(f"livebench: unreachable ({e})"); return
    try:
        cost = {r["model"]: r for r in csv.DictReader(io.StringIO(get(f"{LB}/v1/cost_{LB_RELEASE}.csv")))}
    except Exception:
        cost = {}
    rows = list(csv.DictReader(io.StringIO(table)))
    raw_id = R.raw(src, f"table_{LB_RELEASE}.csv", {"table": table, "categories": cats})
    tasks = [t for ts in cats.values() for t in ts]
    # subset -> value per model row
    data = []
    for r in rows:
        v = {t: fnum(r.get(t)) for t in tasks}
        for c, ts in cats.items():
            xs = [v[t] for t in ts]
            v[c] = sum(xs) / len(xs) if all(x is not None for x in xs) else None
        cv = [v[c] for c in cats]
        v[None] = sum(cv) / len(cv) if all(x is not None for x in cv) else None
        data.append((r["model"], v))
    bid = None; n = 0
    for subset in [None] + list(cats) + tasks:
        vals = [v[subset] for _, v in data]
        rk, of = ranks(vals)
        for (label, v), k in zip(data, rk):
            if v[subset] is None:
                continue
            hit = R.resolve(src, label)
            if not hit:
                continue
            if bid is None:
                bid = R.bench(src, "table.csv", "LiveBench", None, default_metric="score", scale=100.0, category="general",
                              url=LB)
            mid, ck, eff, var = hit
            c = cost.get(label) if subset is None else None
            R.add(src, model_id=mid, benchmark_id=bid, subset=subset, metric="score", value=v[subset], value_pct=v[subset],
                  rank=k, rank_of=of, checkpoint=ck, variant=var, reasoning_effort=eff,
                  mean_output_tokens=fnum(c and c.get("avg_output_tokens")), mean_cost_usd=fnum(c and c.get("cost_per_question")),
                  source_kind="independent_run", trust_tier="B", source_id=sid, origin="LiveBench", url=LB,
                  raw_model_label=label,
                  notes=f"LiveBench v1 table {LB_RELEASE}; " + ("global average = mean of category means" if subset is None
                        else "category mean" if subset in cats else "task score"), raw_import_id=raw_id)
            n += 1
    print(f"livebench: {n} results")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("db"); ap.add_argument("--sources", default="vals,livebench", help="scale is opt-in: scale-labs-seal (import_more.py) already covers those boards")
    a = ap.parse_args()
    db = pgdb.connect(a.db, timeout=900)
    chosen = a.sources.split(",")
    names = {"vals": "vals_ai", "scale": "scale_seal", "livebench": "livebench"}
    for nm, (prio, url, notes) in SOURCES.items():
        db.execute("INSERT OR IGNORE INTO sources(name, base_url, priority, license, default_trust_tier, cost, notes) VALUES (?,?,?,NULL,'B','free',?)",
                   (nm, url, prio, notes))
    R = Registry(db)
    for s in chosen:                                  # idempotent: only our own sources' rows
        sid = R.src_id(names[s])
        for t in ("eval_results", "model_aliases", "benchmark_aliases"):
            db.execute(f"DELETE FROM {t} WHERE source_id=?", (sid,))
    for s, fn in (("vals", import_vals), ("scale", import_scale), ("livebench", import_livebench)):
        if s in chosen:
            fn(R)
            db.commit()
    for s, ids in R.matched.items():
        print(f"{s}: {R.counts.get(s, 0)} rows, {len(ids)} models matched")
    db.commit()


if __name__ == "__main__":
    main()
