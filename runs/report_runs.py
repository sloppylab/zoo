#!/usr/bin/env python3
"""Report: per-run accuracy with clustered SE (epochs clustered by question), paired comparison, efficiency.
usage: python3 -I runs/report_runs.py runs.db [runA runB]    (paired section only when two run ids are given)"""
import math, random, sqlite3, sys, collections

def stats(db, run):
    q = collections.defaultdict(list)
    for sid, sc in db.execute("select sample_id, coalesce(score,correct) from eval_samples where run_id=? and errored=0 and coalesce(score,correct) is not null", (run,)):
        q[sid].append(sc)
    if not q: return None
    m = [sum(v) / len(v) for v in q.values()]; n = len(m); p = sum(m) / n
    se = math.sqrt(sum((x - p) ** 2 for x in m) / (n - 1) / n) if n > 1 else float("nan")   # clustered by question
    return p, se, n

def paired(db, a, b, boot=10000, seed=1):
    qa = collections.defaultdict(list); qb = collections.defaultdict(list)
    for r, d in ((a, qa), (b, qb)):
        for sid, ep, sc in db.execute("select sample_id,epoch,coalesce(score,correct) from eval_samples where run_id=? and errored=0 and coalesce(score,correct) is not null", (r,)): d[sid].append(sc)
    ids = sorted(set(qa) & set(qb)); da = [sum(qa[i]) / len(qa[i]) - sum(qb[i]) / len(qb[i]) for i in ids]
    n = len(ids); mean = sum(da) / n; rnd = random.Random(seed)
    bs = sorted(sum(rnd.choice(da) for _ in range(n)) / n for _ in range(boot))
    only_a = sum(1 for x in da if x > 0); only_b = sum(1 for x in da if x < 0)
    # McNemar exact (two-sided) on discordant questions
    k = min(only_a, only_b); N = only_a + only_b
    pv = min(1.0, 2 * sum(math.comb(N, i) for i in range(k + 1)) / 2 ** N) if N else 1.0
    return n, mean, bs[int(.025 * boot)], bs[int(.975 * boot)], only_a, only_b, pv

def main():
    db = sqlite3.connect(sys.argv[1])
    print(f"{'run':36} {'effort':8} {'n_q':>4} {'acc%':>6} {'±SE':>5} {'trunc':>5} {'err':>4} {'out_tok':>8} {'$list':>8} {'tok/correct':>11}")
    for rid, slug, eff, bench in db.execute("select id,model_slug,reasoning_effort,benchmark from eval_runs order by started_at"):
        s = stats(db, rid)
        if not s: continue
        p, se, n = s
        t = db.execute("select sum(truncated),sum(errored),avg(tokens_out),sum(cost_usd_list),sum(coalesce(score,correct)) from eval_samples where run_id=?", (rid,)).fetchone()
        tpc = (t[2] or 0) * db.execute("select count(*) from eval_samples where run_id=? and errored=0", (rid,)).fetchone()[0] / t[4] if t[4] else float("nan")
        print(f"{rid:36} {str(eff):8} {n:4d} {100*p:6.1f} {100*se:5.1f} {t[0] or 0:5d} {t[1] or 0:4d} {t[2] or 0:8.0f} {t[3] or 0:8.3f} {tpc:11.0f}")
    if len(sys.argv) >= 4:
        n, d, lo, hi, oa, ob, pv = paired(db, sys.argv[2], sys.argv[3])
        print(f"\npaired {sys.argv[2]} - {sys.argv[3]}: {n} common questions, diff {100*d:+.1f} pts, 95% bootstrap CI [{100*lo:+.1f}, {100*hi:+.1f}], only-A {oa}, only-B {ob}, McNemar p={pv:.4f}")
main()
