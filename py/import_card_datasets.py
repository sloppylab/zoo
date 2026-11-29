#!/usr/bin/env python3
"""Link open-weights models to registry datasets from the `datasets:` list in their HF model-card metadata (cardData), as role 'referenced'
(the card metadata does not say which stage; training role needs the report text). Models that already have any model_datasets row are skipped.
usage: py/import_card_datasets.py fetch   reads the DB, calls huggingface.co/api/models/<repo> (HF_TOKEN from env), writes seeds/model_dataset_links.csv
                                           (slug,dataset_hf_id,role,source,note); card datasets not in the registry go to the note-less list printed at the end.
       py/import_card_datasets.py apply   inserts the seed rows into model_datasets (idempotent; a dataset_hf_id not in datasets is skipped)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, json, pgdb, re, urllib.request
SEED = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "seeds", "model_dataset_links.csv")
HDR = "# slug,dataset_hf_id,role,source,note: model -> dataset links from the `datasets:` field of the HF model card (role 'referenced': stage not stated). Written by py/import_card_datasets.py fetch.\n"

def get(url):
    h = {"User-Agent": "zoo-registry"}
    if os.environ.get("HF_TOKEN"): h["Authorization"] = "Bearer " + os.environ["HF_TOKEN"]
    with urllib.request.urlopen(urllib.request.Request(url, headers=h), timeout=60) as r: return json.load(r)

def fetch():
    db = pgdb.connect("x"); known = {r[0].lower(): r[0] for r in db.execute("SELECT hf_id FROM datasets WHERE hf_id IS NOT NULL")}
    rows = db.execute("""SELECT m.slug,(SELECT external_id FROM external_ids e WHERE e.model_id=m.id AND e.external_id LIKE '%/%' LIMIT 1) FROM models m
                         WHERE access_type='open_weights' AND NOT EXISTS(SELECT 1 FROM model_datasets d WHERE d.model_id=m.id) ORDER BY slug""").fetchall()
    out, miss, nocard = [], {}, 0
    for slug, repo in rows:
        repo = (repo or "").split(" ")[0]
        if not re.match(r"^[\w.-]+/[\w.-]+$", repo): continue
        try: ds = (get(f"https://huggingface.co/api/models/{repo}").get("cardData") or {}).get("datasets") or []
        except Exception: nocard += 1; continue
        for d in ([ds] if isinstance(ds, str) else ds):
            if isinstance(d, str) and d.lower() in known: out.append([slug, known[d.lower()], "referenced", f"https://huggingface.co/{repo}", "model card metadata datasets list"])
            elif isinstance(d, str): miss.setdefault(d, []).append(slug)
    with open(SEED, "w") as f:
        f.write(HDR); w = csv.writer(f, lineterminator="\n"); w.writerow(["slug", "dataset_hf_id", "role", "source", "note"]); w.writerows(out)
    print("links", len(out), "models", len({r[0] for r in out}), "of", len(rows), "unreachable cards", nocard)
    print("card datasets not in registry:", len(miss), sorted(miss, key=lambda k: -len(miss[k]))[:25])

def apply():
    db = pgdb.connect("x"); n = 0
    for s in csv.DictReader(l for l in open(SEED) if not l.startswith("#")):
        m = db.execute("SELECT id FROM models WHERE slug=?", (s["slug"],)).fetchone(); d = db.execute("SELECT id FROM datasets WHERE hf_id=?", (s["dataset_hf_id"],)).fetchone()
        if m and d: n += db.execute("INSERT INTO model_datasets(model_id,dataset_id,role) VALUES (?,?,?) ON CONFLICT DO NOTHING", (m[0], d[0], s["role"])).rowcount
    db.commit(); print("model_dataset_links: rows added", n)

if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("fetch", "apply"): sys.exit(__doc__)
    fetch() if sys.argv[1] == "fetch" else apply()
