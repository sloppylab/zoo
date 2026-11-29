#!/usr/bin/env python3
"""Guards on eval data. usage: python3 -I py/check_evals.py registry.db   exit 1 on hard errors (build.sh runs it after apply_bench_identity.py)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys
db = pgdb.connect(sys.argv[1])
HARD = {
 "value_pct outside 0-100": "SELECT count(*) FROM eval_results WHERE value_pct<0 OR value_pct>100",
 "results on a merged benchmark": "SELECT count(*) FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id WHERE b.merged_into IS NOT NULL",
 "results without source": "SELECT count(*) FROM eval_results WHERE source_id IS NULL",
 "results without model": "SELECT count(*) FROM eval_results WHERE model_id IS NULL OR model_id NOT IN (SELECT id FROM models)",
 "merge chains (merged_into -> merged)": "SELECT count(*) FROM benchmarks a JOIN benchmarks b ON b.id=a.merged_into WHERE b.merged_into IS NOT NULL",
}
SOFT = {
 "exact duplicates (dup_of set)": "SELECT count(*) FROM eval_results WHERE dup_of IS NOT NULL",
 "aggregator mirrors (mirror_of set)": "SELECT count(*) FROM eval_results WHERE mirror_of IS NOT NULL",
 "no value_pct (rating or missing)": "SELECT count(*) FROM eval_results WHERE value_pct IS NULL",
 "harness unknown": "SELECT count(*) FROM eval_results WHERE harness IS NULL",
 "n_shot filled": "SELECT count(*) FROM eval_results WHERE n_shot IS NOT NULL",
 "result-bearing benchmarks without a card": "SELECT count(DISTINCT benchmark_id) FROM eval_results WHERE benchmark_id NOT IN (SELECT benchmark_id FROM benchmark_info)",
 "names still looking like HF ids (org/name)": "SELECT count(DISTINCT b.id) FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id WHERE b.name LIKE '%/%'",
 "versioned clones (same name, >1 version, one NULL)": "SELECT count(*) FROM (SELECT lower(name) FROM benchmarks WHERE merged_into IS NULL AND id IN (SELECT benchmark_id FROM eval_results) GROUP BY 1 HAVING count(*)>1 AND sum(version IS NULL)>0)",
}
bad = 0
for k, q in HARD.items():
    n = db.execute(q).fetchone()[0]; bad += n > 0; print(f"{'ERROR' if n else 'ok   '} {n:7} {k}")
for k, q in SOFT.items(): print(f"info  {db.execute(q).fetchone()[0]:7} {k}")
sys.exit(1 if bad else 0)
