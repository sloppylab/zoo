"""Benchmark table for any models side by side.  usage: python3 -I py/benchtable.py registry.db slug1 slug2 ... [--all] [--common] [--card] [--src AB|all]
Default: independent (tier A/B) overall scores, every benchmark where at least one model has a score ('-' = missing); --common: only benchmarks where ALL models have a score. Best score per benchmark over efforts/harnesses.
Last row: blended API price $/Mtok (3 in : 1 out), cheapest non-batch offering."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys
a = sys.argv[1:]; db = pgdb.connect(a[0]); flags = {x for x in a if x.startswith("--")}; slugs = [x for x in a[1:] if not x.startswith("--")]
tier = "AND e.source_id=(SELECT id FROM sources WHERE name='model_card_readme')" if "--card" in flags else "" if "--all" in flags else "AND e.trust_tier IN ('A','B')"
ph = ",".join("?" * len(slugs))
rows = db.execute(f"""SELECT k.name||coalesce(' '||k.version,''), m.slug, max(e.value_pct) FROM eval_results e JOIN benchmarks k ON k.id=e.benchmark_id JOIN models m ON m.id=e.model_id
    WHERE m.slug IN ({ph}) AND e.value_pct BETWEEN 0 AND 100 AND (e.subset IS NULL OR e.subset IN ('','overall')) {tier} GROUP BY 1,2""", slugs).fetchall()
t = {}
for b, s, v in rows: t.setdefault(b, {})[s] = v
need = len(slugs) if "--common" in flags else 1
bl = sorted((b for b, d in t.items() if len(d) >= need), key=lambda b: (-len(t[b]), b))   # most-covered benchmarks first
price = {}
for s in slugs:
    r = db.execute("""SELECT min(CASE WHEN p.token_kind='input' THEN p.usd_per_mtok END), min(CASE WHEN p.token_kind='output' THEN p.usd_per_mtok END)
        FROM api_offerings o JOIN models m ON m.id=o.model_id JOIN api_prices p ON p.offering_id=o.id WHERE m.slug=? AND o.provider NOT LIKE '%batch%'""", (s,)).fetchone()
    price[s] = (3 * r[0] + r[1]) / 4 if r and r[0] is not None and r[1] is not None else None
w = max([len(b) for b in bl] + [9]) + 1; cw = max(len(s) for s in slugs) + 2
print(f"{'benchmark':{w}}" + "".join(f"{s:>{cw}}" for s in slugs)); print("-" * (w + cw * len(slugs)))
wins = dict.fromkeys(slugs, 0)
for b in bl:
    d = t[b]; top = max(d.values())
    print(f"{b:{w}}" + "".join(f"{(format(d[s], '.1f') + ('*' if d[s] == top and len(d) > 1 else '')) if s in d else '-':>{cw}}" for s in slugs))
    for s in slugs: wins[s] += s in d and d[s] == top and len(d) > 1
print("-" * (w + cw * len(slugs)))
print(f"{'best on (count)':{w}}" + "".join(f"{wins[s]:>{cw}}" for s in slugs))
print(f"{'blended $/Mtok':{w}}" + "".join(f"{('%.2f' % price[s]) if price[s] is not None else '-':>{cw}}" for s in slugs))
print(f"\n{len(bl)} benchmarks; * = best in row; tier: {'model-card tables only (vendor-reported, same harness within a card)' if '--card' in flags else 'all sources' if '--all' in flags else 'A/B independent only'}")
