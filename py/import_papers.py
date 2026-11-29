#!/usr/bin/env python3
"""Load paper / tech-report benchmark tables (data/research/paper_tables/*.json, format in FORMAT.md) into eval_results.
usage: python3 -I py/import_papers.py registry.db [dir]      idempotent: replaces all 'paper_tables' rows.
Own-model columns -> source_kind self_reported, tier C. Competitor columns -> 'third_party_paper', tier B (the vendor ran someone else's model).
Models are matched by hf_repo (external_ids, case-insensitive), then by label via import_benchmarks.Registry.resolve. Never creates models."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glob, json, os, re, pgdb, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from import_benchmarks import Registry
db = pgdb.connect(sys.argv[1], timeout=900); d = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data", "research", "paper_tables")
SRC = "paper_tables"
db.execute("INSERT OR IGNORE INTO sources(name,base_url,priority,default_trust_tier,cost,notes) VALUES (?,?,?,?,?,?)",
           (SRC, "https://arxiv.org", 55, "C", "free", "Benchmark tables from technical reports, numbers as printed; competitor columns are third-party runs in the vendor's harness"))
R = Registry(db); sid = R.src.get(SRC) or db.execute("SELECT id FROM sources WHERE name=?", (SRC,)).fetchone()[0]; R.src[SRC] = sid
db.execute("DELETE FROM eval_results WHERE source_id=?", (sid,))
repo = {r.lower(): m for r, m in db.execute("SELECT external_id, model_id FROM external_ids WHERE external_id LIKE '%/%' AND external_id NOT LIKE '%#%'")}
n = un = 0; unmatched = {}
for f in sorted(glob.glob(os.path.join(d, "*.json"))):
    j = json.load(open(f)); p = j["paper"]; own = {x.lower() for x in p.get("own_models") or []}
    raw = R.raw(SRC, "paper:" + os.path.basename(f), j)
    for t in j.get("tables", []):
        pr = t.get("protocol") or {}
        vals = [r.get("value") for r in t["rows"] if isinstance(r.get("value"), (int, float))]
        frac = bool(vals) and max(vals) <= 1.0                               # whole table printed as fractions
        for r in t["rows"]:
            v = r.get("value")
            if not isinstance(v, (int, float)): continue
            hf = (r.get("hf_repo") or "").lower(); mid = repo.get(hf)
            if mid is None:
                res = R.resolve(SRC, r["model"])
                mid = res[0] if res and res[1] is None and res[3] is None else None   # a dated/variant label is a different checkpoint: skip
            if mid is None:
                unmatched[r.get("hf_repo") or r["model"]] = unmatched.get(r.get("hf_repo") or r["model"], 0) + 1; un += 1; continue
            is_own = hf in own if hf else False
            metric = r.get("metric") or pr.get("metric")
            bid = R.bench(SRC, r["benchmark"], r["benchmark"].strip())
            R.add(model_id=mid, benchmark_id=bid, subset=r.get("subset"), metric=metric, value=v,
                  value_pct=v * 100 if frac else (v if 0 <= v <= 100 else None),
                  harness=pr.get("harness"), n_shot=r.get("n_shot") if r.get("n_shot") is not None else pr.get("n_shot"),
                  cot=r.get("cot") if r.get("cot") is not None else pr.get("cot"), prompt_format=pr.get("prompt_format"),
                  reasoning_effort=pr.get("reasoning_effort"), eval_date=p.get("date"),
                  source_kind="self_reported" if is_own else "third_party_paper", trust_tier="C" if is_own else "B",
                  source_id=sid, origin=f"{p.get('title')} {t.get('ref') or ''}".strip(), url=p.get("url"), raw_model_label=r["model"],
                  notes=r.get("notes") or t.get("source_quote"), raw_import_id=raw)
            n += 1
db.commit()
print(f"paper_tables: {n} rows, {un} unmatched rows; top unmatched:", sorted(unmatched.items(), key=lambda x: -x[1])[:25])
