#!/usr/bin/env python3
"""Benchmark evolution across several registry models (columns), same source/conditions as compare.py section 10.

usage: python3 py/evolution.py slug1 slug2 slug3 ...   (order = columns, oldest first)
Each cell: best score per (benchmark, source, tools); '·' = not measured; Δ = last column minus first, where both exist.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import os, pgdb, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
db = pgdb.connect(os.path.join(ROOT, "registry.db"))
slugs = sys.argv[1:]
if len(slugs) < 2:
    sys.exit(__doc__)
ms = [db.execute("SELECT id, name, release_date FROM models WHERE slug=?", (s,)).fetchone() or sys.exit(f"unknown {s}") for s in slugs]
q = """WITH best AS (
         SELECT e.model_id, e.trust_tier, s.name src, b.name||coalesce(' '||b.version,'')||CASE WHEN e.tools=1 THEN ' w/ tools' ELSE '' END bench,
                coalesce(e.value_pct, e.value) v, e.reasoning_effort eff,
                row_number() OVER (PARTITION BY e.model_id, e.benchmark_id, coalesce(e.subset,''), e.source_id, coalesce(e.tools,0) ORDER BY e.value DESC) rn
         FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id JOIN sources s ON s.id=e.source_id
         WHERE e.checkpoint IS NULL AND (e.subset IS NULL OR e.subset='overall'))
       SELECT trust_tier, src, bench, model_id, v, eff FROM best WHERE rn=1 AND model_id IN (%s)""" % ",".join("?" * len(ms))
cells = {}
for t, src, bench, mid, v, eff in db.execute(q, [m[0] for m in ms]):
    cells.setdefault((t, src, bench), {})[mid] = (v, eff)
sm = lambda v: f"{v:.3f}" if abs(v) < 5 else f"{v:.1f}"
hdr = ["tier", "benchmark"] + [f"{m[1].replace('DeepSeek-','')} ({m[2]})" for m in ms] + ["Δ first→last"]
rows = []
for (t, src, bench), d in sorted(cells.items()):
    if sum(1 for m in ms if m[0] in d) < 2:
        continue
    vals = [f"{sm(d[m[0]][0])}{' ('+d[m[0]][1]+')' if d[m[0]][1] else ''}" if m[0] in d else "·" for m in ms]
    f, l = d.get(ms[0][0]), d.get(ms[-1][0])
    rows.append([t, bench[:30]] + vals + [f"{l[0]-f[0]:+.1f}" if f and l else ""])
w = [max(len(h), *(len(r[i]) for r in rows)) for i, h in enumerate(hdr)]
print("  ".join(f"{h:<{x}}" for h, x in zip(hdr, w))); print("  ".join("─" * x for x in w))
for r in rows: print("  ".join(f"{c:<{x}}" for c, x in zip(r, w)))
