"""Load meaning-search vectors into Postgres incrementally: data/search_index/vec.<k>.npy (int8 x300) + ids.<k>.npy -> paper_vec (halfvec 384).
A chunk is loaded once (table paper_vec_loaded); chunks still being written (no vec file yet) are skipped; duplicates keep the first row.
usage: .venv/bin/python -I scripts/pg_load_vectors.py        (safe to run repeatedly, e.g. from cron / after scripts/search_embed.py)"""
import glob, os, re, sys
import numpy as np
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb
IDX = os.path.join(ZOO, "data/search_index"); SCALE = 300


def load(db=None):
    db = db or pgdb.connect(); done = {r[0] for r in db.execute("select chunk from paper_vec_loaded")}; n = 0
    for vf in sorted(glob.glob(f"{IDX}/vec.[0-9][0-9][0-9].npy")):
        k = re.search(r"vec\.(\d+)\.npy", vf).group(1)
        if k in done or "tmp" in vf: continue
        ids = np.load(f"{IDX}/ids.{k}.npy"); vec = np.load(vf).astype(np.float32) / SCALE
        cur = db.raw.cursor(); cur.execute("create temp table if not exists _pv (paper_id bigint, emb text) on commit drop" if False else "create temp table if not exists _pv (paper_id bigint, emb text)"); cur.execute("truncate _pv")
        with cur.copy("copy _pv (paper_id, emb) from stdin") as cp:
            for i, v in zip(ids.tolist(), vec): cp.write_row((i, "[" + ",".join("%.5f" % x for x in v) + "]"))
        cur.execute("insert into paper_vec (paper_id, emb) select s.paper_id, s.emb::halfvec from _pv s join papers p on p.id=s.paper_id on conflict do nothing")
        cur.execute("insert into paper_vec_loaded (chunk, n) values (%s, %s) on conflict do nothing", (k, len(ids))); db.commit(); n += len(ids)
        print(f"chunk {k}: {len(ids)} vectors", flush=True)
    return n


if __name__ == "__main__":
    n = load(); db = pgdb.connect(); print("loaded", n, "now in paper_vec:", db.execute("select count(*) from paper_vec").fetchone()[0])
