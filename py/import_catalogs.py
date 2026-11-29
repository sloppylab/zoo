"""Load external openness catalogues (data/catalogs/*.json) into ext_catalog_entries. Sources: opening-up-chatgpt.github.io (2022-24 snapshot), osai-index.eu (2026-08)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import os, pgdb, sys, json, datetime
db = pgdb.connect(sys.argv[1], timeout=900); today = datetime.date.today().isoformat()
d = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'data', 'catalogs')
for r in json.load(open(d + "/opening_up_chatgpt.json")):
    crit = {k: v[0] for k, v in r.items() if isinstance(v, list)}
    db.execute("insert or replace into ext_catalog_entries values('opening_up_chatgpt',?,?,NULL,?,?,?)", (r["name"], r.get("maker"), json.dumps(crit), r.get("yaml"), today))
for r in json.load(open(d + "/osai_index.json"))["models"]:
    db.execute("insert or replace into ext_catalog_entries values('osai_index',?,?,NULL,?,?,?)", (r["model"], r["maker"], json.dumps({"family": r["family"], "listed_as_fully_open": 1}), "https://www.osai-index.eu", today))
for x in json.load(open(d + "/mot_models.json"))["models"]:
    r = x["release"]; c = x["classification"]
    db.execute("insert or replace into ext_catalog_entries values('mot_isitopen',?,?,NULL,?,?,?)", (r["name"], r.get("producer"), json.dumps({"mof_class": c.get("class"), "label": c.get("label"), "progress": c.get("progress"), "date": r.get("date")}), r.get("huggingface") or r.get("repository"), today))
db.commit(); print(db.execute("select source,count(*) from ext_catalog_entries group by 1").fetchall())
