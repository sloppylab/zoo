"""Load meaning-search vectors into Postgres incrementally: data/search_index/vec.<k>.npy (int8 x300) + ids.<k>.npy -> paper_vec (halfvec 384).
A chunk is loaded once (table paper_vec_loaded); chunks still being written (no vec file yet) are skipped; duplicates keep the first row.
usage: .venv/bin/python -I scripts/pg_load_vectors.py [model]        (safe to run repeatedly, e.g. from cron / after scripts/search_embed.py)"""
import glob, os, re, sys
import numpy as np
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb, search_models as sm
SCALE = 300


def load(db=None, model=None):
    """Load a model's chunks into its table (sm.MODELS[model]["table"], halfvec(dim), HNSW; chunk bookkeeping in <table>_loaded; legacy e5-small: paper_vec_loaded)."""
    model = model or sm.DEFAULT; c = sm.MODELS[model]; T = c["table"]; IDX = sm.index_dir(model); LD = "paper_vec_loaded" if T == "paper_vec" else T + "_loaded"
    db = db or pgdb.connect()
    db.execute(f"create table if not exists {T} (paper_id bigint primary key, emb halfvec({c['dim']}) not null)")
    db.execute(f"create index if not exists {T}_hnsw on {T} using hnsw (emb halfvec_cosine_ops) with (m = 16, ef_construction = 64)")
    db.execute(f"create table if not exists {LD} (chunk text primary key, n bigint not null, loaded_at text default to_char(now() at time zone 'utc','YYYY-MM-DD HH24:MI:SS'))"); db.commit()
    done = {r[0] for r in db.execute(f"select chunk from {LD}")}; n = 0
    for vf in sorted(glob.glob(f"{IDX}/vec.[0-9][0-9][0-9].npy")):
        k = re.search(r"vec\.(\d+)\.npy", vf).group(1)
        if k in done or "tmp" in vf: continue
        ids = np.load(f"{IDX}/ids.{k}.npy"); vec = np.load(vf).astype(np.float32) / SCALE
        cur = db.raw.cursor(); cur.execute("create temp table if not exists _pv (paper_id bigint, emb text) on commit drop" if False else "create temp table if not exists _pv (paper_id bigint, emb text)"); cur.execute("truncate _pv")
        with cur.copy("copy _pv (paper_id, emb) from stdin") as cp:
            for i, v in zip(ids.tolist(), vec): cp.write_row((i, "[" + ",".join("%.5f" % x for x in v) + "]"))
        cur.execute(f"insert into {T} (paper_id, emb) select s.paper_id, s.emb::halfvec from _pv s join papers p on p.id=s.paper_id on conflict do nothing")
        cur.execute(f"insert into {LD} (chunk, n) values (%s, %s) on conflict do nothing", (k, len(ids))); db.commit(); n += len(ids)
        print(f"chunk {k}: {len(ids)} vectors", flush=True)
    return n


if __name__ == "__main__":
    m = sys.argv[1] if len(sys.argv) > 1 else sm.DEFAULT; n = load(model=m); db = pgdb.connect(); print("loaded", n, "now in", sm.MODELS[m]["table"], ":", db.execute("select count(*) from " + sm.MODELS[m]["table"]).fetchone()[0])
