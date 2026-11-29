"""Meaning search over papers: e5-small query embedding + dot product against the int8 vectors of data/search_index (built by
scripts/search_embed.py). Needs numpy + onnxruntime + tokenizers, so it runs in mop's venv, not in serve.py's `python3 -I`:
serve.py talks to `py/search_worker.py` (this module behind a stdin/stdout pipe); scripts/eval_search.py imports it directly."""
import glob, os
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__)); ZOO = os.path.dirname(HERE)
IDX = os.path.join(ZOO, "data/search_index"); SCALE = 300
E5 = os.path.expanduser("~/disk/sloppylab/mop/classifiers/v2/emb/e5s")


class Index:
    def __init__(self):
        self.tok = self.sess = None; self.sig = None; self.ids = np.zeros(0, np.int64); self.vec = np.zeros((0, 384), np.float32)

    def _model(self):
        if self.sess: return
        from tokenizers import Tokenizer; import onnxruntime as ort
        self.tok = Tokenizer.from_file(f"{E5}/tokenizer.json"); self.tok.enable_truncation(256)
        so = ort.SessionOptions(); so.intra_op_num_threads = 4
        self.sess = ort.InferenceSession(f"{E5}/onnx/model_int8.onnx", so, providers=["CPUExecutionProvider"])

    def load(self):
        """(Re)load finished chunks when their set changed. Returns the number of vectors."""
        fs = sorted(glob.glob(f"{IDX}/vec.[0-9][0-9][0-9].npy"))
        if fs == self.sig: return len(self.ids)
        ids, vec = [], []
        for f in fs:
            ids.append(np.load(f.replace("vec.", "ids."))); vec.append(np.load(f).astype(np.float32) / SCALE)
        self.sig = fs
        if ids:
            self.ids = np.concatenate(ids); self.vec = np.concatenate(vec)
            self.ids, keep = np.unique(self.ids, return_index=True); self.vec = self.vec[keep]   # chunk 900 (gold) may repeat later chunks
        return len(self.ids)

    def embed(self, text):
        self._model(); e = self.tok.encode("query: " + text)
        ids = np.array([e.ids], np.int64); am = np.ones_like(ids); feed = {"input_ids": ids, "attention_mask": am}
        if "token_type_ids" in [i.name for i in self.sess.get_inputs()]: feed["token_type_ids"] = np.zeros_like(ids)
        h = self.sess.run(None, feed)[0][0].mean(0); return h / np.linalg.norm(h)

    def search(self, text, k=100):
        """-> [(paper_id, cosine)] best first; [] when the index is empty."""
        if not self.load(): return []
        s = self.vec @ self.embed(text); top = np.argpartition(-s, min(k, len(s) - 1))[:k]; top = top[np.argsort(-s[top])]
        return [(int(self.ids[i]), float(s[i])) for i in top]
