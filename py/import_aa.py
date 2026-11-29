#!/usr/bin/env python3
"""Import Artificial Analysis leaderboard (artificialanalysis.ai/leaderboards/models) -> eval_results.

usage: python3 -I py/import_aa.py registry.db [--html saved_page.html]
Source 'artificialanalysis': tier B, source_kind leaderboard. Page is server-rendered Next.js; the model list
is embedded as JSON ("initialModels") in the flight payload. Conventions copied from import_benchmarks.py.
Idempotent: deletes and re-inserts only this source's rows. Unmatched labels are skipped (count printed).
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import re, argparse, hashlib, json, re, pgdb, urllib.request
from datetime import date

URL = "https://artificialanalysis.ai/leaderboards/models"
UA = {"User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36"}
SRC = "artificialanalysis"
EFFORTS = {"none", "minimal", "low", "medium", "high", "xhigh", "max", "unknown", "default"}
VARIANTS = {"base", "instruct", "thinking", "non-thinking", "chat", "fp8", "bf16"}
SUFFIX_EFFORT = {"non-reasoning": "none", "non reasoning": "none", "reasoning": None}

# AA score key -> (benchmark name, version)
CANON = {
    "gpqa-diamond": ("GPQA diamond", None), "humanitys-last-exam": ("Humanity's Last Exam", None),
    "terminalbench-hard": ("Terminal-Bench Hard", None), "terminalbench-2-1": ("Terminal-Bench", "2.1"),
    "terminalbench-4-0": ("Terminal-Bench", "4.0"), "terminalbench-4-1": ("Terminal-Bench", "4.1"),
    "aime-2025": ("AIME 2025", None), "tau2-bench": ("tau2-bench", None), "ifbench": ("IFBench", None),
    "scicode": ("SciCode", None), "livecodebench": ("LiveCodeBench", None), "mmmu-pro": ("MMMU-Pro", None),
    "critpt": ("CritPt", None), "hle-diamond": ("HLE Diamond", None),
    "artificial-analysis-long-context-reasoning": ("AA-LCR", None),
    "omniscience-accuracy": ("AA-Omniscience Accuracy", None),
    "omniscience-non-hallucination": ("AA-Omniscience Non-Hallucination", None),
}


def norm(label):
    s = label.lower().strip()
    s = re.sub(r"[()\[\],]", " ", s)
    s = re.sub(r"[\s_/]+", "-", s)
    return re.sub(r"-+", "-", s).strip("-")


class Registry:
    def __init__(self, db):
        self.db = db
        self.models = sorted(db.execute("SELECT id, slug FROM models").fetchall(), key=lambda r: -len(r[1]))
        self.src = {n: i for i, n in db.execute("SELECT id, name FROM sources")}
        self.release = {i: d for i, d in db.execute("SELECT id, release_date FROM models WHERE release_date IS NOT NULL")}

    def resolve(self, source, label, effort=None):
        n = norm(label)
        slugs = {sl: mid for mid, sl in self.models}
        if not any(n.startswith(sl) for sl in slugs):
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
        if ck and f"{core}-{ck}" in slugs:
            mid, ck = slugs[f"{core}-{ck}"], None
        elif core in slugs:
            mid = slugs[core]
            rel = self.release.get(mid)
            if ck and rel and ck == rel[5:7] + rel[8:10]:
                ck = None
        if mid is None:
            return None
        self.db.execute("INSERT OR REPLACE INTO model_aliases VALUES (?,?,?,?,?,?)", (self.src[source], label, mid, ck, eff, var))
        return mid, ck, eff, var

    def bench(self, source, alias, name, version=None, subset=None, **meta):
        row = self.db.execute("SELECT id FROM benchmarks WHERE name=? AND version IS ? AND subset IS NULL", (name, version)).fetchone()
        if not row:
            cols = ["name", "version"] + list(meta)
            self.db.execute(f"INSERT INTO benchmarks({','.join(cols)}) VALUES ({','.join('?'*len(cols))})", [name, version] + list(meta.values()))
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
        cols = list(r)
        self.db.execute(f"INSERT INTO eval_results({','.join(cols)}) VALUES ({','.join('?'*len(cols))})", list(r.values()))


def ranks(values):
    vs = sorted([v for v in values if v is not None], reverse=True)
    return [vs.index(v) + 1 if v is not None else None for v in values], len(vs)


def load_models(html):
    chunks = [json.loads(m.group(1)) for m in re.finditer(r'self\.__next_f\.push\(\[1,(".*?")\]\)</script>', html, re.S)]
    s = "".join(chunks)
    i = s.find('"initialModels":')
    if i < 0:
        raise SystemExit("initialModels not found in page")
    arr, _ = json.JSONDecoder().raw_decode(s[i + len('"initialModels":'):])
    return arr


def label_of(m):
    """'DeepSeek V4 Pro 0813 (Non-reasoning)' -> 'DeepSeek V4 Pro 0813 none' so norm()/resolve() see an effort token."""
    name, suf = m["name"], (m.get("suffix") or "")
    if suf and name.endswith(f"({suf})"):
        base = name[: -len(suf) - 2].strip()
        suf2 = re.sub(r",?\s*default fallback", "", suf, flags=re.I).strip(", ")      # "High, Default Fallback" -> "High"
        e = SUFFIX_EFFORT.get(suf2.lower(), suf2.lower())
        return f"{base} {e}" if e else base
    return name


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("db"); ap.add_argument("--html")
    a = ap.parse_args()
    if a.html:
        html = open(a.html, encoding="utf-8").read()
    else:
        with urllib.request.urlopen(urllib.request.Request(URL, headers=UA), timeout=120) as r:
            html = r.read().decode("utf-8")
    models = load_models(html)
    db = pgdb.connect(a.db, timeout=900)
    db.execute("INSERT OR IGNORE INTO sources(name,base_url,priority,license,default_trust_tier,cost,notes) VALUES (?,?,?,?,?,?,?)",
               (SRC, URL, 28, None, "B", "free", "Artificial Analysis leaderboard: independent evals; Intelligence Index with cost per task"))
    R = Registry(db); sid = R.src[SRC] if SRC in R.src else db.execute("SELECT id FROM sources WHERE name=?", (SRC,)).fetchone()[0]
    R.src[SRC] = sid
    db.execute("DELETE FROM eval_results WHERE source_id=?", (sid,))
    db.execute("DELETE FROM model_aliases WHERE source_id=?", (sid,))
    db.execute("DELETE FROM raw_imports WHERE source_id=? AND id NOT IN (SELECT raw_import_id FROM eval_results WHERE raw_import_id IS NOT NULL)", (sid,))
    raw_id = R.raw(SRC, "leaderboards/models#initialModels", models)
    today = date.today().isoformat()

    # metric key -> (value getter, benchmark meta)
    metrics = {"intelligence-index": ("AA Intelligence Index", None, "index", lambda m: m.get("intelligenceIndex"), False),
               "omniscience-index": ("AA-Omniscience Index", None, "index", lambda m: m.get("omniscience"), False)}
    keys = sorted({k for m in models for k in m["scores"]})
    for k in keys:
        name, ver = CANON.get(k, (k.replace("-", " "), None))
        metrics[k] = (name, ver, "score", (lambda kk: lambda m: m["scores"].get(kk))(k), True)

    labels = {id(m): label_of(m) for m in models}
    hits = {id(m): R.resolve(SRC, labels[id(m)]) for m in models}
    unmatched = sorted({m["name"] for m in models if not hits[id(m)]})
    n = 0
    for k, (bname, ver, metric, getter, frac) in metrics.items():
        vals = [getter(m) for m in models]
        if all(v is None for v in vals):
            continue
        rk, of = ranks(vals)
        bid = R.bench(SRC, k, bname, ver, None, default_metric=metric, scale=1.0 if frac else None,
                      category="aggregate" if not frac else None, url=URL)
        for m, v, r in zip(models, vals, rk):
            hit = hits[id(m)]
            if v is None or not hit:
                continue
            mid, ck, eff, var = hit
            idx = k == "intelligence-index"
            R.add(model_id=mid, benchmark_id=bid, metric=metric, value=v, value_pct=v * 100 if frac else None,
                  rank=r, rank_of=of, checkpoint=ck, variant=var, reasoning_effort=eff,
                  mean_cost_usd=m.get("intelligenceIndexCostPerTask") if idx else None,
                  eval_date=today, source_kind="leaderboard", trust_tier="B", source_id=sid, origin="Artificial Analysis",
                  url=URL, raw_model_label=m["name"],
                  notes="cost = USD per Intelligence Index run-task (AA intelligenceIndexCostPerTask)" if idx and m.get("intelligenceIndexCostPerTask") is not None else None,
                  raw_import_id=raw_id)
            n += 1
    db.commit()
    print(f"artificialanalysis: {n} results; {sum(1 for m in models if hits[id(m)])}/{len(models)} AA entries matched; "
          f"{len(unmatched)} unmatched labels skipped")


if __name__ == "__main__":
    main()
