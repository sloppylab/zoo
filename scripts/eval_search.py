"""Paper-search evaluation on tests/search/gold.csv: recall@10, recall@50 and MRR per query and overall, for word / semantic / hybrid.
usage (needs numpy for the semantic leg, so mop's venv):
  ~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python scripts/eval_search.py [-v] [gold.csv]
-v prints a row per query. 'idx' = share of the expected papers that are already in the meaning index (data/search_index); the
'indexed-only' block scores each query against its indexed expected papers only, so a half-built index is not blamed for what it lacks."""
import os, sys; sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'py'))
import csv, os, pgdb, sys, time
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import papers_api, search_sem

args = [a for a in sys.argv[1:] if a != "-v"]; V = "-v" in sys.argv
gold = list(csv.DictReader(open(args[0] if args else os.path.join(ZOO, "tests/search/gold.csv"))))
db = papers_api._db(os.path.join(ZOO, "registry.db")); ix = search_sem.Index(); nidx = ix.load(); have = set(ix.ids.tolist())
ax_of = dict(db.execute("select id, arxiv_id from papers where arxiv_id is not null"))
by_ax = {}
for i, a in ax_of.items(): by_ax.setdefault(a, []).append(i)
sem = ix.search if nidx else None
_wi, _cache = papers_api.word_ids, {}
def _memo(db_, q, k=100):   # the word leg is the slow one (millions of bm25 candidates); score each query's words once for all methods
    if (q, k) not in _cache: _cache[(q, k)] = _wi(db_, q, k)
    return _cache[(q, k)]
papers_api.word_ids = _memo
METHODS = ["word", "semantic", "hybrid"]


def score(ranked_ax, exp):
    hit = [r + 1 for r, a in enumerate(ranked_ax) if a in exp]
    return (len({ranked_ax[r - 1] for r in hit if r <= 10}) / len(exp), len({ranked_ax[r - 1] for r in hit if r <= 50}) / len(exp), 1 / hit[0] if hit else 0.0)


res = {m: [] for m in METHODS}; t0 = time.time(); tm = {m: 0.0 for m in METHODS}
for g in gold:
    exp = set(g["expected"].split()); ids_exp = {i for a in exp for i in by_ax.get(a, [])}
    cov = {a for a in exp if any(i in have for i in by_ax.get(a, []))}
    for m in METHODS:
        t = time.time(); ids, used = papers_api.rank(db, g["query"], m, sem, 100); tm[m] += time.time() - t
        ranked = [ax_of.get(i) for i in ids]
        res[m].append((g, score(ranked, exp), score(ranked, cov) if cov else None, len(cov) / len(exp)))
    if V:
        print(f"{g['query'][:58]:58} idx {len(cov)}/{len(exp)}  " + "  ".join(f"{m[:4]} r10={res[m][-1][1][0]:.2f} mrr={res[m][-1][1][2]:.2f}" for m in METHODS))


def table(title, pick):
    print(f"\n{title}\n{'method':10} {'queries':>7} {'R@10':>6} {'R@50':>6} {'MRR':>6}")
    for m in METHODS:
        rows = [pick(r) for r in res[m]]; rows = [x for x in rows if x]
        if rows: print(f"{m:10} {len(rows):7d} " + " ".join(f"{sum(x[k] for x in rows)/len(rows):6.3f}" for k in range(3)))
        if rows and title.startswith("all"):   # pipeline observability: data/obs.db, shown on #/pipeline
            import obs
            for k, nm in enumerate(("recall@10", "recall@50", "mrr")): obs.eval_record("search-gold", m, nm, sum(x[k] for x in rows) / len(rows))


print(f"gold {len(gold)} queries, index {nidx} vectors, expected papers indexed {sum(r[3] for r in res['word'])/len(gold):.0%} (mean per query)")
table("all expected papers", lambda r: r[1])
table("indexed-only (expected papers already in the meaning index)", lambda r: r[2])
if "-v" in sys.argv or True: print("\nseconds per method: " + ", ".join(f"{m} {tm[m]:.1f}" for m in METHODS) + f"; total {time.time()-t0:.1f}")
