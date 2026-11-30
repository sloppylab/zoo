#!/usr/bin/env python3
"""Load library/arxiv/*/*/extract/effects.v1.json into effects (schema/effects.sql); concept names via library/_effects_concepts.json when present.
Replaces all rows in ONE transaction. usage: .venv/bin/python -I scripts/load_effects.py"""
import glob, json, os, re, sys
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb
COLS = ("paper uid concept concept_name registry change anchor a_label b_label benchmark metric value_a value_b unit delta delta_rel higher_better direction gain "
        "scale params_b tokens_b setting quote section caption fit fit_reason").split()
SIZE = re.compile(r"(?<![\w.])(\d+(?:\.\d+)?)\s*([MB])(?![\w])(?!\s*(?:tokens|tok))", re.I)


def params_of(r):
    """model size in B params from the extractor's value or, failing that, a size like 1.3B / 350M in setting, caption, labels (never tokens)."""
    if r.get("params_b") is not None: return r["params_b"]
    for t in (r.get("scale"), r.get("setting"), r.get("caption"), r.get("a_label"), r.get("section")):
        m = SIZE.search(str(t or ""))
        if m:
            v = float(m.group(1)) * (1 if m.group(2).upper() == "B" else 1e-3)
            if 0.01 <= v <= 2000: return v
    return None


OPAQUE = re.compile(r"^\W*(?:[A-Za-z]{0,2}[-_ ]?\d{0,2}(?:[-.]\d{1,2})?|[A-Za-z])\W*$")   # labels like A, B, M1, 2-3: nothing says what the row is


nz = lambda s: re.sub(r"[^a-z0-9]+", "", str(s or "").lower())


ARROW_DOWN = re.compile(r"↓|\\downarrow|\\\\downarrow|lower is better|\(lower\)", re.I); ARROW_UP = re.compile(r"↑|\\uparrow|higher is better", re.I)
SIGNED = re.compile(r"^\s*[+\-−]\s*\d")


def fix(r):
    """None when the pair is not two absolute values (one side a signed delta cell); else r with direction recomputed from arrows in the header (↓ lower is better)."""
    ta, tb = str(r.get("value_a_text") or ""), str(r.get("value_b_text") or "")
    if bool(SIGNED.match(ta)) != bool(SIGNED.match(tb)): return None
    hdr = "%s %s" % (r.get("benchmark") or "", r.get("metric") or "")
    hb = r.get("higher_better")
    if ARROW_DOWN.search(hdr) and not ARROW_UP.search(hdr): hb = 0
    elif ARROW_UP.search(hdr) and not ARROW_DOWN.search(hdr): hb = 1
    if hb != r.get("higher_better"):
        d = r["value_a"] - r["value_b"]; same = r["direction"] == "same"
        r = dict(r, higher_better=hb, direction="same" if same else ("better" if (d > 0) == bool(hb) else "worse"))
    return r


def load(db=None):
    db = db or pgdb.connect()
    lib = os.environ.get("ZOO_LIBRARY") or os.path.join(ZOO, "library")
    cm = {}
    f = os.path.join(lib, "_effects_concepts.json")
    if os.path.isfile(f): cm = json.load(open(f, encoding="utf-8"))
    rows = []
    for f in sorted(glob.glob(os.path.join(lib, "arxiv", "*", "*", "extract", "effects.v1.json"))):
        o = json.load(open(f, encoding="utf-8"))
        if not o.get("complete"): continue
        for r in o["results"]:
            if OPAQUE.match(r.get("a_label") or "") and OPAQUE.match(r.get("b_label") or ""): continue   # unverifiable pair of opaque row labels
            r = fix(r)
            if r is None: continue
            ch = r.get("concept") or r.get("idea_name") or ""
            m = cm.get(nz(ch)) or {}
            key = m.get("key") or r["idea"]; name = m.get("name") or r.get("idea_name") or ch
            reg = key if not key.startswith("c:") else None
            d = r.get("delta_rel"); gain = None if d is None else round(100 * d * (1 if r["higher_better"] else -1), 3)
            r = dict(r, params_b=params_of(r), concept=key, concept_name=name, registry=reg, change=ch, gain=gain, higher_better=int(r["higher_better"]) if r.get("higher_better") is not None else None)
            rows.append([r.get(c) for c in COLS])
    for st in open(os.path.join(ZOO, "schema", "effects.sql")).read().split(";"):
        if st.strip(): db.execute(st)
    db.execute("delete from effects")
    for r in rows: db.execute("insert into effects (%s) values (%s)" % (",".join(COLS), ",".join("?" * len(COLS))), r)
    db.commit(); return len(rows)


if __name__ == "__main__": print("effects rows:", load())
