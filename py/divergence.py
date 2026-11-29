#!/usr/bin/env python3
"""Cross-source divergence of published benchmark results.  usage: python3 -I py/divergence.py registry.db [--min-spread 0] > reports/divergence_report.txt
Compares, for every (model, benchmark, subset), the values different sources publish. Uses clean rows only
(no exact duplicates, no aggregator mirrors, value_pct 0-100). Writes tables:
  eval_divergence     one row per (model, benchmark, subset) with >=2 sources: spread, vendor-vs-independent gap, likely cause
  source_bias         per source: mean signed deviation from the other sources' median on shared items (+ = reports higher)
  benchmark_agreement per benchmark: median spread across models, n pairs (how much can you trust one number)
Cause tags (first that applies): identical_copy (all sources print the same number: one origin, copied; excluded from agreement stats), same_protocol (strict protocol_key match -> a real disagreement), effort_mismatch, harness_or_scaffold, vendor_vs_independent, unknown."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, pgdb, statistics as st, sys
db = pgdb.connect(sys.argv[1], timeout=900)
rows = db.execute("""SELECT e.model_id, m.slug, e.benchmark_id, b.name||coalesce(' '||b.version,''), coalesce(e.subset,''), s.name, e.source_kind, e.value_pct,
    e.reasoning_effort, e.harness, e.protocol_key, e.id, e.url
  FROM eval_results e JOIN models m ON m.id=e.model_id JOIN benchmarks b ON b.id=e.benchmark_id JOIN sources s ON s.id=e.source_id
  WHERE e.dup_of IS NULL AND e.mirror_of IS NULL AND e.qa_flag IS NULL AND e.value_pct BETWEEN 0 AND 100 AND s.name<>'lmarena'""").fetchall()
# a paper's own-model columns vs its competitor columns are different kinds of evidence: split them into two pseudo-sources
rows = [r[:5] + ((r[5] + (":own" if r[6] == "self_reported" else ":competitor")) if r[5] == "paper_tables" else r[5],) + r[6:] for r in rows]
g = {}
for r in rows: g.setdefault((r[0], r[2], r[4]), []).append(r)
db.executescript("""DROP TABLE IF EXISTS eval_divergence; DROP TABLE IF EXISTS source_bias; DROP TABLE IF EXISTS benchmark_agreement;
CREATE TABLE eval_divergence(model_id INTEGER, benchmark_id INTEGER, subset TEXT, n_sources INTEGER, n_rows INTEGER, min_pct REAL, max_pct REAL, spread REAL,
  min_src TEXT, max_src TEXT, vendor_pct REAL, indep_pct REAL, vendor_gap REAL, strict_spread REAL, cause TEXT, detail TEXT, PRIMARY KEY(model_id,benchmark_id,subset));
