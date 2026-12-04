"""Populate orgs/licenses/papers/datasets/benchmark->dataset links from data already in registry.db + HF dataset API.
Usage: python3 -I py/import_meta.py registry.db [--no-fetch]. Idempotent. Raw API payloads go to raw_imports (source hf_dataset)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import os, pgdb, sys, json, re, hashlib, urllib.request, urllib.parse, concurrent.futures as cf
try: import yaml
except ImportError: yaml = None
db = pgdb.connect(sys.argv[1], timeout=900); db.execute("pragma journal_mode=wal"); db.execute("pragma foreign_keys=on")
FETCH = "--no-fetch" not in sys.argv
db.executescript(open(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "sql", "schema_ext.sql")).read())
cols = {r[1] for r in db.execute("pragma table_info(datasets)")}
for c, t in [("kind","TEXT"),("domain","TEXT"),("org_id","INTEGER"),("gated","INTEGER"),("downloads","INTEGER"),("likes","INTEGER"),
             ("num_rows","INTEGER"),("num_bytes","INTEGER"),("created","TEXT"),("modified","TEXT"),("size_category","TEXT"),
             ("task_categories","TEXT"),("license_raw","TEXT"),("card_text","TEXT"),("fetch_status","TEXT"),
             ("data_from","TEXT"),("data_to","TEXT"),("data_dates_how","TEXT")]:
    if c not in cols: db.execute(f"alter table datasets add column {c} {t}")
db.execute("insert or ignore into sources(name,base_url,priority,default_trust_tier) values('hf_dataset','https://huggingface.co/api/datasets',5,'C')")
SRC = db.execute("select id from sources where name='hf_dataset'").fetchone()[0]
UA = {"User-Agent": "model-registry-edu"}
def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60) as r: return json.loads(r.read())

# ---- 1. models: org, license, papers, frontmatter datasets/base_model
def frontmatter(md):
    m = re.match(r'---\n(.*?)\n---', md, re.S)
    if not m or not yaml: return {}
    try: return yaml.safe_load(m.group(1)) or {}
    except Exception: return {}
want = {}                                   # dataset hf_id -> set(model slug or 'bench:'..)
def lst(x): return [x] if isinstance(x, str) else (x if isinstance(x, list) else [])
for mid, slug, ext in db.execute("select m.id,m.slug,e.external_id from models m join external_ids e on e.model_id=m.id where e.source_id=3"):
    repo = ext
    org = repo.split('/')[0]
    db.execute("insert or ignore into organizations(name,hf_org,website) values(?,?,?)", (org, org, f"https://huggingface.co/{org}"))
    row = db.execute("select id from organizations where hf_org=? or lower(name)=lower(?) order by (hf_org=?) desc limit 1", (org, org, org)).fetchone()   # orgs_apply merges aliases, so hf_org may be set on another row
    if not row: continue
    oid = row[0]
    db.execute("insert or ignore into model_orgs(model_id,org_id) values(?,?)", (mid, oid))
    r = db.execute("select payload from raw_imports where external_id=?", (repo + "#model_info_full",)).fetchone()
    tags = json.loads(r[0]).get("tags", []) if r else []
    rd = db.execute("select payload from raw_imports where external_id=?", (repo + "#README.md",)).fetchone()
    fm = frontmatter(rd[0]) if rd else {}
    for t in tags:
        if t.startswith("license:"):
            sp = t[8:]; db.execute("insert or ignore into licenses(spdx_id,name) values(?,?)", (sp, sp))
            lid = db.execute("select id from licenses where spdx_id=?", (sp,)).fetchone()[0]
            db.execute("update models set license_id=? where id=? and license_id is null", (lid, mid))
        if t.startswith("arxiv:"):
            a = t[6:]; db.execute("insert or ignore into papers(title,arxiv_id,url) values(?,?,?)", ("arXiv:" + a, a, "https://arxiv.org/abs/" + a))
            pid = db.execute("select id from papers where arxiv_id=?", (a,)).fetchone()[0]
            db.execute("insert or ignore into model_papers(model_id,paper_id,role) values(?,?,'references')", (mid, pid))
    for d in lst(fm.get("datasets")): want.setdefault(d, set()).add(slug)
    for b in lst(fm.get("base_model")):
        pr = db.execute("select model_id from external_ids where source_id=3 and external_id=?", (b,)).fetchone()
        if pr and pr[0] != mid: db.execute("insert or ignore into model_relations(child_id,parent_id,relation) values(?,?,'finetune')", (mid, pr[0]))
    for rd_ in (rd[0:1] if rd else []):
        for m in re.findall(r'huggingface\.co/datasets/([\w.-]+/[\w.-]+)', rd_): want.setdefault(m.rstrip('.'), set()).add(slug)
    ri = db.execute("select payload from raw_imports where external_id=?", (repo + "#model_info_full",)).fetchone()
    if ri:
        for e in json.loads(ri[0]).get("evalResults", []):
            i = (e.get("data", e).get("dataset") or {}).get("id") if isinstance(e.get("data", e), dict) else None
            if i: want.setdefault(i, set()).add("eval:" + slug)
for (h,) in db.execute("select hf_dataset_id from benchmarks where hf_dataset_id is not null"): want.setdefault(h, set()).add("bench")
print("candidate dataset ids:", len(want))

# ---- 2. fetch dataset cards + datasets-server info
def fetch(h):
    out = {"id": h}
    try: out["api"] = get("https://huggingface.co/api/datasets/" + h)
    except Exception as e: out["err"] = str(e)[:100]; return out
    try: out["info"] = get("https://datasets-server.huggingface.co/info?dataset=" + urllib.parse.quote(h, safe=""))
    except Exception: pass
    try:
        req = urllib.request.Request(f"https://huggingface.co/datasets/{h}/raw/main/README.md", headers=UA)
        out["readme"] = urllib.request.urlopen(req, timeout=60).read().decode("utf8", "replace")[:60000]
    except Exception: pass
    return out
done = {r[0] for r in db.execute("select hf_id from datasets where fetch_status='ok'")}
todo = [h for h in want if h not in done]
res = []
if FETCH:
    with cf.ThreadPoolExecutor(12) as ex: res = list(ex.map(fetch, todo))
def org_of(h):
    o = h.split('/')[0] if '/' in h else None
    if not o: return None
    db.execute("insert or ignore into organizations(name,hf_org) values(?,?)", (o, o))
    return db.execute("select id from organizations where hf_org=? or name=?", (o, o)).fetchone()[0]
KIND = [("benchmark","eval"),("eval","eval"),("preference","preference"),("dpo","preference"),("reward","preference"),("instruct","sft"),("sft","sft"),
        ("chat","sft"),("reasoning","sft"),("math","sft"),("code","sft"),("pretrain","pretrain"),("corpus","pretrain"),("web","pretrain")]
for o in res:
    h = o["id"]
    if "err" in o:
        db.execute("insert into datasets(name,hf_id,fetch_status) values(?,?,?) on conflict(hf_id) do update set fetch_status=excluded.fetch_status", (h, h, o["err"])); continue
    a = o["api"]; cd = a.get("cardData") or {}
    tags = a.get("tags", [])
    lic = next((t[8:] for t in tags if t.startswith("license:")), None)
    lid = None
    if lic:
        db.execute("insert or ignore into licenses(spdx_id,name) values(?,?)", (lic, lic)); lid = db.execute("select id from licenses where spdx_id=?", (lic,)).fetchone()[0]
    sc = next((t.split(':',1)[1] for t in tags if t.startswith("size_categories:")), None)
    langs = ",".join(t.split(':',1)[1] for t in tags if t.startswith("language:"))
    tc = ",".join(t.split(':',1)[1] for t in tags if t.startswith("task_categories:"))
    mods = ",".join(t.split(':',1)[1] for t in tags if t.startswith("modality:"))
    info = (o.get("info") or {}).get("dataset_info") or {}
    nrows = sum((s.get("num_examples") or 0) for c in info.values() for s in (c.get("splits") or {}).values()) or None
    nbytes = sum((s.get("num_bytes") or 0) for c in info.values() for s in (c.get("splits") or {}).values()) or None
    hay = (h + " " + (a.get("description") or "")[:200]).lower()
    kind = next((k for w, k in KIND if w in hay), None)
    db.execute("""insert into datasets(name,hf_id,url,license_id,size_samples,modality,languages,description,kind,org_id,gated,downloads,likes,num_rows,num_bytes,
        created,modified,size_category,task_categories,license_raw,card_text,fetch_status) values(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,'ok')
        on conflict(hf_id) do update set license_id=excluded.license_id,size_samples=excluded.size_samples,modality=excluded.modality,languages=excluded.languages,
        description=excluded.description,kind=excluded.kind,org_id=excluded.org_id,gated=excluded.gated,downloads=excluded.downloads,likes=excluded.likes,
        num_rows=excluded.num_rows,num_bytes=excluded.num_bytes,created=excluded.created,modified=excluded.modified,size_category=excluded.size_category,
        task_categories=excluded.task_categories,license_raw=excluded.license_raw,card_text=excluded.card_text,fetch_status='ok'""",
        (h.split('/')[-1], h, "https://huggingface.co/datasets/" + h, lid, nrows, mods or None, langs or None,
         (a.get("description") or (o.get("readme") or "")[:400] or None), kind, org_of(h), int(bool(a.get("gated"))), a.get("downloads"), a.get("likes"),
         nrows, nbytes, a.get("createdAt"), a.get("lastModified"), sc, tc or None, lic, o.get("readme"),))
    did = db.execute("select id from datasets where hf_id=?", (h,)).fetchone()[0]
    for t in tags:
        if t.startswith("arxiv:"):
            ax = t[6:]; db.execute("insert or ignore into papers(title,arxiv_id,url) values(?,?,?)", ("arXiv:" + ax, ax, "https://arxiv.org/abs/" + ax))
            db.execute("insert or ignore into dataset_papers values(?,(select id from papers where arxiv_id=?))", (did, ax))
        elif ":" in t and not t.startswith(("license:", "region:")): db.execute("insert or ignore into dataset_tags values(?,?)", (did, t))
    for cfg, c in info.items():
        for sp, s in (c.get("splits") or {}).items():
            db.execute("insert or replace into dataset_splits values(?,?,?,?,?)", (did, cfg, sp, s.get("num_examples"), s.get("num_bytes")))
        for n, f in (c.get("features") or {}).items():
            dt = f.get("dtype") or f.get("_type") if isinstance(f, dict) else str(f)
            db.execute("insert or replace into dataset_features values(?,?,?,?)", (did, cfg, n, dt))
    pl = json.dumps({k: o[k] for k in ("api", "info") if k in o}, sort_keys=True)
    db.execute("insert or ignore into raw_imports(source_id,external_id,payload,payload_sha256) values(?,?,?,?)", (SRC, h, pl, hashlib.sha256(pl.encode()).hexdigest()))

# ---- 3. links: model_datasets (README mentions = 'referenced'), benchmark_datasets
for h, users in want.items():
    r = db.execute("select id from datasets where hf_id=?", (h,)).fetchone()
    if not r: continue
    for u in users:
        if u == "bench": continue
        slug = u.split(":", 1)[-1]; role = "eval" if u.startswith("eval:") else "referenced"
        mr = db.execute("select id from models where slug=?", (slug,)).fetchone()
        if mr: db.execute("insert or ignore into model_datasets(model_id,dataset_id,role) values(?,?,?)", (mr[0], r[0], role))
db.execute("insert or ignore into benchmark_datasets select b.id,d.id from benchmarks b join datasets d on d.hf_id=b.hf_dataset_id")
# kind: benchmark-linked / only-eval datasets are eval; keyword guesses for the rest are suffixed '?' (unverified)
db.execute("update datasets set kind='eval' where id in (select dataset_id from benchmark_datasets) or id in (select dataset_id from model_datasets group by 1 having sum(role!='eval')=0)")
db.execute("update datasets set kind=kind||'?' where kind in ('sft','pretrain','preference')")
db.commit()
for t in ("organizations","licenses","papers","datasets","dataset_splits","dataset_features","model_datasets","benchmark_datasets","model_papers"):
    print(t, db.execute(f"select count(*) from {t}").fetchone()[0])
print("fetch failures:", db.execute("select count(*) from datasets where fetch_status!='ok'").fetchone()[0])
