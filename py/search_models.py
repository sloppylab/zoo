"""Embedding models for meaning search: one place for path, pooling, prefixes and dimension. Used by scripts/search_embed.py, scripts/search_bakeoff.py, py/search_sem.py.
Models live in ~/backups/loppylab/models/<name>/{model.onnx,tokenizer.json} (e5s: mop's classifiers/v2/emb/e5s)."""
import os
import numpy as np

MODELS_DIR = os.path.expanduser("~/backups/loppylab/models")
E5S = os.path.expanduser("~/disk/sloppylab/mop/classifiers/v2/emb/e5s")
BGE_Q = "Represent this sentence for searching relevant passages: "
MODELS = {
    "e5-small":   dict(dir=E5S, onnx="onnx/model_int8.onnx", pool="mean", q="query: ", p="passage: ", dim=384, pad=1, table="paper_vec", idx=""),
    "bge-small":  dict(dir=f"{MODELS_DIR}/bge-small-en-v1.5", onnx="model.onnx", pool="cls", q=BGE_Q, p="", dim=384, pad=0, table="paper_vec_bge_small", idx="bge-small"),
    "gte-small":  dict(dir=f"{MODELS_DIR}/gte-small", onnx="model.onnx", pool="mean", q="", p="", dim=384, pad=0, table="paper_vec_gte_small", idx="gte-small"),
    "e5-base":    dict(dir=f"{MODELS_DIR}/e5-base-v2", onnx="model.onnx", pool="mean", q="query: ", p="passage: ", dim=768, pad=0, table="paper_vec_e5_base", idx="e5-base"),
    "gte-base":   dict(dir=f"{MODELS_DIR}/gte-base-en-v1.5", onnx="model.onnx", pool="cls", q="", p="", dim=768, pad=0, table="paper_vec_gte_base", idx="gte-base"),
}


DEFAULT = os.environ.get("ZOO_SEARCH_MODEL", "bge-small")   # the model the live search uses (table, index dir and query prefix follow it)
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def index_dir(name): return os.path.join(ZOO, "data/search_index", MODELS[name]["idx"])


class Embedder:
    def __init__(self, name, maxtok=256, threads=10):
        import onnxruntime as ort
        from tokenizers import Tokenizer
        self.name = name; self.c = MODELS[name]
        self.tok = Tokenizer.from_file(f"{self.c['dir']}/tokenizer.json"); self.tok.enable_truncation(maxtok); self.tok.no_padding()
        so = ort.SessionOptions(); so.intra_op_num_threads = threads
        self.sess = ort.InferenceSession(f"{self.c['dir']}/{self.c['onnx']}", so, providers=["CPUExecutionProvider"])
        self.inp = [i.name for i in self.sess.get_inputs()]

    def _run(self, ids, am):
        feed = {"input_ids": ids, "attention_mask": am}
        if "token_type_ids" in self.inp: feed["token_type_ids"] = np.zeros_like(ids)
        h = self.sess.run(None, feed)[0]
        if self.c["pool"] == "cls": v = h[:, 0]
        else: m = am[..., None]; v = (h * m).sum(1) / m.sum(1)
        return v / np.linalg.norm(v, axis=1, keepdims=True)

    def embed(self, texts, bs=32, prefix="p"):
        """Texts (without prefix) -> float32 n x dim, L2-normalised. prefix 'p' passage, 'q' query."""
        pre = self.c[prefix]; enc = [self.tok.encode(pre + t) for t in texts]
        out = np.zeros((len(texts), self.c["dim"]), np.float32); order = sorted(range(len(texts)), key=lambda i: len(enc[i].ids))
        for s in range(0, len(order), bs):
            ix = order[s:s + bs]; L = max(len(enc[i].ids) for i in ix)
            ids = np.full((len(ix), L), self.c["pad"], np.int64); am = np.zeros((len(ix), L), np.int64)
            for r, i in enumerate(ix): n = len(enc[i].ids); ids[r, :n] = enc[i].ids; am[r, :n] = 1
            out[ix] = self._run(ids, am)
        return out


def passage_text(t, a): return (t or "").strip() + ". " + " ".join((a or "").split())[:1500]
