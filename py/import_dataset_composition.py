#!/usr/bin/env python3 -I
"""Dataset composition from paper tables, lineage and paper links. Idempotent; reads seeds, never the network.
usage: python3 -I py/import_dataset_composition.py registry.db      run after apply_dataset_fixes.py (needs datasets, papers, library/ parsed docs).
1. seeds/dataset_composition.csv (dataset,arxiv,anchor,name_col,value_col,unit,...): one paper table (anchors joined with + when split) -> dataset_components rows of that dataset
   (source 'paper_tables'; earlier rows of the same dataset and source are replaced), plus the dataset_papers link. Values are stored as published:
   unit 'tokens' -> tokens, any other unit (GB, files) stays in the note, share_pct = value / sum over the listed rows.
2. seeds/dataset_relations.csv (child,parent,relation,note): dataset_relations rows. A key that matches no dataset is skipped with a warning.
To add a dataset: one row in the seed (paper, table anchor, the column names). Nothing else."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, json, os, re, pgdb, sys
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
db = pgdb.connect(sys.argv[1], timeout=900); db.execute("PRAGMA foreign_keys=OFF")
def seed(n): return list(csv.DictReader(l for l in open(os.path.join(root, "seeds", n), encoding="utf-8") if not l.startswith("#")))
def find(key):
    k, v = key.split(":", 1)
    r = db.execute("SELECT id FROM datasets WHERE lower(hf_id)=lower(?)" if k == "hf" else "SELECT id FROM datasets WHERE name=?", (v,)).fetchall()
    return r[0][0] if len(r) == 1 else None
def num(s):
    s = re.sub(r"[,\s]", "", s or "")
    try: return float(s)
    except ValueError: return None
def gb(x): return f"{x:,.3f}".rstrip("0").rstrip(".") if x < 1 else f"{x:,.2f}".rstrip("0").rstrip(".")
src = db.execute("SELECT id FROM sources WHERE name='paper_tables'").fetchone()
if not src: db.execute("INSERT INTO sources(name,priority,default_trust_tier,notes) VALUES ('paper_tables',55,'B','tables parsed from papers')"); src = db.execute("SELECT id FROM sources WHERE name='paper_tables'").fetchone()
SRC = src[0]
ncomp = nrel = npap = 0
for r in seed("dataset_composition.csv"):
    did = find(r["dataset"])
    path = os.path.join(root, "library", "arxiv", r["arxiv"].split(".")[0], r["arxiv"], "parsed", "doc.json")
    if did is None or not os.path.exists(path): print("warn: skipped", r["dataset"], r["arxiv"]); continue
    chunks = {c.get("anchor"): c for c in json.load(open(path))["chunks"] if c.get("table")}
    parts = [chunks[a] for a in r["anchor"].split("+") if a in chunks]   # a table the parser split over pages: anchors joined with +
    if not parts or len(parts) != len(r["anchor"].split("+")): print("warn: no table", r["arxiv"], r["anchor"]); continue
    cols = parts[0]["table"]["columns"]
    try: ix = {k: cols.index(r[k]) for k in ("name_col", "value_col")} | {k: cols.index(r[k]) for k in ("files_col", "aux_col") if r[k]}
    except ValueError as e: print("warn: column missing", r["arxiv"], e); continue
    rows = []
    for row in (x for c in parts for x in c["table"]["rows"]):
        cell = lambda k: row[ix[k]]["text"].strip() if k in ix and ix[k] < len(row) else ""
        name, v = cell("name_col"), num(cell("value_col"))
        if name and v is not None: rows.append((name, v, cell("files_col"), cell("aux_col")))
    tot = sum(v for _, v, _, _ in rows)
    db.execute("DELETE FROM dataset_components WHERE parent_id=? AND source_id=?", (did, SRC))
    for name, v, files, aux in rows:
        tok = int(v) if r["unit"] == "tokens" else None
        parts = [] if tok is not None else [f"{gb(v)} {r['unit']} {r['value_label']}"]
        if files: parts.append(f"{files} files")
        if aux: parts.append(f"{aux} {r['unit']} {r['aux_label']}")
        note = "; ".join(parts) + f" (arXiv {r['arxiv']} {r['anchor']})"
        db.execute("INSERT INTO dataset_components(parent_id,name,tokens,share_pct,note,source_id) VALUES (?,?,?,?,?,?)",
                   (did, name, tok, round(100 * v / tot, 4), note, SRC)); ncomp += 1
    if rows: db.execute("UPDATE dataset_components SET note=note||' | '||? WHERE id=(SELECT min(id) FROM dataset_components WHERE parent_id=? AND source_id=?)", (r["note"], did, SRC))
    p = db.execute("SELECT id FROM papers WHERE arxiv_id=?", (r["arxiv"],)).fetchone()
    if p: npap += db.execute("INSERT OR IGNORE INTO dataset_papers VALUES (?,?)", (did, p[0])).rowcount
    else: print("warn: paper not in registry", r["arxiv"])
for r in seed("dataset_relations.csv"):
    c, p = find(r["child"]), find(r["parent"])
    if c is None or p is None: print("warn: relation skipped", r["child"], r["parent"]); continue
    nrel += db.execute("INSERT OR IGNORE INTO dataset_relations VALUES (?,?,?)", (c, p, r["relation"])).rowcount
db.commit()
print(f"dataset composition: {ncomp} components, {npap} paper links, {nrel} new relations")
