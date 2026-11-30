#!/usr/bin/env python3
"""Load published data-ablation results (data/research/dataset_quality/*.json, FORMAT.md) into dataset_quality_evals.
usage: python3 -I py/import_dataset_quality.py registry.db [dir]     idempotent (rebuilds the table)
Each row = (dataset, variant) trained at a fixed model size + token budget, scored on a benchmark. Datasets are matched by hf_id, else by name; unknown hf_ids are added
to `datasets` (kind 'pretrain', name from the paper) so they can be browsed; rows without any dataset id keep the printed name only."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glob, json, os, pgdb, sys
db = pgdb.connect(sys.argv[1], timeout=900); d = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data", "research", "dataset_quality")
db.executescript("""DROP TABLE IF EXISTS dataset_quality_evals;
CREATE TABLE dataset_quality_evals(id INTEGER PRIMARY KEY, dataset_id INTEGER REFERENCES datasets, dataset_label TEXT, variant TEXT,
  paper TEXT, url TEXT, setup_ref TEXT, model_params REAL, train_tokens REAL, arch TEXT, harness TEXT,
  benchmark TEXT, n_shot INTEGER, value REAL, metric TEXT, rank_in_setup INTEGER, n_in_setup INTEGER, notes TEXT, file TEXT);""")
n = 0
for f in sorted(glob.glob(os.path.join(d, "*.json"))):
    j = json.load(open(f)); p = j.get("paper", {})
    for s in j.get("setups", []):
        rows = []
        for r in s.get("rows", []):
            if not isinstance(r.get("value"), (int, float)): continue
            h = r.get("hf_id"); did = None
            if h:
                did = (db.execute("SELECT id FROM datasets WHERE lower(hf_id)=lower(?)", (h,)).fetchone() or [None])[0]
                if did is None:
                    did = db.execute("INSERT INTO datasets(name,hf_id,url,kind) VALUES (?,?,?, 'pretrain')", (r["dataset"], h, "https://huggingface.co/datasets/" + h)).lastrowid
            else:
                did = (db.execute("SELECT id FROM datasets WHERE lower(name)=lower(?)", (r["dataset"],)).fetchone() or [None])[0]
            rows.append((did, r["dataset"], r.get("variant"), p.get("title"), p.get("url"), s.get("ref"), s.get("model_params"), s.get("train_tokens"), s.get("arch"),
                         s.get("harness"), r.get("benchmark"), r.get("n_shot"), r["value"], r.get("metric"), r.get("notes") or s.get("source_quote"), os.path.basename(f)))
        # rank datasets within this setup per (benchmark, metric) (higher = better)
        by = {}
        for i, r in enumerate(rows): by.setdefault((r[10], r[13]), []).append(i)
        rank = {}
        for b, ix in by.items():
            for k, i in enumerate(sorted(ix, key=lambda i: -rows[i][12])): rank[i] = (k + 1, len(ix))
        for i, r in enumerate(rows):
            db.execute("""INSERT INTO dataset_quality_evals(dataset_id,dataset_label,variant,paper,url,setup_ref,model_params,train_tokens,arch,harness,benchmark,n_shot,value,metric,notes,file,rank_in_setup,n_in_setup)
                          VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""", r + rank[i]); n += 1
db.commit()
print("dataset_quality_evals:", n, "rows;", db.execute("SELECT count(DISTINCT coalesce(dataset_id::text,dataset_label)) FROM dataset_quality_evals").fetchone()[0], "datasets")
