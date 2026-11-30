"""Embedding-model bake-off on the gold set. Corpus = the gold papers + 20000 random papers with abstracts (fixed order, md5 of id).
  python scripts/search_bakeoff.py embed <model>...   # writes $BAKE/<model>.npy (+ time), BAKE default ~/backups/loppylab/zoo/bakeoff
  python scripts/search_bakeoff.py eval <model>...    # R@10, R@50, MRR (semantic and hybrid with the word list), 'Digital workers' rank
Run in mop's venv (numpy, onnxruntime, tokenizers, psycopg)."""
import os, sys, csv, time, json
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import numpy as np, pgdb, search_models as sm
BAKE = os.environ.get("BAKE", os.path.expanduser("~/backups/loppylab/zoo/bakeoff")); os.makedirs(BAKE, exist_ok=True)
N = int(os.environ.get("BAKE_N", "20000"))


def corpus(db):
    f = f"{BAKE}/ids.npy"
    if os.path.exists(f): return np.load(f)
    gold = [r["expected"].split() for r in csv.DictReader(open(f"{ZOO}/tests/search/gold.csv"))]
    axs = sorted({a for g in gold for a in g})
    g_ids = [r[0] for a in axs for r in db.execute("select id from papers where arxiv_id=? and abstract is not null", (a,))]
    rnd = [r[0] for r in db.execute("select id from papers where abstract is not null and abstract<>'' order by md5(id::text) limit ?", (N,)) if r[0] not in set(g_ids)]
    ids = np.array(g_ids + rnd, np.int64); np.save(f, ids); return ids


def texts(db, ids):
    rows = {}
    for s in range(0, len(ids), 1000):
        part = ids[s:s + 1000].tolist()
        rows.update({r[0]: sm.passage_text(r[1], r[2]) for r in db.execute("select id, title, abstract from papers where id in (%s)" % ",".join(map(str, part)))})
    return [rows[i] for i in ids.tolist()]


if __name__ == "__main__":
    cmd, names = sys.argv[1], sys.argv[2:]; db = pgdb.connect(); ids = corpus(db)
    if cmd == "embed":
        tx = texts(db, ids)
        for nm in names:
            if os.path.exists(f"{BAKE}/{nm}.npy"): continue
            e = sm.Embedder(nm); t = time.time(); v = e.embed(tx[:200]); t0 = time.time() - t   # warm
            t = time.time(); v = e.embed(tx); dt = time.time() - t
            np.save(f"{BAKE}/{nm}.npy", v.astype(np.float16)); json.dump({"secs": dt, "per_s": len(tx) / dt, "n": len(tx)}, open(f"{BAKE}/{nm}.json", "w"))
            print(nm, f"{len(tx)/dt:.1f}/s", flush=True)
    elif cmd == "eval":
        import re, papers_api, search_expand
        gold = list(csv.DictReader(open(f"{ZOO}/tests/search/gold.csv"))); pos = {int(i): n for n, i in enumerate(ids.tolist())}; ax_of = dict(db.execute("select id, arxiv_id from papers where id in (%s)" % ",".join(map(str, ids.tolist()))))
        by_ax = {}
        for i, a in ax_of.items(): by_ax.setdefault(a, set()).add(i)
        title_q = lambda g: g["source"] == "agent" and (g["note"].startswith("exact title") or g["note"].startswith("arXiv id"))
        gold = [g for g in gold if not title_q(g)]
        words = {g["query"]: [i for i in papers_api.word_ids(db, g["query"], 3000) if i in pos] for g in gold}   # word list restricted to the corpus
        phr = {}
        for g in gold:
            x = search_expand.expand(g["query"], live=False) or {"phrases": [], "descriptions": []}; ph = []
            for p in x["phrases"]:
                for i in papers_api.word_ids(db, '"%s"' % p if " " in p else p, 300):   # title-phrase list: papers whose title/abstract match a synonym phrase
                    if i in pos and i not in ph: ph.append(i)
            phr[g["query"]] = ph
        def sc(rank_ids, exp):
            ax = [ax_of.get(i) for i in rank_ids]; hit = [r + 1 for r, a in enumerate(ax) if a in exp]
            return (len({ax[r - 1] for r in hit if r <= 10}) / len(exp), len({ax[r - 1] for r in hit if r <= 50}) / len(exp), 1 / hit[0] if hit else 0.0)
        out = []
        for nm in names:
            V = np.load(f"{BAKE}/{nm}.npy").astype(np.float32); e = sm.Embedder(nm, threads=4); meta = json.load(open(f"{BAKE}/{nm}.json"))
            res = {k: [] for k in ("sem", "hyb", "sem+x", "hyb+x", "hyb+x+t")}; dw = {}
            for g in gold:
                q = g["query"]; exp = set(g["expected"].split()); x = search_expand.expand(q, live=False)
                qv = e.embed([q], prefix="q")[0]; s0 = V @ qv; r0 = ids[np.argsort(-s0)[:200]].tolist()
                if x and x["descriptions"]:
                    dv = e.embed(x["descriptions"], prefix="q"); sx = V @ qv + (V @ dv.T).sum(1) * 1.0   # query + each description: summed cosine
                    rx = ids[np.argsort(-sx)[:200]].tolist()
                else: rx = r0
                W = words[q]
                res["sem"].append(sc(r0, exp)); res["hyb"].append(sc(papers_api.rrf([r0, W], weights=[1, 0.5]), exp))
                res["sem+x"].append(sc(rx, exp)); res["hyb+x"].append(sc(papers_api.rrf([rx, W], weights=[1, 0.5]), exp))
                res["hyb+x+t"].append(sc(papers_api.rrf([rx, W, phr[q]], weights=[1, 0.5, 0.5]), exp))
                if q == "Digital workers":
                    tgt = [i for i in by_ax["2611.20218"]][0]; rk = lambda L: (L.index(tgt) + 1) if tgt in L else None
                    full = ids[np.argsort(-s0)].tolist(); fx = ids[np.argsort(-sx)].tolist()
                    dw = {"sem": rk(full), "sem+x": rk(fx), "hyb": rk(papers_api.rrf([r0, W], weights=[1, 0.5])), "hyb+x": rk(papers_api.rrf([rx, W], weights=[1, 0.5])), "hyb+x+t": rk(papers_api.rrf([rx, W, phr[q]], weights=[1, 0.5, 0.5]))}
            line = {k: [float(np.mean([r[j] for r in v])) for j in range(3)] for k, v in res.items()}
            print(f"{nm:10} dim {V.shape[1]} {meta['per_s']:.0f}/s  B/vec {V.shape[1]}(int8)")
            for k, v in line.items(): print(f"   {k:8} R@10 {v[0]:.3f} R@50 {v[1]:.3f} MRR {v[2]:.3f}   DigitalWorkers rank {dw.get(k)}")
            if os.environ.get("RECORD"):
                import obs
                for k, v in line.items():
                    for j, mn in enumerate(("recall@10", "recall@50", "mrr")): obs.eval_record("search-bakeoff", f"{nm}/{k}", mn, v[j])