CREATE TABLE source_bias(source TEXT PRIMARY KEY, n_items INTEGER, mean_dev REAL, median_dev REAL, mean_abs_dev REAL, n_above INTEGER, n_below INTEGER);
CREATE TABLE benchmark_agreement(benchmark_id INTEGER PRIMARY KEY, n_items INTEGER, median_spread REAL, max_spread REAL, mean_vendor_gap REAL, n_vendor_pairs INTEGER);""")
dev = {}; out = []
for (mid, bid, sub), rs in g.items():
    srcs = {}
    for r in rs: srcs.setdefault(r[5], []).append(r)
    if len(srcs) < 2: continue
    # per source headline = its best value (what a leaderboard reader sees), remember the conditions behind it
    best = {s: max(v, key=lambda r: r[7]) for s, v in srcs.items()}
    vals = {s: r[7] for s, r in best.items()}
    lo, hi = min(vals, key=vals.get), max(vals, key=vals.get)
    vend = [r[7] for r in rs if r[6] == "self_reported"]; ind = [r[7] for r in rs if r[6] != "self_reported"]
    vp = max(vend) if vend else None; ip = st.median(ind) if ind else None
    gap = round(vp - ip, 2) if vp is not None and ip is not None else None
    # strict: same protocol_key seen in >=2 sources
    pk = {}
    for r in rs: pk.setdefault(r[10], {}).setdefault(r[5], r[7])
    strict = [max(d.values()) - min(d.values()) for d in pk.values() if len(d) > 1 and not d.keys() == {None}]
    strict_spread = round(max(strict), 2) if strict else None
    effs = {best[s][8] for s in (lo, hi)}; hs = {best[s][9] for s in (lo, hi)}
    cause = ("identical_copy" if vals[hi] - vals[lo] <= 0.05 else
             "same_protocol" if strict_spread is not None and strict_spread >= 0.5 * (vals[hi] - vals[lo]) else
             "effort_mismatch" if len(effs) > 1 and None not in effs else
             "vendor_vs_independent" if {best[lo][6] == "self_reported", best[hi][6] == "self_reported"} == {True, False} else
             "harness_or_scaffold" if len(hs) > 1 else "unknown")
    detail = {s: {"pct": r[7], "effort": r[8], "harness": r[9], "kind": r[6], "url": r[12]} for s, r in best.items()}
    out.append((mid, bid, sub, len(srcs), len(rs), vals[lo], vals[hi], round(vals[hi] - vals[lo], 2), lo, hi, vp, ip, gap, strict_spread, cause, json.dumps(detail)))
    med = st.median(vals.values())
    for s, v in vals.items():
        others = [x for k, x in vals.items() if k != s]
        if cause != "identical_copy": dev.setdefault(s, []).append(v - st.median(others))
db.executemany("INSERT INTO eval_divergence VALUES (" + ",".join("?" * 16) + ")", out)
db.executemany("INSERT INTO source_bias VALUES (?,?,?,?,?,?,?)", [(s, len(d), round(st.mean(d), 2), round(st.median(d), 2), round(st.mean(map(abs, d)), 2),
               sum(x > 1 for x in d), sum(x < -1 for x in d)) for s, d in dev.items()])
db.execute("""INSERT INTO benchmark_agreement SELECT benchmark_id, count(*), NULL, max(spread), avg(vendor_gap), count(vendor_gap) FROM eval_divergence WHERE cause<>'identical_copy' GROUP BY benchmark_id""")
for b, in db.execute("SELECT benchmark_id FROM benchmark_agreement").fetchall():
    db.execute("UPDATE benchmark_agreement SET median_spread=? WHERE benchmark_id=?", (st.median([x for (x,) in db.execute("SELECT spread FROM eval_divergence WHERE benchmark_id=? AND cause<>'identical_copy'", (b,))]), b))
db.commit()
P = lambda q, *a: db.execute(q, a).fetchall()
print(f"# Cross-source divergence of published benchmark results\n{len(out)} (model, benchmark, subset) items published by >=2 sources (clean rows; mirrors and duplicates removed; LMArena excluded)\n")
ncopy = sum(o[14] == "identical_copy" for o in out)
print(f"{ncopy} items print the identical number everywhere (one origin copied) -> excluded below; {len(out) - ncopy} items with independent numbers\n")
print("## Spread distribution over independent items (points, max-min across sources)")
sp = sorted(o[7] for o in out if o[14] != "identical_copy")
if sp:
    q = lambda p: sp[min(len(sp) - 1, int(p * len(sp)))]
    print(f"median {q(.5):.1f}  p75 {q(.75):.1f}  p90 {q(.9):.1f}  max {sp[-1]:.1f};  >5 pts: {sum(x > 5 for x in sp)}  >10 pts: {sum(x > 10 for x in sp)}\n")
print("## Likely cause of the spread (items with spread > 5)")
for c, n in P("SELECT cause, count(*) FROM eval_divergence WHERE spread>5 GROUP BY 1 ORDER BY 2 DESC"): print(f"  {c:24} {n}")
print("\n## Source bias: mean deviation from the other sources' median on the same item (+ = this source reports higher)")
print(f"  {'source':28}{'items':>6}{'mean':>8}{'median':>8}{'|mean|':>8}{'above':>7}{'below':>7}")
for r in P("SELECT * FROM source_bias WHERE n_items>=3 ORDER BY mean_dev DESC"): print(f"  {r[0]:28}{r[1]:6}{r[2]:8.1f}{r[3]:8.1f}{r[4]:8.1f}{r[5]:7}{r[6]:7}")
print("\nCaveat: spreads > 40 pts are usually an identity problem (different subset/metric under one name, e.g. Program Bench vendor % vs Vals strict pass), not a real disagreement.")
print("\n## Vendor-reported vs independent (same model+benchmark): gap = vendor best - independent median")
for r in P("""SELECT count(*), round(avg(vendor_gap),1), sum(vendor_gap>2), sum(vendor_gap<-2) FROM eval_divergence WHERE vendor_gap IS NOT NULL"""):
    print(f"  {r[0]} items; mean gap {r[1]} pts; vendor higher by >2: {r[2]}; vendor lower by >2: {r[3]}")
print("\n## Benchmarks where sources agree least (>=3 models compared)")
for r in P("""SELECT b.name||coalesce(' '||b.version,''), a.n_items, a.median_spread, a.max_spread, round(a.mean_vendor_gap,1) FROM benchmark_agreement a JOIN benchmarks b ON b.id=a.benchmark_id
              WHERE a.n_items>=3 ORDER BY a.median_spread DESC LIMIT 25"""): print(f"  {r[0]:42} n={r[1]:3}  median spread {r[2]:5.1f}  max {r[3]:5.1f}  vendor gap {r[4] if r[4] is not None else '-'}")
print("\n## Benchmarks where sources agree best (>=3 models)")
for r in P("""SELECT b.name||coalesce(' '||b.version,''), a.n_items, a.median_spread FROM benchmark_agreement a JOIN benchmarks b ON b.id=a.benchmark_id
              WHERE a.n_items>=3 ORDER BY a.median_spread LIMIT 15"""): print(f"  {r[0]:42} n={r[1]:3}  median spread {r[2]:5.1f}")
print("\n## Top 40 divergent items")
for r in P("""SELECT m.slug, b.name||coalesce(' '||b.version,''), d.subset, d.min_pct, d.min_src, d.max_pct, d.max_src, d.spread, d.cause FROM eval_divergence d
              JOIN models m ON m.id=d.model_id JOIN benchmarks b ON b.id=d.benchmark_id ORDER BY d.spread DESC LIMIT 40"""):
    print(f"  {r[0][:30]:30} {(r[1] + (' / ' + r[2] if r[2] else ''))[:34]:34} {r[3]:5.1f} ({r[4][:18]}) .. {r[5]:5.1f} ({r[6][:18]})  Δ{r[7]:5.1f}  {r[8]}")
