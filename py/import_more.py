#!/usr/bin/env python3
"""Import additional independent benchmark leaderboards into registry.db.

usage: python3 -I py/import_more.py registry.db [--sources arcprize,matharena,scale]

Sources (all free, scraped from the public sites; own sources' rows are deleted + re-inserted):
  arcprize-leaderboard  arcprize.org/leaderboard (ARC-AGI-1/2/3 semi-private, verified by ARC Prize) -> tier A.
                        Rows already present from epoch_benchmarks (same model, benchmark, effort) are skipped.
  matharena             matharena.ai per-competition tables (MathArena team runs all models itself) -> tier A.
  scale-labs-seal       labs.scale.com/leaderboard/<board> (Scale AI SEAL private-set evals) -> tier A.
Checked, nothing new for registry models: HF benchmark:official dataset leaderboards (/api/datasets/<id>/leaderboard)
are the same eval-results already imported as hf_eval_results. Unreachable: Kaggle benchmarks (reCAPTCHA),
OpenCompass (JS app, no open API), lastexam.ai (static page, no table).
Only rows whose model label resolves to an existing registry model are stored (no models added).
Conventions copied from import_benchmarks.py / import_tbench.py; benchmark rows are reused case-insensitively.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, hashlib, html, json, re, pgdb, urllib.request
from concurrent.futures import ThreadPoolExecutor

UA = {"User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36"}
EFFORTS = {"none", "minimal", "low", "medium", "high", "xhigh", "max", "unknown", "default"}
VARIANTS = {"base", "instruct", "thinking", "non-thinking", "chat", "fp8", "bf16"}
LABEL_FIX = {"inkling-small-2": "inkling-2-small", "inkling-mini-2": "inkling-2-mini", "qwen3.6-35b": "qwen3.6-35b-a3b",
             "glm-5.3-flash-2": "glm-5.3-flash"}


def get(url, tries=3):
    import time
    for i in range(tries):
        try:
            return urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60).read().decode("utf-8", "ignore")
        except Exception:
            if i == tries - 1:
                raise
            time.sleep(2 ** i * 2)


def norm(label):
    s = re.sub(r"[()\[\],*]", " ", label.lower().strip())
    s = re.sub(r"[\s_/]+", "-", s)
    return re.sub(r"-+", "-", s).strip("-")


def flight(page):
    chunks = re.findall(r'self\.__next_f\.push\(\[1,"((?:[^"\\]|\\.)*)"\]\)', page)
    return "".join(json.loads('"' + c + '"') for c in chunks)


class Registry:
    def __init__(self, db, src, name, base, prio, tier, notes):
        self.db = db
        db.execute("""INSERT OR IGNORE INTO sources(name, base_url, priority, license, default_trust_tier, cost, notes)
                      VALUES (?,?,?,?,?,?,?)""", (name, base, prio, None, tier, "free", notes))
        self.sid = db.execute("SELECT id FROM sources WHERE name=?", (name,)).fetchone()[0]
        self.slugs = {sl: mid for mid, sl in db.execute("SELECT id, slug FROM models")}
        self.release = {i: d for i, d in db.execute("SELECT id, release_date FROM models WHERE release_date IS NOT NULL")}
        for t in ("eval_results", "raw_imports"):
            db.execute(f"DELETE FROM {t} WHERE source_id=?", (self.sid,))
        db.execute("DELETE FROM model_aliases WHERE source_id=?", (self.sid,))
        db.execute("DELETE FROM benchmark_aliases WHERE source_id=?", (self.sid,))

    def resolve(self, label, effort=None, alias=None):
        n = norm(label)
        n = LABEL_FIX.get(n, n)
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
                        (self.sid, alias or (f"{label}_{effort}" if effort else label), mid, ck, eff, var))
        return mid, ck, eff, var

    def bench(self, alias, name, version=None, **meta):
        row = self.db.execute("SELECT id FROM benchmarks WHERE lower(name)=lower(?) AND version IS ? AND subset IS NULL",
                              (name, version)).fetchone()
        if not row:
            cols = ["name", "version"] + list(meta)
            self.db.execute(f"INSERT INTO benchmarks({','.join(cols)}) VALUES ({','.join('?'*len(cols))})", [name, version] + list(meta.values()))
            row = self.db.execute("SELECT last_insert_rowid()").fetchone()
        self.db.execute("INSERT OR REPLACE INTO benchmark_aliases VALUES (?,?,?)", (self.sid, alias, row[0]))
        return row[0]

    def raw(self, ext_id, payload):
        body = json.dumps(payload, sort_keys=True)
        h = hashlib.sha256(body.encode()).hexdigest()
        self.db.execute("INSERT OR IGNORE INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES (?,?,?,?)",
                        (self.sid, ext_id, body, h))
        return self.db.execute("SELECT id FROM raw_imports WHERE payload_sha256=? AND source_id=?", (h, self.sid)).fetchone()[0]

    def add(self, **r):
        r["source_id"] = self.sid
        cols = list(r)
        self.db.execute(f"INSERT INTO eval_results({','.join(cols)}) VALUES ({','.join('?'*len(cols))})", list(r.values()))


# ───────────────────────── ARC Prize
ARC_URL = "https://arcprize.org/leaderboard"
ARC_DS = {"v1_Semi_Private": ("ARC-AGI", "ARC-AGI-1 semi-private"), "v2_Semi_Private": ("ARC-AGI-2", "ARC-AGI-2 semi-private"),
          "v3_Semi_Private": ("ARC-AGI-3", "ARC-AGI-3 semi-private")}


def import_arc(db):
    R = Registry(db, None, "arcprize-leaderboard", ARC_URL, 28, "A",
                 "ARC Prize leaderboard: semi-private set scored by ARC Prize (verified); only rows missing from epoch_benchmarks added")
    s = flight(get(ARC_URL))
    i = s.index('"groups":[') + len('"groups":')
    groups, _ = json.JSONDecoder().raw_decode(s[i:])
    epoch = db.execute("SELECT id FROM sources WHERE name='epoch_benchmarks'").fetchone()[0]
    have = {(m, b, e) for m, b, e in db.execute("SELECT model_id, benchmark_id, reasoning_effort FROM eval_results WHERE source_id=?", (epoch,))}
    raw_id = R.raw("leaderboard", [{k: g[k] for k in ("name", "releaseDate", "rows")} for g in groups])
    n = skipped = 0; models = set()
    for g in groups:
        for r in g["rows"]:
            eff = (r.get("effort") or "").lower() or None
            if r["model"].get("providerId") in ("Human", "ARChitects", "Icecuber", "NVARC"):
                continue
            hit = R.resolve(g["name"], eff, alias=r["modelId"])
            if not hit:
                continue
            mid, ck, eff2, var = hit
            for ds, ev in r["evaluations"].items():
                if ds not in ARC_DS:
                    continue
                bname, bnote = ARC_DS[ds]
                bid = R.bench(ds, bname, None, default_metric="Score", category="reasoning", scale=1.0, url=ARC_URL)
                if (mid, bid, eff2) in have or ev.get("score") is None:
                    skipped += 1; continue
                v = ev["score"]
                cost = ev.get("costPerTask")
                R.add(model_id=mid, benchmark_id=bid, metric="Score", value=v, value_pct=v * 100, checkpoint=ck, variant=var,
                      reasoning_effort=eff2, mean_cost_usd=cost, eval_date=(r["model"].get("modelReleaseDate") or "")[:10] or None,
                      source_kind="leaderboard", trust_tier="A", verified=1, origin="ARC Prize leaderboard", url=ARC_URL,
                      raw_model_label=r["modelId"], raw_import_id=raw_id,
                      notes=f"{bnote}; " + (r["model"].get("notes") or "") + (f" total cost ${ev['cost']:.0f}" if ev.get("cost") else ""))
                n += 1; models.add(mid)
    print(f"arcprize-leaderboard: {n} results, {len(models)} models ({skipped} already in epoch / empty)")


# ───────────────────────── MathArena
MA = "https://matharena.ai"
# competition key -> (benchmark name, version, category)
MA_BENCH = {
    "aime--aime_2025": "AIME 2025", "aime--aime_2026": "AIME 2026", "hmmt--hmmt_feb_2025": "HMMT 2025",
    "hmmt--hmmt_feb_2026": "MathArena/hmmt_feb_2026", "hmmt--hmmt_nov_2025": "HMMT Nov 2025", "brumo--brumo_2025": "BRUMO 2025",
    "smt--smt_2025": "SMT 2025", "cmimc--cmimc_2025": "CMIMC 2025", "apex--apex_2025": "MathArena Apex",
    "apex--shortlist_2025": "MathArena Apex Shortlist", "usamo--usamo_2026": "USAMO 2026", "usamo--usamo_2025": "USAMO 2025",
    "imo--imo_2025": "IMO 2025", "putnam--putnam_2025": "Putnam 2025",
    "overall--final_answer_comps": "MathArena Final-Answer Comps", "overall--arxivmath": "MathArena ArXivMath",
    "overall--visual_math": "MathArena Visual Math", "overall--smallmath": "MathArena SmallMath",
}
MA_CKFIX = {"inkling-small-1102-rc17": ("Inkling 2 Small", "1102")}


def parse_ma(t):
    out = []
    for r in re.findall(r'<tr\s+class="model-row".*?</tr>', t, re.S):
        cfg = re.search(r'data-config="([^"]*)"', r).group(1)
        cells = [html.unescape(re.sub(r"<[^>]+>|\s+", " ", c)).strip() for c in re.findall(r"<td[^>]*>(.*?)</td>", r, re.S)]
        if len(cells) < 6:
            continue
        acc = re.match(r"([\d.]+)%\s*(?:±\s*([\d.]+)%)?", cells[3])
        if not acc:
            continue
        num = lambda x: float(re.sub(r"[^\d.]", "", x)) if re.search(r"\d", x) else None
        out.append(dict(config=cfg, rank=int(cells[0]), name=cells[1], acc=float(acc.group(1)), ci=float(acc.group(2)) if acc.group(2) else None,
                        cost=num(cells[4]), tokens=num(cells[5]), warn="⚠" in cells[1]))
    return out


def import_matharena(db):
    R = Registry(db, None, "matharena", MA, 28, "A",
                 "MathArena: models run by the MathArena team on fresh competition problems (final-answer comps, proofs, arXiv-derived); public logs")
    n = 0; models = set()
    def fetch(k):
        return k, json.loads(get(f"{MA}/competition_tables/{k}"))
    with ThreadPoolExecutor(6) as ex:
        boards = list(ex.map(fetch, MA_BENCH))
    for key, j in boards:
        rows = parse_ma(j.get("table", ""))
        if not rows:
            continue
        raw_id = R.raw(key, rows)
        bid = R.bench(key, MA_BENCH[key], None, default_metric="accuracy (%)", category="math", scale=100, url=f"{MA}/?comp={key}")
        for r in rows:
            cfg = r["config"]; tail = cfg.split("/")[-1]
            if "dsh" in tail or "qwen3.8_max" in cfg:      # different harness / model not in registry
                continue
            if tail in MA_CKFIX:
                label, ck0 = MA_CKFIX[tail]
            else:
                label, ck0 = re.sub(r"\s*\(\s*\d.*?\)", "", r["name"].replace("⚠️", "").replace("⚠", "")), None
            hit = R.resolve(label, None, alias=f"{cfg}|{r['name']}")
            if not hit:
                continue
            mid, ck, eff, var = hit
            host = re.search(r"-(openrouter|primeintellect|coreweave|crusoe)\b", tail)
            R.add(model_id=mid, benchmark_id=bid, metric="accuracy (%)", value=r["acc"], value_pct=r["acc"],
                  stderr=r["ci"] / 1.96 if r["ci"] is not None else None, ci95=r["ci"], rank=r["rank"], rank_of=len(rows),
                  checkpoint=ck0 or ck, variant=var, reasoning_effort=eff, mean_output_tokens=r["tokens"], mean_cost_usd=r["cost"],
                  source_kind="independent_run", trust_tier="A", verified=1, origin="MathArena", url=f"{MA}/?comp={key}",
                  raw_model_label=r["name"], contamination_flag=1 if r["warn"] else None, raw_import_id=raw_id,
                  notes="cost per problem per run; " + (f"hosted via {host.group(1)}; " if host else "") + (f"checkpoint {tail}" if ck0 else cfg))
            n += 1; models.add(mid)
    print(f"matharena: {n} results, {len(models)} models")


# ───────────────────────── Scale Labs SEAL
SCALE = "https://labs.scale.com/leaderboard"
# board id -> existing/canonical benchmark name (matched case-insensitively), version, category
SC_BENCH = {
    "humanitys_last_exam": ("Humanity's Last Exam", None, "knowledge", None), "humanitys_last_exam_text_only": ("Humanity's Last Exam", None, "knowledge", "text-only"),
    "hle-diamond": ("HLE Diamond", None, "knowledge", None), "swe_bench_pro": ("SWE-bench Pro", None, "coding", None),
    "swe_bench_pro_public_v2": ("SWE-bench Pro", "public-v2", "coding", None), "mcp_atlas": ("MCP Atlas", None, "agentic", None),
    "multichallenge": ("Multi-Challenge", None, "instruction_following", None), "rli": ("Remote Labor Index", None, "agentic", None),
    "sweatlas-qna": ("SWE Atlas - Codebase QnA", None, "coding", None), "sweatlas-tw": ("SWE Atlas - Test Writing", None, "coding", None),
    "sweatlas-refactoring": ("SWE Atlas - Refactoring", None, "coding", None), "enigma_eval": ("EnigmaEval", None, "reasoning", None),
    "distressbench": ("DistressBench", None, "safety", None), "drugdiscoverybench": ("DrugDiscoveryBench", None, "agentic", None),
    "hil": ("HiL-Bench", None, "agentic", None), "prbench": ("Professional Reasoning Benchmark", None, "reasoning", None),
    "fortress": ("FORTRESS", None, "safety", None), "multinrc": ("MultiNRC", None, "knowledge", None),
    "audiomc": ("AudioMultiChallenge", None, "multimodal", None), "vtb": ("VisualToolBench", None, "multimodal", None),
    "tutorbench": ("TutorBench", None, "knowledge", None), "scipredict": ("SciPredict", None, "knowledge", None),
    "mask": ("MASK", None, "safety", None), "visual_language_understanding": ("VISTA", None, "multimodal", None),
    "propensitybench": ("PropensityBench", None, "safety", None),
}
SC_LOWER_BETTER = {"fortress"}


def sc_label(model):
    m = model.strip()
    harness = None
    p = re.search(r"\(([^()]*)\)", m)
    if p and not re.search(r"effort|thinking|\d", p.group(1), re.I):
        harness = p.group(1).strip().lower(); m = m.replace(p.group(0), " ")
    m = re.sub(r"\(reasoning effort\s*=\s*(\w+)\)", r"\1", m)
    return re.sub(r"\s+", " ", m.replace("*", " ")).strip(), harness


def import_scale(db):
    R = Registry(db, None, "scale-labs-seal", SCALE, 28, "A",
                 "Scale AI Labs SEAL leaderboards: private-set evals run by Scale (independent); scores in percent, per-row harness/effort in model label")
    page = flight(get(SCALE))
    boards = {}
    for m in re.finditer(r'\{"icon":"', page):
        try:
            o, _ = json.JSONDecoder().raw_decode(page[m.start():])
        except Exception:
            continue
        if o.get("id") in SC_BENCH:
            boards[o["id"]] = o
    def fetch(b):
        return b, flight(get(f"{SCALE}/{b}"))
    with ThreadPoolExecutor(6) as ex:
        pages = dict(ex.map(fetch, boards))
    n = 0; models = set()
    for b, o in boards.items():
        rows = {}
        for m in re.finditer(r'\{"model":"', pages[b]):
            try:
                x, _ = json.JSONDecoder().raw_decode(pages[b][m.start():])
            except Exception:
                continue
            if "score" in x and x.get("score") is not None:
                rows[(x["model"], x.get("version"))] = x
        rows = list(rows.values())
        if not rows:
            continue
        name, ver, cat, subset = SC_BENCH[b]
        raw_id = R.raw(b, rows)
        bid = R.bench(b, name, ver, default_metric="score (%)", category=cat, scale=100, url=f"{SCALE}/{b}",
                      higher_is_better=0 if b in SC_LOWER_BETTER else 1)
        for x in rows:
            label, harness = sc_label(x["model"])
            if x.get("deprecated") and False:
                continue
            hit = R.resolve(label, None, alias=x["model"].strip())
            if not hit:
                continue
            mid, ck, eff, var = hit
            ci = x.get("confidenceInterval_upper")
            R.add(model_id=mid, benchmark_id=bid, subset=subset, metric="score (%)", value=x["score"], value_pct=x["score"],
                  ci95=ci, rank=x.get("rank"), rank_of=len(rows), checkpoint=ck, variant=var, reasoning_effort=eff, harness=harness,
                  eval_date=(x.get("createdAt") or "")[:10] or None, source_kind="independent_run", trust_tier="A", verified=1,
                  origin="Scale AI SEAL leaderboard", url=f"{SCALE}/{b}", raw_model_label=x["model"].strip(), raw_import_id=raw_id,
                  contamination_flag=1 if x.get("contaminationMessage") else None,
                  notes=(f"board: {o['name']}; " + ("lower is better; " if b in SC_LOWER_BETTER else "") + (x.get("version") or "")).strip("; "))
            n += 1; models.add(mid)
    print(f"scale-labs-seal: {n} results, {len(models)} models, {len(boards)} boards")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("db"); ap.add_argument("--sources", default="arcprize,matharena,scale")
    a = ap.parse_args()
    db = pgdb.connect(a.db, timeout=900)
    chosen = a.sources.split(",")
    if "arcprize" in chosen: import_arc(db)
    if "matharena" in chosen: import_matharena(db)
    if "scale" in chosen: import_scale(db)
    db.commit()


if __name__ == "__main__":
    main()
