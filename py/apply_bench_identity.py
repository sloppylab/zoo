#!/usr/bin/env python3
"""Benchmark identity + eval hygiene, driven by seeds/*.csv (human decisions live in the repo, not in registry.db).
usage: python3 -I py/apply_bench_identity.py registry.db      idempotent; run after all importers (build.sh does).
Steps: (1) additive columns  (2) normalise printed names 'X<sub>(5 shot, CoT)</sub>', 'X †' -> X + n_shot/cot/metric
(3) seeds/bench_merges.csv: results move to the canonical benchmark, old row kept with merged_into (never deleted; orig_benchmark_id kept)
(4) seeds/run_method_fixes.csv  (5) rating-scale values out of value_pct  (6) source default protocol + origin_class
(7) exact duplicates -> dup_of  (8) mirrors: aggregator row equal to a primary row -> mirror_of  (9) protocol_key  (10) catalog_tier."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, os, re, pgdb, sys
db = pgdb.connect(sys.argv[1], timeout=900)
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SEEDS = os.path.join(ROOT, "seeds") + "/"
def seed(name): return [r for r in csv.DictReader(l for l in open(SEEDS + name) if not l.startswith("#"))]
def addcol(t, c, decl):
    if c not in {r[1] for r in db.execute(f"PRAGMA table_info({t})")}: db.execute(f"ALTER TABLE {t} ADD COLUMN {c} {decl}")
for t, c, d in [("benchmarks", "merged_into", "INTEGER"), ("benchmarks", "catalog_tier", "TEXT"), ("benchmarks", "metric_kind", "TEXT"),
                ("eval_results", "orig_benchmark_id", "INTEGER"), ("eval_results", "dup_of", "INTEGER"), ("eval_results", "mirror_of", "INTEGER"),
                ("eval_results", "protocol_key", "TEXT"), ("eval_results", "protocol_src", "TEXT"), ("eval_results", "qa_flag", "TEXT"),
                ("sources", "origin_class", "TEXT")]: addcol(t, c, d)
ver = lambda v: v or None
def bid(name, version):
    r = db.execute("SELECT id FROM benchmarks WHERE name=? AND version IS ? AND subset IS NULL AND merged_into IS NULL", (name, ver(version))).fetchone()
    return r[0] if r else None
stats = {}
def merge(dup, canon_name, canon_ver, dup_subset="*", canon_subset="=", n_shot=None, cot=None, metric=None):
    """move results of benchmark `dup` to the canonical one (renaming dup when the canonical does not exist yet)"""
    c = bid(canon_name, canon_ver)
    if c is None and dup_subset == "*":
        db.execute("UPDATE benchmarks SET name=?, version=? WHERE id=?", (canon_name, ver(canon_ver), dup)); c = dup
    elif c is None:
        db.execute("INSERT INTO benchmarks(name,version) VALUES (?,?)", (canon_name, ver(canon_ver))); c = db.execute("SELECT last_insert_rowid()").fetchone()[0]
    where, args = ("benchmark_id=?", [dup]) if dup_subset == "*" else ("benchmark_id=? AND subset=?", [dup, dup_subset])
    sub = "subset" if canon_subset == "=" else "?"
    sargs = [] if canon_subset == "=" else [canon_subset or None]
    n = db.execute(f"""UPDATE eval_results SET orig_benchmark_id=coalesce(orig_benchmark_id,benchmark_id), benchmark_id=?, subset={sub},
                      n_shot=coalesce(?,n_shot), cot=coalesce(?,cot), metric=coalesce(?,metric) WHERE {where}""", [c] + sargs + [n_shot, cot, metric] + args).rowcount
    if c != dup and (dup_subset == "*" or not db.execute("SELECT 1 FROM eval_results WHERE benchmark_id=?", (dup,)).fetchone()):
        db.execute("UPDATE benchmarks SET merged_into=? WHERE id=?", (c, dup))
        for sid, alias in db.execute("SELECT source_id, alias FROM benchmark_aliases WHERE benchmark_id=?", (dup,)).fetchall():
            db.execute("UPDATE benchmark_aliases SET benchmark_id=? WHERE source_id=? AND alias=?", (c, sid, alias))
        db.execute("INSERT OR IGNORE INTO benchmark_run_methods SELECT ?,harness,task_id,url,config_path,n_shot,metrics,output_type,dataset_path,dataset_name,"
                   "needs_judge,needs_sandbox,needs_gpu_local,notes,source_id FROM benchmark_run_methods WHERE benchmark_id=?", (c, dup))
    stats["results_moved"] = stats.get("results_moved", 0) + n
    return c
# (2) printed-name normalisation
SUB = re.compile(r"^(.*?)\s*<sub>\s*\(?(.*?)\)?\s*</sub>\s*$")
for i, name, v in db.execute("SELECT id,name,version FROM benchmarks WHERE merged_into IS NULL AND (name LIKE '%<sub>%' OR name LIKE '% †' OR name LIKE '% ‡')").fetchall():
    m = SUB.match(name); base, ann = (m.group(1), m.group(2).lower()) if m else (name.rstrip(" †‡"), "")
    shot = re.search(r"(\d+)[\s-]*shot", ann); pk = re.search(r"pass@\d+", ann)
    merge(i, base, v, n_shot=int(shot.group(1)) if shot else None, cot=1 if "cot" in ann else None, metric=pk.group(0) if pk else None)
    stats["names_normalised"] = stats.get("names_normalised", 0) + 1
# (3) seeded merges
for r in seed("bench_merges.csv"):
    d = db.execute("SELECT id FROM benchmarks WHERE name=? AND version IS ? AND subset IS NULL", (r["dup_name"], ver(r["dup_version"]))).fetchone()
    if not d: continue
    d = d[0]; cur = db.execute("SELECT merged_into FROM benchmarks WHERE id=?", (d,)).fetchone()[0]
    if r["canon_name"] == "!junk":
        db.execute("UPDATE eval_results SET qa_flag='junk' WHERE benchmark_id=?", (d,)); db.execute("UPDATE benchmarks SET catalog_tier='not_benchmark' WHERE id=?", (d,)); continue
    if cur and r["dup_subset"] == "*":                     # already merged: re-point late-imported results only
        db.execute("UPDATE eval_results SET orig_benchmark_id=coalesce(orig_benchmark_id,benchmark_id), benchmark_id=? WHERE benchmark_id=?", (cur, d)); continue
    merge(d, r["canon_name"], r["canon_version"], r["dup_subset"], r["canon_subset"], metric=r["set_metric"] or None)
    stats["seed_merges"] = stats.get("seed_merges", 0) + 1
# late imports that landed on a merged row (importers look benchmarks up by name) -> follow merged_into
for _ in range(3):
    stats["late_repointed"] = stats.get("late_repointed", 0) + db.execute("""UPDATE eval_results SET orig_benchmark_id=coalesce(orig_benchmark_id,benchmark_id),
        benchmark_id=(SELECT merged_into FROM benchmarks b WHERE b.id=eval_results.benchmark_id)
        WHERE benchmark_id IN (SELECT id FROM benchmarks WHERE merged_into IS NOT NULL)""").rowcount
# (4) run-method fixes
for r in seed("run_method_fixes.csv"):
    b = bid(r["bench_name"], None)
    if not b: continue
    if r["action"] == "unlink":
        db.execute("DELETE FROM benchmark_run_methods WHERE benchmark_id=? AND harness=? AND task_id=?", (b, r["harness"], r["task_id"]))
    elif r["action"] == "move" and bid(r["target_name"], None):
        t = bid(r["target_name"], None)   # UPDATE OR IGNORE: skip when the target key already exists
        db.execute("UPDATE benchmark_run_methods SET benchmark_id=? WHERE benchmark_id=? AND harness=? AND task_id=? AND NOT EXISTS (SELECT 1 FROM benchmark_run_methods y WHERE y.benchmark_id=? AND y.harness=? AND y.task_id=?)", (t, b, r["harness"], r["task_id"], t, r["harness"], r["task_id"]))
        db.execute("DELETE FROM benchmark_run_methods WHERE benchmark_id=? AND harness=? AND task_id=?", (b, r["harness"], r["task_id"]))
# (5) rating scales (Elo / AA 'score') are not percentages
rat = [b for (b,) in db.execute("SELECT DISTINCT benchmark_id FROM eval_results WHERE value_pct>100 OR value_pct<0 OR metric IN ('elo','rating')")]
for b in rat:
    db.execute("UPDATE benchmarks SET metric_kind='rating' WHERE id=?", (b,))
    stats["value_pct_cleared"] = stats.get("value_pct_cleared", 0) + db.execute(
        "UPDATE eval_results SET value_pct=NULL, qa_flag='rating_not_pct' WHERE benchmark_id=? AND value_pct IS NOT NULL AND (value_pct>100 OR value_pct<0 OR metric IN ('score','elo','rating'))", (b,)).rowcount
db.execute("UPDATE benchmarks SET metric_kind=coalesce(metric_kind,'pct') WHERE id IN (SELECT benchmark_id FROM eval_results WHERE value_pct IS NOT NULL)")
# (6) source defaults
for r in seed("source_protocols.csv"):
    s = db.execute("SELECT id FROM sources WHERE name=?", (r["source"],)).fetchone()
    if not s: continue
    db.execute("UPDATE sources SET origin_class=? WHERE id=?", (r["origin_class"] or None, s[0]))
    if r["harness"]:
        db.execute("UPDATE eval_results SET harness=?, protocol_src='source_default' WHERE source_id=? AND harness IS NULL", (r["harness"], s[0]))
db.execute("UPDATE sources SET origin_class='primary' WHERE origin_class IS NULL AND id IN (SELECT DISTINCT source_id FROM eval_results)")
# (7) duplicates: same key and value within 1 pt (re-printings, rounding)
db.execute("UPDATE eval_results SET dup_of=NULL, mirror_of=NULL")
stats["exact_dups"] = db.execute("""UPDATE eval_results SET dup_of=(SELECT min(x.id) FROM eval_results x WHERE x.model_id=eval_results.model_id AND x.benchmark_id=eval_results.benchmark_id
    AND x.source_id IS eval_results.source_id AND x.subset IS eval_results.subset AND x.reasoning_effort IS eval_results.reasoning_effort AND x.harness IS eval_results.harness
    AND x.metric IS eval_results.metric AND x.checkpoint IS eval_results.checkpoint AND x.variant IS eval_results.variant AND x.n_shot IS eval_results.n_shot
    AND abs(coalesce(x.value_pct,x.value,-1e9)-coalesce(eval_results.value_pct,eval_results.value,-1e9))<=1.0 AND x.id<eval_results.id)""").rowcount
# same source, same key, different value: two printings disagree or two models were conflated -> flag, keep out of divergence
db.execute("UPDATE eval_results SET qa_flag=NULL WHERE qa_flag='same_source_conflict'")
stats["same_source_conflicts"] = db.execute("""UPDATE eval_results SET qa_flag='same_source_conflict' WHERE qa_flag IS NULL AND dup_of IS NULL AND EXISTS (SELECT 1 FROM eval_results x
    WHERE x.model_id=eval_results.model_id AND x.benchmark_id=eval_results.benchmark_id AND x.source_id IS eval_results.source_id AND x.subset IS eval_results.subset
    AND x.reasoning_effort IS eval_results.reasoning_effort AND x.harness IS eval_results.harness AND x.metric IS eval_results.metric AND x.checkpoint IS eval_results.checkpoint
    AND x.n_shot IS eval_results.n_shot AND x.dup_of IS NULL AND abs(coalesce(x.value_pct,x.value)-coalesce(eval_results.value_pct,eval_results.value))>1.0 AND x.id<>eval_results.id)""").rowcount
stats["exact_dups"] = db.execute("SELECT count(*) FROM eval_results WHERE dup_of IS NOT NULL").fetchone()[0]
# (8) mirrors: aggregator value equal (±0.05) to a primary-source value for the same model/benchmark/subset
db.execute("""UPDATE eval_results SET mirror_of=(SELECT min(p.id) FROM eval_results p JOIN sources ps ON ps.id=p.source_id WHERE ps.origin_class='primary'
    AND p.model_id=eval_results.model_id AND p.benchmark_id=eval_results.benchmark_id AND coalesce(p.subset,'')=coalesce(eval_results.subset,'')
    AND p.source_id<>eval_results.source_id AND abs(p.value-eval_results.value)<=0.05)
    WHERE source_id IN (SELECT id FROM sources WHERE origin_class='aggregator') AND value IS NOT NULL""")
stats["mirrors"] = db.execute("SELECT count(*) FROM eval_results WHERE mirror_of IS NOT NULL").fetchone()[0]
# (9) protocol key: the conditions that must match for a strict comparison
db.execute("""UPDATE eval_results SET protocol_key=lower(coalesce(harness,'?')||'|eff='||coalesce(reasoning_effort,'-')||'|tools='||coalesce(tools::text,'-')
    ||'|shot='||coalesce(n_shot::text,'-')||'|cot='||coalesce(cot::text,'-')||'|fmt='||coalesce(prompt_format,'-')||'|metric='||coalesce(metric,'-'))""")
# (10) catalog tier
db.execute("""UPDATE benchmarks SET catalog_tier=CASE
    WHEN merged_into IS NOT NULL THEN 'merged'
    WHEN catalog_tier='not_benchmark' THEN 'not_benchmark'
    WHEN id IN (SELECT benchmark_id FROM eval_results) OR id IN (SELECT benchmark_id FROM benchmark_run_methods) OR id IN (SELECT benchmark_id FROM benchmark_specs) THEN 'curated'
    WHEN lower(name) GLOB '*trace*' OR lower(name) GLOB '*rollout*' OR lower(name) GLOB '*result*' OR lower(name) GLOB '*-sft*' OR lower(name) GLOB '*train*' OR lower(name) GLOB '*_logs*' THEN 'not_benchmark'
    WHEN coalesce((SELECT hf_likes FROM benchmark_info i WHERE i.benchmark_id=benchmarks.id),0)>=10 THEN 'candidate'
    WHEN id IN (SELECT benchmark_id FROM benchmark_aliases a JOIN sources s ON s.id=a.source_id WHERE s.name<>'bc_hf') THEN 'curated'
    ELSE 'longtail' END""")
# v_eval_clean lives in schema/pg_post.sql (Postgres has no CREATE VIEW IF NOT EXISTS)
# (11) variant links: related splits that stay separate rows (seeds/bench_variants.csv)
db.execute("DELETE FROM benchmark_links WHERE kind='variant'")
for r in seed("bench_variants.csv"):
    c, v = bid(r["canon_name"], None), bid(r["variant_name"], None)
    if c and v:
        db.execute("INSERT INTO benchmark_links VALUES (?,?,?,?,NULL)", (c, "variant", r["source"], f"{r['variant_name']}: {r['note']}"))
        db.execute("INSERT INTO benchmark_links VALUES (?,?,?,?,NULL)", (v, "variant", r["source"], f"{r['canon_name']}: {r['note']}"))
db.commit()
tiers = dict(db.execute("SELECT catalog_tier, count(*) FROM benchmarks GROUP BY 1").fetchall())
print("apply_bench_identity:", stats, "tiers:", tiers)
