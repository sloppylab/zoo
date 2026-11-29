#!/usr/bin/env python3
"""Openness class per model (one axis, computed, with the reason). usage: python3 -I py/classify_models.py registry.db     idempotent; run after load_oss/regrade.
Classes (most open first):
  fully_open          true OSS: weights + data + code + recipe all open (v_model_openness.true_oss=1)
  open_science        open weights AND substantial data/code released (pretrain data open/partial AND training or data-pipeline code open/partial), but not every part
  open_weights_permissive   weights under an OSI license (Apache-2.0, MIT, BSD, ...), data/code closed or unaudited
  open_weights_restricted   weights downloadable, commercial use allowed under a custom / use-restricted license (Llama, Gemma, Qwen license, OpenRAIL, NVIDIA Open Model)
  open_weights_noncommercial  weights downloadable for research / non-commercial use only (CC-BY-NC, ResearchRAIL, ...)
  open_weights_unknown_license  weights public, license not determined yet
  proprietary         API only, weights not released
Orthogonal flags: gated (HF click-through/approval), noncommercial, license_kind (osi|restricted|noncommercial|unknown).
License comes from models.license_id, else the HF 'license:' tag (stored raw payload or public API)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, re, pgdb, sys, urllib.request
db = pgdb.connect(sys.argv[1], timeout=900)
for c, d in [("openness_class", "TEXT"), ("openness_reason", "TEXT"), ("gated", "INTEGER"), ("license_kind", "TEXT"), ("license_tag", "TEXT")]:
    if c not in {r[1] for r in db.execute("PRAGMA table_info(models)")}: db.execute(f"ALTER TABLE models ADD COLUMN {c} {d}")
OSI = {"apache-2.0", "mit", "bsd-2-clause", "bsd-3-clause", "isc", "mpl-2.0", "unlicense", "gpl-3.0", "lgpl-3.0", "agpl-3.0", "bsl-1.0", "artistic-2.0", "ecl-2.0", "zlib", "cc0-1.0", "0bsd"}
NC = re.compile(r"nc|non-?commercial|research", re.I)
def hfinfo(repo):
    r = db.execute("SELECT payload FROM raw_imports WHERE external_id=?", (repo + "#model_info_full",)).fetchone()
    if r:
        try:
            j = json.loads(r[0]); return json.loads(j) if isinstance(j, str) else j
        except Exception: pass
    try: return json.load(urllib.request.urlopen(urllib.request.Request(f"https://huggingface.co/api/models/{repo}", headers={"User-Agent": "model-registry-edu"}), timeout=60))
    except Exception: return None
oi = {}
for mid, comp, st in db.execute("SELECT model_id, component, status FROM model_openness_items"): oi.setdefault(mid, {})[comp] = st
tv = dict(db.execute("SELECT model_id, true_oss FROM v_model_openness"))
counts = {}
for mid, slug, access, lic in db.execute("SELECT m.id, m.slug, m.access_type, lower(l.spdx_id) FROM models m LEFT JOIN licenses l ON l.id=m.license_id").fetchall():
    repo = (db.execute("SELECT min(external_id) FROM external_ids WHERE model_id=? AND external_id LIKE '%/%' AND external_id NOT LIKE '%#%' AND external_id NOT LIKE '% %'", (mid,)).fetchone() or [None])[0]
    info = hfinfo(repo) if repo and access != "api_only" else None
    tag = next((t.split(":", 1)[1] for t in (info or {}).get("tags", []) if t.startswith("license:")), None)
    gated = int(bool(info.get("gated"))) if info else None
    L = (tag or lic or "").lower() or None
    if L in ("other", None) and lic and lic not in ("other",): L = lic
    lk = None if not L else "osi" if L in OSI else "noncommercial" if NC.search(L) else "restricted"
    o = oi.get(mid, {}); t = tv.get(mid)
    data_open = o.get("pretrain_data") in ("open", "partial"); code_open = o.get("train_code") in ("open", "partial") or o.get("data_pipeline_code") in ("open", "partial")
    if access == "api_only":
        cls, why = "proprietary", "API only; weights not released"
    elif t == 1:
        cls, why = "fully_open", "true OSS: all required components open (see Openness tab)"
    elif o and data_open and code_open:
        blk = db.execute("SELECT blockers, unchecked FROM v_model_openness WHERE model_id=?", (mid,)).fetchone()
        cls, why = "open_science", "weights + pretraining data + code released; " + (f"not fully open: {blk[0]}" if blk and blk[0] else f"undecided, unchecked: {blk[1]}" if blk and blk[1] else "")
    elif lk == "osi":
        cls, why = "open_weights_permissive", f"weights under {L} (OSI license)" + ("; data/code closed" if o else "")
    elif lk == "noncommercial":
        cls, why = "open_weights_noncommercial", f"weights under {L}: research / non-commercial use only"
    elif lk == "restricted":
        cls, why = "open_weights_restricted", f"weights under {L}: commercial use allowed with a custom license / usage rules"
    else:
        cls, why = "open_weights_unknown_license", "weights public; license not determined"
    if cls.startswith("open_weights") and not o: why += "; data/code not audited yet"
    if gated: why += "; gated on HF (accept terms / approval)"
    db.execute("UPDATE models SET openness_class=?, openness_reason=?, gated=?, license_kind=?, license_tag=? WHERE id=?", (cls, why, gated, lk, L, mid))
    counts[cls] = counts.get(cls, 0) + 1
db.commit(); print("classify_models:", counts)
