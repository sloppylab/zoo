#!/usr/bin/env python3
"""Roll finished runs.db runs up into registry.db eval_results (source own_runs, tier A). Idempotent: replaces all own_runs rows.
usage: python3 -I runs/rollup_runs.py registry.db runs.db   (called at the end of build.sh; no-op if runs.db missing/empty)"""
import math, os, sqlite3, sys, collections
reg, runs = sys.argv[1], sys.argv[2]
if not os.path.isfile(runs): print("no runs.db, skipping"); sys.exit(0)
db = sqlite3.connect(reg); r = sqlite3.connect(runs)
db.execute("INSERT OR IGNORE INTO sources(name,base_url,priority,default_trust_tier,notes) VALUES ('own_runs','runs.db',1,'A','our own runs, every request logged (BENCH_STANDARD.md)')")
sid = db.execute("select id from sources where name='own_runs'").fetchone()[0]
db.execute("DELETE FROM eval_results WHERE source_id=?", (sid,)); n = 0
for run in r.execute("select id,model_slug,benchmark,reasoning_effort,harness,n_epochs,log_path,started_at,judge_model,max_tokens,subset_spec,status from eval_runs where status in ('done','degraded')").fetchall():
    rid, slug, task, eff, harness, ep, log, started, judge, mt, sub, status = run
    m = db.execute("select id from models where slug=?", (slug,)).fetchone()
    b = db.execute("select benchmark_id from benchmark_specs where task_id=?", ("inspect_evals/" + task,)).fetchone()
    if not m or not b: print("skip", rid, "(model or benchmark spec missing)"); continue
    q = collections.defaultdict(list)
    for s, sc in r.execute("select sample_id, coalesce(score,correct) from eval_samples where run_id=? and errored=0 and coalesce(score,correct) is not null", (rid,)): q[s].append(sc)
    if not q: continue
    mm = [sum(v) / len(v) for v in q.values()]; N = len(mm); p = sum(mm) / N
    se = math.sqrt(sum((x - p) ** 2 for x in mm) / (N - 1) / N) * 100 if N > 1 else None
    t = r.execute("select avg(tokens_out), sum(cost_usd_list)*1.0/count(*) from eval_samples where run_id=?", (rid,)).fetchone()
    db.execute("""INSERT INTO eval_results(model_id,benchmark_id,subset,metric,value,value_pct,stderr,n_runs,reasoning_effort,harness,judge,eval_date,source_kind,trust_tier,source_id,origin,log_url,
        mean_output_tokens,mean_cost_usd,raw_model_label,notes) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (m[0], b[0], sub, "accuracy", p, p * 100, se, ep, eff, harness, judge, (started or "")[:10], "independent_run", "A", sid, rid, log, t[0], t[1], slug,
         f"own run; {N} questions x {ep} epochs; status {status}; max_tokens {mt}")); n += 1
db.commit(); print("own_runs rows:", n)
