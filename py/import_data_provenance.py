#!/usr/bin/env python3 -I
"""Data Provenance Initiative (Longpre et al.) -> lineage, licences, languages, domain/task hints for registry datasets. Idempotent, offline.
usage: python3 -I py/import_data_provenance.py registry.db [dpi_dir]
Input: data/data_provenance/ (symlink to ~/backups/loppylab/data-provenance/repo, a sparse clone of github.com/Data-Provenance-Initiative/Data-Provenance-Collection:
  data_summaries/*.json, constants/*.json; Apache-2.0). Parsed only, never executed. Fetch: `git clone --depth 1 --filter=blob:none --sparse <repo>` then
  `git sparse-checkout set data_summaries constants`. Missing dir -> the step is skipped.
Match: DPI entry HF id (Hugging Face URL / Inferred "HF Dataset") -> datasets.hf_id; entries without an HF match: normalized Dataset Name == datasets.name (unique both sides).
Fills only what is empty (curated values stay): license_id (all DPI licences of the dataset agree and map to a licenses row), languages, domain (text sources -> domain_groups,
majority group), org_id (first creator equal to an organization), tags 'dpi-task:<group>'. dataset_relations: registry collection (Collection URL) derived_from its member
datasets; entry 'Derived from Datasets' names that resolve to registry datasets. Every filled value gets a field_provenance row (source 'data_provenance'); relation rows
have no source column, so they get a field_provenance row on the child (field 'relation:<kind>'). Parents that are not registry datasets are not stored, only counted.
Writes data/dpi_candidates.csv: DPI datasets not in the registry that are notable (member of a registry collection, or >= 10k HF downloads)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collections, csv, glob, json, os, re, pgdb, sys, time
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
dpi = sys.argv[2] if len(sys.argv) > 2 else os.path.join(root, "data", "data_provenance")
if not os.path.isdir(os.path.join(dpi, "data_summaries")): print("data provenance: no", dpi, "- skipped"); sys.exit(0)
db = pgdb.connect(sys.argv[1], timeout=900); db.execute("PRAGMA busy_timeout=900000")
norm = lambda s: re.sub(r"[^a-z0-9]", "", (s or "").lower())
def hfid(u):
    m = re.match(r"https?://(?:www\.)?huggingface\.co/datasets/([^?#\s]+)", u or ""); return m.group(1).strip("/").lower() if m else None
entries = []
for f in sorted(glob.glob(os.path.join(dpi, "data_summaries", "*.json"))):
    for v in json.load(open(f, encoding="utf-8")).values():
        im = v.get("Inferred Metadata") or {}
        v["_hf"] = hfid(v.get("Hugging Face URL")) or (im.get("HF Dataset") or "").strip("/").lower() or None
        v["_coll"] = hfid(v.get("Collection URL")); v["_dl"] = im.get("HF Downloads (May 2024)") or 0; entries.append(v)
const = lambda n: json.load(open(os.path.join(dpi, "constants", n), encoding="utf-8"))
dom_of = {norm(s): g for g, ss in const("domain_groups.json").items() if g != "ML Datasets" for s in ss}
task_of = {norm(s): g for g, ss in const("task_groups.json").items() for s in ss}
langs = {r["name"].lower(): r["code"] for r in csv.DictReader(l for l in open(os.path.join(root, "seeds", "languages.csv"), encoding="utf-8") if not l.startswith("#"))}
SPDX = {"Apache License 2.0": "apache-2.0", "MIT License": "mit", "CC BY 4.0": "cc-by-4.0", "CC BY-SA 4.0": "cc-by-sa-4.0", "CC BY-NC 4.0": "cc-by-nc-4.0",
        "CC BY-NC-SA 4.0": "cc-by-nc-sa-4.0", "BSD 3-Clause License": "bsd-3-clause", "CC0 1.0": "cc0-1.0", "CC BY-SA 3.0": "cc-by-sa-3.0", "CC BY 3.0": "cc-by-3.0",
        "GNU General Public License v3.0": "gpl-3.0", "CC BY-NC-SA 3.0": "cc-by-nc-sa-3.0", "CC BY-NC 3.0": "cc-by-nc-3.0", "CC BY-NC-ND 4.0": "cc-by-nc-nd-4.0"}
lic_id = {r[0]: r[1] for r in db.execute("SELECT spdx_id,id FROM licenses WHERE spdx_id IS NOT NULL")}
ds = {r[0]: r[1:] for r in db.execute("SELECT id,hf_id,name,license_id,languages,domain,org_id FROM datasets")}
by_hf = {r[0].lower(): i for i, r in ds.items() if r[0]}
names = collections.defaultdict(list)
for i, r in ds.items(): names[norm(r[1])].append(i)
orgs = {r[1].lower(): r[0] for r in db.execute("SELECT id,name FROM organizations")}
hit = collections.defaultdict(list); n_hf = n_name = 0
dpi_names = collections.Counter(norm(e["Dataset Name"]) for e in entries)
for e in entries:
    i = by_hf.get(e["_hf"] or "")
    if i: n_hf += 1
    else:
        c = names.get(norm(e["Dataset Name"]), [])
        if len(c) == 1 and dpi_names[norm(e["Dataset Name"])] == 1 and norm(e["Dataset Name"]): i = c[0]; n_name += 1
    if i: hit[i].append(e)
fills = []   # (dataset_id, field, value, raw)
rels = set(); unresolved = collections.Counter()
for i, es in hit.items():
    _, name, lic, lg, dom, org = ds[i]
    ids = {SPDX.get(l["License"]) for e in es for l in e["Licenses"] if l["License"] not in ("Unspecified", "")}
    raw = sorted({l["License"] for e in es for l in e["Licenses"]})
    if lic is None and len(ids) == 1 and None not in ids and list(ids)[0] in lic_id: fills.append((i, "license_id", lic_id[list(ids)[0]], raw))
    L = [langs[x.lower()] for e in es for x in e["Languages"] if x.lower() in langs]
    if not lg and L and len({x for e in es for x in e["Languages"]}) <= 40: fills.append((i, "languages", ",".join(dict.fromkeys(L)), None))
    g = collections.Counter(dom_of[norm(s)] for e in es for s in e["Text Sources"] if norm(s) in dom_of)
    if not dom and g and g.most_common(1)[0][1] >= 0.5 * sum(g.values()): fills.append((i, "domain", g.most_common(1)[0][0].lower(), dict(g)))
    if org is None:
        for e in es:
            o = next((orgs[c.lower()] for c in e["Creators"] if c.lower() in orgs), None)
            if o: fills.append((i, "org_id", o, e["Creators"])); break
    T = collections.Counter(task_of[norm(t)] for e in es for t in e["Task Categories"] if norm(t) in task_of)
    for t, _ in T.most_common(3): fills.append((i, "tag", "dpi-task:" + t, None))
for e in entries:
    c = by_hf.get(e["_coll"] or "")
    if c and e["_hf"] and e["_hf"] != e["_coll"]:
        p = by_hf.get(e["_hf"])
        if p and p != c: rels.add((c, p, "derived_from", f'collection {e["Collection"]} member'))
for i, es in hit.items():
    for e in es:
        for pn in e["Derived from Datasets"]:
            c = [j for j in names.get(norm(pn), []) if j != i]
            if len(c) == 1: rels.add((i, c[0], "derived_from", "DPI 'Derived from Datasets': " + pn))
            else: unresolved[pn] += 1
members_of_registry = {e["_hf"] for e in entries if by_hf.get(e["_coll"] or "") and e["_hf"]}
cand = {}
for e in entries:
    h = e["_hf"]
    if not h or h in by_hf: continue
    why = [w for w, ok in (("member of registry collection " + str(e["_coll"]), h in members_of_registry), ("downloads %d" % e["_dl"], e["_dl"] >= 10000)) if ok]
    if why:
        c = cand.setdefault(h, [e["Dataset Name"], h, 0, [], set()]); c[2] = max(c[2], e["_dl"]); c[3] += [w for w in why if w not in c[3]]; c[4].update(l["License"] for l in e["Licenses"])
os.makedirs(os.path.join(root, "data"), exist_ok=True)
with open(os.path.join(root, "data", "dpi_candidates.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f); w.writerow(["name", "hf_id", "hf_downloads_2024-05", "why", "dpi_licenses"])
    for c in sorted(cand.values(), key=lambda c: -c[2]): w.writerow([c[0], c[1], c[2], "; ".join(c[3]), "; ".join(sorted(c[4]))])
cnt = collections.Counter()
for attempt in range(30):   # one short write transaction; retry while the other importer holds the lock
    try:
        cnt.clear()   # pgdb opens the transaction itself
        r = db.execute("SELECT id FROM sources WHERE name='data_provenance'").fetchone()
        if not r:
            db.execute("INSERT INTO sources(name,base_url,priority,license,default_trust_tier,notes) VALUES ('data_provenance','https://github.com/Data-Provenance-Initiative/Data-Provenance-Collection',58,'Apache-2.0','B',"
                       "'Data Provenance Initiative (Longpre et al.) audit: human-annotated licences, sources, creators, derived-from; self-reported where the annotator could not verify')")
            r = db.execute("SELECT id FROM sources WHERE name='data_provenance'").fetchone()
        S = r[0]
        db.execute("DELETE FROM field_provenance WHERE source_id=? AND entity='datasets'", (S,))
        db.execute("DELETE FROM dataset_tags WHERE tag LIKE 'dpi-task:%'")
        for i, fld, val, raw in fills:
            if fld == "tag": cnt["tags"] += db.execute("INSERT OR IGNORE INTO dataset_tags VALUES (?,?)", (i, val)).rowcount; continue
            if not db.execute(f"UPDATE datasets SET {fld}=? WHERE id=? AND ({fld} IS NULL OR {fld}::text='')", (val, i)).rowcount: continue
            cnt[fld] += 1
            db.execute("INSERT INTO field_provenance(entity,entity_id,field,value,raw_value,source_id,method,confidence,fetched_at) VALUES ('datasets',?,?,?,?,?,'import',0.6,date('now'))",
                       (i, fld, json.dumps(val), json.dumps(raw) if raw is not None else None, S))
            if fld == "license_id" and raw: db.execute("UPDATE datasets SET license_raw=? WHERE id=? AND license_raw IS NULL", ("DPI: " + "; ".join(raw), i))
        for c, p, k, note in rels:
            if db.execute("INSERT OR IGNORE INTO dataset_relations VALUES (?,?,?)", (c, p, k)).rowcount:
                cnt["relations"] += 1
                db.execute("INSERT INTO field_provenance(entity,entity_id,field,value,raw_value,source_id,method,confidence,fetched_at) VALUES ('datasets',?,?,?,?,?,'import',0.6,date('now'))",
                           (c, "relation:" + k, json.dumps(p), json.dumps(note), S))
        db.commit(); break
    except pgdb.OperationalError as ex:
        db.rollback()
        if "locked" not in str(ex) or attempt == 29: raise
        time.sleep(5)
print(f"data provenance: {len(entries)} DPI entries, matched {n_hf} by hf id + {n_name} by name -> {len(hit)} registry datasets; added {dict(cnt)}; "
      f"{len(rels)} relations found; unresolved derived-from names {len(unresolved)} ({sum(unresolved.values())} refs); candidates csv {len(cand)}")
