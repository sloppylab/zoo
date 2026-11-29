"""Meaning search over papers: e5-small query embedding + pgvector HNSW (table paper_vec, halfvec 384, cosine) in Postgres. Vectors come from
data/search_index (built by scripts/search_embed.py) via scripts/pg_load_vectors.py. Needs numpy + onnxruntime + tokenizers + psycopg, so it runs
in mop's venv, not in serve.py's `python -I`: serve.py talks to `py/search_worker.py` (this module behind a stdin/stdout pipe); scripts/eval_search.py
imports it directly."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np, pgdb

HERE = os.path.dirname(os.path.abspath(__file__)); ZOO = os.path.dirname(HERE)
E5 = os.path.expanduser("~/disk/sloppylab/mop/classifiers/v2/emb/e5s")


class Index:
    def __init__(self):
        self.tok = self.sess = None; self.db = None; self.ids = np.zeros(0, np.int64)

    def _model(self):
        if self.sess: return
        from tokenizers import Tokenizer; import onnxruntime as ort
        self.tok = Tokenizer.from_file(f"{E5}/tokenizer.json"); self.tok.enable_truncation(256)
        so = ort.SessionOptions(); so.intra_op_num_threads = 4
        self.sess = ort.InferenceSession(f"{E5}/onnx/model_int8.onnx", so, providers=["CPUExecutionProvider"])

    def _conn(self):
        if self.db is None or self.db.raw.closed: self.db = pgdb.connect(autocommit=True, readonly=True)
        return self.db

    def load(self):
        """Number of vectors in paper_vec; `ids` (paper ids) is refreshed when that number changed."""
        n = self._conn().execute("select count(*) from paper_vec").fetchone()[0]
        if n != len(self.ids): self.ids = np.array([r[0] for r in self._conn().execute("select paper_id from paper_vec")], np.int64)
        return n

    def embed(self, text):
        self._model(); e = self.tok.encode("query: " + text)
        ids = np.array([e.ids], np.int64); am = np.ones_like(ids); feed = {"input_ids": ids, "attention_mask": am}
        if "token_type_ids" in [i.name for i in self.sess.get_inputs()]: feed["token_type_ids"] = np.zeros_like(ids)
        h = self.sess.run(None, feed)[0][0].mean(0); return h / np.linalg.norm(h)

    def search(self, text, k=100):
        """-> [(paper_id, cosine)] best first; [] when the index is empty."""
        v = self.embed(text); lit = "[" + ",".join("%.6f" % x for x in v) + "]"
        db = self._conn(); db.execute("set hnsw.ef_search = %d" % max(40, min(1000, 5 * k)))
        return [(int(i), float(sc)) for i, sc in db.execute("select paper_id, 1 - (emb <=> ?::halfvec) from paper_vec order by emb <=> ?::halfvec limit ?", (lit, lit, k))]
