"""Quality-to-price ranking on independent (tier A/B) results. usage: python3 -I py/valuerank.py registry.db [coding|all] [min_benchmarks]
Per benchmark(+version): best score per model (max over efforts/harnesses); converted to percentile among priced models having that benchmark;
model quality = mean percentile over its benchmarks (>= min_benchmarks). Cost = blended $/Mtok (3 in : 1 out), cheapest offering."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys, re
db = pgdb.connect(sys.argv[1]); mode = sys.argv[2] if len(sys.argv) > 2 else "coding"; mn = int(sys.argv[3]) if len(sys.argv) > 3 else 4
CODE = re.compile(r"swe|terminal|livecodebench|frontiercode|scicode|vibe code|code|deepswe|polyglot|aider|program bench|mirrorcode", re.I)
price = {m: (3*i + o)/4 for m, i, o in db.execute("""SELECT o.model_id, min(CASE WHEN token_kind='input' THEN usd_per_mtok END), min(CASE WHEN token_kind='output' THEN usd_per_mtok END)
    FROM api_offerings o JOIN api_prices p ON p.offering_id=o.id GROUP BY 1""") if i is not None and o}
slug = dict(db.execute("SELECT id,slug FROM models"))
best = {}
for m, n, v, val in db.execute("""SELECT e.model_id,k.name,k.version,max(e.value_pct) FROM eval_results e JOIN benchmarks k ON k.id=e.benchmark_id
        WHERE e.trust_tier IN ('A','B') AND e.value_pct IS NOT NULL AND (e.subset IS NULL OR e.subset='' OR e.subset='overall')
        AND (e.metric IS NULL OR e.metric NOT LIKE '%cost%') GROUP BY 1,2,3,e.subset"""):
    if m in price and (mode == "all" or CODE.search(n)): best.setdefault((n, v), {})[m] = max(val, best.get((n, v), {}).get(m, -1))
score = {}
for b, d in best.items():
    if len(d) < 4: continue
    vals = sorted(d.values())
    for m, x in d.items():
        score.setdefault(m, []).append(sum(1 for y in vals if y < x) / (len(vals) - 1))
rows = sorted(((sum(s)/len(s)*100, len(s), m) for m, s in score.items() if len(s) >= mn), reverse=True)
print(f"{'model':28}{'quality(pctile)':>16}{'#bench':>7}{'$/Mtok':>8}{'q per $':>9}")
for q, n, m in rows: print(f"{slug[m]:28}{q:16.0f}{n:7}{price[m]:8.2f}{q/price[m]:9.0f}")
print(f"\nbenchmarks used (>=4 priced models): {sum(1 for d in best.values() if len(d)>=4)}; tier A/B only; percentile among priced models")
