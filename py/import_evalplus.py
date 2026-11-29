#!/usr/bin/env python3
"""EvalPlus leaderboard (HumanEval / HumanEval+ / MBPP / MBPP+, pass@1, greedy) -> eval_results.
usage: python3 -I py/import_evalplus.py registry.db
Source 'evalplus': https://evalplus.github.io/results.json (one file; each entry links the HF repo, used for an exact match with
external_ids hf_config; no fuzzy matching, never creates models). Same harness for every model (EvalPlus), tier B, so it can be
compared with the vendor's own README numbers (model_card_readme / model_card_tables / paper_tables): divergence is kept, not merged.
Idempotent: replaces only this source's rows. Public results; the repo is Apache-2.0, the JSON carries no licence -> sources.license NULL."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, json, re
from import_benchmarks import get, Registry
URL = "https://evalplus.github.io/results.json"
SRC = "evalplus"
BENCH = {"humaneval": "HumanEval", "humaneval+": "HumanEval+", "mbpp": "MBPP", "mbpp+": "MBPP+"}
db = pgdb.connect(sys.argv[1], timeout=900)
db.execute("INSERT OR IGNORE INTO sources(name,base_url,priority,license,default_trust_tier,cost,notes) VALUES (?,?,?,NULL,'B','free',?)",
           (SRC, "https://evalplus.github.io/leaderboard.html", 34, "EvalPlus leaderboard: one harness (greedy pass@1, extended tests) for all models; entries link the HF repo"))
R = Registry(db); sid = R.src[SRC]
db.execute("DELETE FROM eval_results WHERE source_id=?", (sid,))
hf = {e.lower(): m for e, m in db.execute("SELECT external_id, model_id FROM external_ids WHERE source_id=? AND external_id NOT LIKE '%#%'", (R.src["hf_config"],))}
data = get(URL); n = 0; models = set(); miss = 0
for label, d in data.items():
    m = re.search(r"huggingface\.co/([^/]+/[^/?#]+)", d.get("link") or "")
    mid = hf.get(m.group(1).lower()) if m else None
    if not mid: miss += 1; continue
    raw = R.raw(SRC, label, d)
    for k, name in BENCH.items():
        v = (d.get("pass@1") or {}).get(k)
        if v is None: continue
        row = db.execute("SELECT id FROM benchmarks WHERE name=? AND subset IS NULL ORDER BY version IS NULL DESC, id LIMIT 1", (name,)).fetchone()
        if row: bid = row[0]
        else: bid = R.bench(SRC, name, name, default_metric="pass@1", category="coding")
        db.execute("INSERT OR IGNORE INTO benchmark_aliases VALUES (?,?,?)", (sid, k, bid))
        R.add(model_id=mid, benchmark_id=bid, metric="pass@1", value=round(v / 100, 6), value_pct=v, harness="EvalPlus (greedy)", n_shot=0,
              source_kind="leaderboard", trust_tier="B", source_id=sid, origin="EvalPlus leaderboard", url="https://evalplus.github.io/leaderboard.html",
              raw_model_label=label, notes=f"prompted={d.get('prompted')}; open-data={d.get('open-data')}", raw_import_id=raw)
        n += 1; models.add(mid)
db.commit(); print(f"{SRC}: entries {len(data)}, unmatched {miss}, models {len(models)}, rows {n}")
