"""Meaning search over papers: query embedding (model py/search_models.DEFAULT) + pgvector HNSW (halfvec, cosine) in Postgres. Vectors come from
data/search_index (built by scripts/search_embed.py) via scripts/pg_load_vectors.py. Needs numpy + onnxruntime + tokenizers + psycopg, so it runs
in mop's venv, not in serve.py's `python -I`: serve.py talks to `py/search_worker.py` (this module behind a stdin/stdout pipe); scripts/eval_search.py
imports it directly."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np, pgdb

HERE = os.path.dirname(os.path.abspath(__file__)); ZOO = os.path.dirname(HERE)
import search_models as sm


class Index:
    def __init__(self):
        self.tok = self.sess = None; self.db = None; self.ids = np.zeros(0, np.int64)

    def _model(self):
        if not self.sess: self.sess = sm.Embedder(sm.DEFAULT, maxtok=256, threads=4)

    def _conn(self):
        if self.db is None or self.db.raw.closed: self.db = pgdb.connect(autocommit=True, readonly=True)
        return self.db

    def load(self):
        """Number of vectors in paper_vec; `ids` (paper ids) is refreshed when that number changed."""
        n = self._conn().execute("select count(*) from %s" % sm.MODELS[sm.DEFAULT]["table"]).fetchone()[0]
        if n != len(self.ids): self.ids = np.array([r[0] for r in self._conn().execute("select paper_id from %s" % sm.MODELS[sm.DEFAULT]["table"])], np.int64)
        return n

    def embed(self, text):
        self._model(); return self.sess.embed([text], prefix="q")[0]

    def search(self, text, k=100, desc=None):
        """-> [(paper_id, cosine)] best first; [] when the index is empty. `desc`: query expansion (descriptive sentences); the query vector then is
        the normalised sum of the query and description vectors (same ranking as summing their cosines)."""
        self._model(); v = self.embed(text)
        if desc:
            v = v + self.sess.embed(list(desc), prefix="q").sum(0); v = v / np.linalg.norm(v)
        lit = "[" + ",".join("%.6f" % x for x in v) + "]"; t = sm.MODELS[sm.DEFAULT]["table"]
        db = self._conn(); db.execute("set hnsw.ef_search = %d" % max(40, min(1000, 5 * k)))
        return [(int(i), float(sc)) for i, sc in db.execute(f"select paper_id, 1 - (emb <=> ?::halfvec) from {t} order by emb <=> ?::halfvec limit ?", (lit, lit, k))]
