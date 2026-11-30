#!/usr/bin/env python3
"""Read every safetensors header of a HF repo (HTTP Range, no weight download) into `tensors`.

usage: python3 py/import_tensors.py registry.db <repo_id> <model_slug>
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, re, pgdb, struct, sys, urllib.request, hfnet
from concurrent.futures import ThreadPoolExecutor

HF = "https://huggingface.co"
BYTES = {"F64": 8, "F32": 4, "I32": 4, "BF16": 2, "F16": 2, "I16": 2,
         "F8_E4M3": 1, "F8_E5M2": 1, "F8_E8M0": 1, "I8": 1, "U8": 1, "BOOL": 1}


def rng(url, a, b):
    req = urllib.request.Request(url, headers={"Range": f"bytes={a}-{b}", "User-Agent": "model-registry-edu"})
    with hfnet.urlopen(req, timeout=120) as r:
        return r.read()


def header(url):
    n = struct.unpack("<Q", rng(url, 0, 7))[0]
    return json.loads(rng(url, 8, 7 + n))


def classify(name):
    """-> (component, layer_index, expert_index)"""
    m = re.search(r"layers\.(\d+)\.", name); layer = int(m.group(1)) if m else None
    e = re.search(r"experts\.(\d+)\.", name); expert = int(e.group(1)) if e else None
    n = name
    if n.startswith(("mtp.", "model.mtp", "mtp_")) or ".mtp." in n: comp = "mtp"
    elif re.search(r"(^|\.)(vision|visual)\b|vision_tower|\.visual\.", n): comp = "vision"
    elif "engram.embed" in n: comp = "lookup_table"
    elif "engram" in n: comp = "lookup_proj"
    elif "shared_expert" in n: comp = "shared_expert"
    elif expert is not None or re.search(r"(^|\.)experts\.", n): comp = "routed_expert"   # per-expert tensors, or fused [E,...] tensors (experts.gate_up_proj)
    elif re.search(r"\.(gate|router)\.(weight|bias)|gate\.bias_vl|e_score_correction", n): comp = "router"
    elif re.search(r"linear_attn", n): comp = "linear_attn"
    elif re.search(r"(self_attn|\.attn\.)", n): comp = "attention"
    elif re.search(r"(mlp|ffn)\.", n): comp = "dense_mlp"
    elif re.search(r"embed_tokens|^embed\.", n): comp = "embed_in"
    elif re.search(r"lm_head|^head\.", n): comp = "lm_head"
    elif re.search(r"norm", n): comp = "norm"
    else: comp = "other"
    return comp, layer, expert


def main():
    db_path, repo, slug = sys.argv[1:4]
    db = pgdb.connect(db_path, timeout=900)
    model_id, = db.execute("SELECT id FROM models WHERE slug=?", (slug,)).fetchone()
    art_id, = db.execute("SELECT id FROM artifacts WHERE model_id=? AND format='safetensors' ORDER BY id DESC", (model_id,)).fetchone()
    shards = [r[0] for r in db.execute("SELECT path FROM artifact_files WHERE artifact_id=? ORDER BY path", (art_id,))]

    with ThreadPoolExecutor(8) as ex:
        heads = list(ex.map(lambda p: (p, header(f"{HF}/{repo}/resolve/main/{p}")), shards))

    db.execute("DELETE FROM tensors WHERE artifact_id=?", (art_id,))
    n = 0
    for path, h in heads:
        for name, t in h.items():
            if name == "__metadata__":
                continue
            numel = 1
            for d in t["shape"]:
                numel *= d
            nbytes = t["data_offsets"][1] - t["data_offsets"][0]
            comp, layer, expert = classify(name)
            # logical params: FP4 packed two-per-byte in I8/U8 counts x2; quantization scale tensors are metadata
            if name.endswith((".scale", "_scale_inv")):
                logical = 0
            elif name.endswith(".weight_packed") and t["dtype"] == "I32":     # compressed-tensors int4: 8 weights per int32
                logical = numel * 8
            elif name.endswith(".weight_shape"):
                logical = 0
            elif t["dtype"] in ("I8", "U8"):
                logical = numel * 2
            else:
                logical = numel
            db.execute("INSERT OR IGNORE INTO tensors(artifact_id,name,dtype,shape,n_params,layer_index,component,expert_index,bytes,shard,params_logical) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                       (art_id, name, t["dtype"], json.dumps(t["shape"]), numel, layer, comp, expert, nbytes, path, logical))
            n += 1
    db.commit()
    print(f"{slug}: {n} tensors from {len(shards)} shards")


if __name__ == "__main__":
    main()
