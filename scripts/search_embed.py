"""Embed papers for meaning search with the model ZOO_SEARCH_MODEL (default py/search_models.DEFAULT; prefix and pooling from there), text "<title>. <abstract>", int8 vectors (x300, clipped).
usage (mop's venv has onnxruntime + tokenizers + numpy):
  ZOO_SEARCH_MODEL=bge-small ~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python -I scripts/search_embed.py bench [N]        # throughput on N abstracts
  ... scripts/search_embed.py run [all|priority]   # resumable, chunks of 20000, each chunk loaded into pgvector as it finishes
  ... scripts/search_embed.py gold                 # the gold-set papers into chunk 900 (eval on a half-built index)
Index dir data/search_index/<model> (e5-small: data/search_index itself; symlink to ~/backups/loppylab/zoo/search_index): ids.<k>.npy (paper ids int64), vec.<k>.npy (int8 n x dim),
order.npy (the full processing order). Chunk k holds order[k*CH:(k+1)*CH]; a finished chunk is never redone."""
import os, sys; sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'py'))
import os, sys, time, pgdb
import numpy as np
import search_models as sm

ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MODEL = os.environ.get("ZOO_SEARCH_MODEL", sm.DEFAULT); IDX = sm.index_dir(MODEL); CH = 20000; MAXTOK = int(os.environ.get("MAXTOK", "256")); SCALE = 300
PRIO_CATS = ("cs.CL", "cs.AI", "cs.LG", "cs.SE", "cs.IR", "cs.CV", "stat.ML")


def load(): return sm.Embedder(MODEL, maxtok=MAXTOK, threads=int(os.environ.get("THREADS", "10"))), None


def embed(tok, sess, texts, bs=32): return tok.embed(texts, bs=bs)


def q8(v): return np.clip(np.rint(v * SCALE), -127, 127).astype(np.int8)


def text(t, a): return sm.passage_text(t, a)


def fetch(db, ids):
    out = []
    for s in range(0, len(ids), 500):
        part = ids[s:s + 500]; rows = {r[0]: r for r in db.execute("select id, title, abstract from papers where id in (%s)" % ",".join(map(str, part)))}
        out += [text(rows[i][1], rows[i][2]) for i in part]
    return out


def make_order(db):
    p = db.execute("select id from papers where fetch_tier='linked' or (primary_category in (%s) and published>='2020') order by (fetch_tier='linked') desc, id desc" % ",".join("'%s'" % c for c in PRIO_CATS)).fetchall()
    ps = {r[0] for r in p}
    rest = [r[0] for r in db.execute("select id from papers where abstract is not null and abstract<>'' order by id desc") if r[0] not in ps]
    return np.array([r[0] for r in p] + rest, np.int64), len(p)


if __name__ == "__main__":
    cmd = sys.argv[1]; db = pgdb.connect(f"file:{ZOO}/registry.db?mode=ro", uri=True); tok, sess = load(); print('model', MODEL, flush=True)
    if cmd == "bench":
        n = int(sys.argv[2]) if len(sys.argv) > 2 else 2000
        ids = [r[0] for r in db.execute("select id from papers where primary_category='cs.CL' and published>='2022' and abstract<>'' limit ?", (n,))]
        tx = fetch(db, ids); t = time.time(); embed(tok, sess, tx); dt = time.time() - t
        print(f"{n} papers in {dt:.1f}s = {n/dt:.1f}/s (maxtok {MAXTOK}); 1.07M -> {1.07e6/(n/dt)/3600:.1f} h")
    elif cmd == "gold":   # embed the expected papers of tests/search/gold.csv now into extra chunk 900 (so eval_search.py works on a half-built index);
        import csv    # py/search_sem.py drops duplicate ids when the normal run reaches them later
        axs = {a for r in csv.DictReader(open(f"{ZOO}/tests/search/gold.csv")) for a in r["expected"].split()}
        ids = [r[0] for a in axs for r in db.execute("select id from papers where arxiv_id=?", (a,))]
        v = embed(tok, sess, fetch(db, ids)); np.save(f"{IDX}/ids.900.npy", np.array(ids, np.int64)); np.save(f"{IDX}/vec.900.npy", q8(v)); print(len(ids), "gold papers")
    elif cmd == "new":   # incremental: papers of the last N days (default 14, by published date) that have no vector yet -> chunks 910.. (9xx are not counted by the pipeline page), loaded into pgvector
        import glob, re
        days = int(sys.argv[2]) if len(sys.argv) > 2 else 14; T = sm.MODELS[MODEL]["table"]; os.makedirs(IDX, exist_ok=True)
        have = set()
        for f in glob.glob(f"{IDX}/ids.*.npy"): have.update(np.load(f).tolist())
        try: have.update(r[0] for r in db.execute(f"select paper_id from {T}"))
        except Exception: pass
        mx = db.execute("select max(published) from papers").fetchone()[0][:10]
        ids = [r[0] for r in db.execute("select id from papers where published >= to_char(?::date - ?::int, 'YYYY-MM-DD') and abstract is not null and abstract<>'' and (primary_category like 'cs.%' or primary_category='stat.ML') order by id desc", (mx, days)) if r[0] not in have]
        print(len(ids), "new papers without a vector", flush=True)
        if ids:
            ks = [int(re.search(r"vec\.(\d+)", f).group(1)) for f in glob.glob(f"{IDX}/vec.9[1-9]?.npy")]; k = max(ks + [909]) + 1; ids = np.array(ids, np.int64)
            for s in range(0, len(ids), CH):
                part = ids[s:s + CH]; v = embed(tok, sess, fetch(db, part.tolist()))
                np.save(f"{IDX}/ids.{k:03d}.npy", part); np.save(f"{IDX}/vec.{k:03d}.npy.tmp.npy", q8(v)); os.rename(f"{IDX}/vec.{k:03d}.npy.tmp.npy", f"{IDX}/vec.{k:03d}.npy"); k += 1
            sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import pg_load_vectors; pg_load_vectors.load(model=MODEL)
    else:
        os.makedirs(IDX, exist_ok=True); of = f"{IDX}/order.npy"
        if not os.path.exists(of):
            order, npri = make_order(db); np.save(of, order); open(f"{IDX}/priority_count.txt", "w").write(str(npri))
        order = np.load(of); npri = int(open(f"{IDX}/priority_count.txt").read())
        limit = npri if (len(sys.argv) > 2 and sys.argv[2] == "priority") else len(order)
        t0 = time.time(); done = 0
        for k in range((limit + CH - 1) // CH):
            vf = f"{IDX}/vec.{k:03d}.npy"
            if os.path.exists(vf): continue
            ids = order[k * CH:(k + 1) * CH]
            if k * CH >= limit: break
            v = embed(tok, sess, fetch(db, ids.tolist()))
            np.save(f"{IDX}/ids.{k:03d}.npy", ids); np.save(vf + ".tmp.npy", q8(v)); os.rename(vf + ".tmp.npy", vf)   # vec last = chunk done
            try: sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import pg_load_vectors; pg_load_vectors.load(model=MODEL)   # incremental: the new chunk goes into paper_vec
            except Exception as e: print("pg load skipped:", e, flush=True)
            done += len(ids); print(f"chunk {k} done, {done/(time.time()-t0):.1f}/s, {done} this run", flush=True)
