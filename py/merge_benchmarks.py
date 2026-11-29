"""Merge duplicate benchmark rows (same test, different spelling) and normalise names. Idempotent. usage: python3 -I py/merge_benchmarks.py registry.db
Different VERSIONS (Terminal-Bench 2.0 vs 4.1, DeepSWE 1.1) stay separate on purpose: scores are not comparable across versions."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys
db = pgdb.connect(sys.argv[1], timeout=900)
RENAME = {"SWE-bench/SWE-bench_Verified": "SWE-bench Verified", "SWE-bench/SWE-bench_Multilingual": "SWE-bench Multilingual",
          "SWE-bench/SWE-bench_Multimodal": "SWE-bench Multimodal", "frontiercode 2 0": "FrontierCode 2.0", "FrontierCode 1.1": "FrontierCode 1.1"}
# (duplicate name -> canonical name); resolved by name so it is idempotent
MERGE = {"deepswe": "DeepSWE", "scicode": "SciCode", "frontiercode": "FrontierCode", "hle": "Humanity's Last Exam",
         "swe bench verified": "SWE-bench Verified", "ScaleAI/SWE-bench_Pro": "SWE-bench Pro",
         "harborframework/terminal-bench-2.0": "Terminal-Bench 2.0", "terminal bench science": "Terminal-Bench-Science 0.1",
         "harborframework/terminal-bench-science": "Terminal-Bench-Science 0.1", "JobBench": "Job Bench", "critpt": "CritPt"}
bid = lambda n: (db.execute("SELECT id FROM benchmarks WHERE name=? AND version IS NULL AND subset IS NULL", (n,)).fetchone() or [None])[0]
for old, new in RENAME.items():
    i = bid(old)
    if i and not bid(new): db.execute("UPDATE benchmarks SET name=? WHERE id=?", (new, i))
n = 0
for old, new in MERGE.items():
    o = bid(old); d = bid(new)
    if o is None: continue
    if d is None: db.execute("UPDATE benchmarks SET name=? WHERE id=?", (new, o)); continue
    if o == d: continue
    n += db.execute("UPDATE eval_results SET benchmark_id=? WHERE benchmark_id=?", (d, o)).rowcount
    db.execute("DELETE FROM benchmark_aliases WHERE benchmark_id=? AND (source_id,alias) IN (SELECT source_id,alias FROM benchmark_aliases WHERE benchmark_id=?)", (o, d))
    db.execute("UPDATE benchmark_aliases SET benchmark_id=? WHERE benchmark_id=?", (d, o))
    db.execute("DELETE FROM benchmarks WHERE id=?", (o,))
db.commit(); print("rows remapped:", n, "benchmarks now:", db.execute("SELECT count(*) FROM benchmarks").fetchone()[0])
