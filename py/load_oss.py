"""Load true-OSS research JSON (see scratchpad BRIEF schema) into registry.db. Idempotent.
Usage: python3 -I py/load_oss.py registry.db file1.json [file2.json ...]   (files may hold one family or {"families":[...]})"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys, json, datetime
db = pgdb.connect(sys.argv[1], timeout=900); db.execute("pragma foreign_keys=on")
db.execute("insert or ignore into sources(name,base_url,priority,default_trust_tier,notes) values('oss_research','',6,'B','agent research from primary sources; each item carries url')")
SRC = db.execute("select id from sources where name='oss_research'").fetchone()[0]
today = datetime.date.today().isoformat()
def one(q, a=()): r = db.execute(q, a).fetchone(); return r[0] if r else None
def lic(s):
    if not s: return None
    n = norm(s); db.execute("insert or ignore into licenses(spdx_id,name) values(?,?)", (n, s)); return one("select id from licenses where spdx_id=?", (n,))
OSI_CODE = {"apache-2.0","mit","bsd-3-clause","bsd-2-clause","mpl-2.0","gpl-3.0","agpl-3.0","lgpl-3.0","isc","cc0-1.0","cc-by-4.0","cc-by-sa-4.0","odc-by","odc-by-1.0","odbl","cdla-permissive-2.0","cdla-permissive-1.0","unlicense"}
import re
def norm(s):
    x = re.sub(r"[\s_]+", "-", s.strip().lower()).replace("-license", "").replace("-version-", "-")
    x = {"apache-2":"apache-2.0","apache2":"apache-2.0","apache-2.0-license":"apache-2.0","cc-by-4":"cc-by-4.0","cc-by":"cc-by-4.0","odc-by-1.0":"odc-by"}.get(x, x)
    return "apache-2.0" if x.startswith("apache-2") else x
def osi(s): return None if not s else int(norm(s) in OSI_CODE)
def org(name, home=None):
    if not name: return None
    db.execute("insert or ignore into organizations(name,website) values(?,?)", (name, home)); return one("select id from organizations where name=?", (name,))
def dataset(d):
    h = d.get("hf_id"); name = d.get("name") or h
    row = one("select id from datasets where hf_id=?", (h,)) if h else one("select id from datasets where name=? and hf_id is null", (name,))
    vals = (name, d.get("url"), lic(d.get("license")), d.get("tokens"), d.get("docs"), d.get("languages"), d.get("description"), d.get("kind"))
    if row:
        db.execute("update datasets set url=coalesce(url,?),license_id=coalesce(license_id,?),size_tokens=coalesce(size_tokens,?),size_samples=coalesce(size_samples,?),languages=coalesce(languages,?),description=coalesce(description,?),kind=coalesce(nullif(kind,'eval'),?) where id=?",
                   (vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7], row)); return row
    return db.execute("insert into datasets(name,url,license_id,size_tokens,size_samples,languages,description,kind,hf_id) values(?,?,?,?,?,?,?,?,?)", vals + (h,)).lastrowid
def ensure_model(m, fam):
    mid = one("select id from models where slug=?", (m["slug"],))
    if not mid:
        mid = db.execute("insert into models(slug,name,variant,access_type,context_length,knowledge_cutoff,model_card_url) values(?,?,?,?,?,?,?)",
                   (m["slug"], m.get("hf_id") or m["slug"], m.get("variant"), "open_weights", m.get("context_length"), m.get("knowledge_cutoff"), "https://huggingface.co/" + (m.get("hf_id") or ""))).lastrowid
        if m.get("hf_id"): db.execute("insert or ignore into external_ids(model_id,source_id,external_id,url) values(?,3,?,?)", (mid, m["hf_id"], "https://huggingface.co/" + m["hf_id"]))
    else:
        db.execute("update models set context_length=coalesce(context_length,?),knowledge_cutoff=coalesce(knowledge_cutoff,?) where id=?", (m.get("context_length"), m.get("knowledge_cutoff"), mid))
    o = org(fam.get("org"), fam.get("homepage"))
    if o: db.execute("insert or ignore into model_orgs(model_id,org_id) values(?,?)", (mid, o))
    return mid
def alnum(s): return re.sub(r"[^a-z0-9]", "", (s or "").lower())
# Titles that do not start with the series name.
TITLE_KEYS = {"2501.00656": ["olmo2"]}
def title_keys(arxiv_id, title):
    """Series name of a paper: the title up to the first ':' or '(', without 'technical report'; at least 4 alphanumerics."""
    if arxiv_id in TITLE_KEYS: return TITLE_KEYS[arxiv_id]
    k = alnum(re.sub(r"\b(technical|training|tech)?\s*report\b", "", re.split(r"[:(]| - | / ", title)[0], flags=re.I))
    return [k] if len(k) >= 4 else []
def load_family(f):
    fam = f.get("family")
    ds_ids = {}
    for d in f.get("datasets", []):
        did = dataset(d); ds_ids[d.get("hf_id") or d["name"]] = did; ds_ids[d["name"]] = did
        db.execute("delete from dataset_components where parent_id=? and source_id=?", (did, SRC))
        for c in d.get("components", []):
            cid = dataset({"hf_id": c.get("hf_id"), "name": c["name"]}) if c.get("hf_id") else None
            db.execute("insert into dataset_components(parent_id,child_id,name,share_pct,tokens,note,source_id) values(?,?,?,?,?,?,?)", (did, cid, c["name"], c.get("share_pct"), c.get("tokens"), c.get("note"), SRC))
        db.execute("delete from pipeline_steps where dataset_id=? and source_id=?", (did, SRC))
        for p in d.get("pipeline", []):
            db.execute("insert into pipeline_steps(dataset_id,step_order,step_type,tool,params,docs_in,docs_out,tokens_in,tokens_out,source_id,url,notes) values(?,?,?,?,?,?,?,?,?,?,?,?)",
                       (did, p["order"], p["step_type"], p.get("tool"), json.dumps(p.get("params")) if p.get("params") else None, p.get("docs_in"), p.get("docs_out"), p.get("tokens_in"), p.get("tokens_out"), SRC, p.get("url"), p.get("notes")))
    repos = {}
    for r in f.get("code_repos", []):
        db.execute("insert into code_repos(url,name,org_id,kind,license_id,language,framework,last_commit,notes) values(?,?,?,?,?,?,?,?,?) on conflict(url) do update set kind=excluded.kind,license_id=excluded.license_id,last_commit=excluded.last_commit,framework=excluded.framework,notes=excluded.notes",
                   (r["url"], r.get("name"), org(f.get("org")), r.get("kind"), lic(r.get("license")), r.get("language"), r.get("framework"), r.get("last_commit"), r.get("notes")))
        repos[r["url"]] = one("select id from code_repos where url=?", (r["url"],))
    fam_papers = []   # (paper_id, arxiv_id, name keys)
    for p in f.get("papers", []):
        if p.get("arxiv_id"):
            db.execute("insert or ignore into papers(title,arxiv_id,url) values(?,?,?)", (p["title"], p["arxiv_id"], p["url"]))
            db.execute("update papers set title=? where arxiv_id=? and title like 'arXiv:%'", (p["title"], p["arxiv_id"]))
            fam_papers.append((one("select id from papers where arxiv_id=?", (p["arxiv_id"],)), p["arxiv_id"], title_keys(p["arxiv_id"], p["title"])))
    for m in f.get("models", []):
        mid = ensure_model(m, f)
        # Papers are listed per family, so link only with evidence: the paper's name key is in the model's slug/hf_id
        # (tech_report), or the paper's arXiv id appears in the model's own record (references).
        blob, names = json.dumps(m), alnum(m["slug"]) + "|" + alnum(m.get("hf_id"))
        for pid, ax, keys in fam_papers:
            db.execute("delete from model_papers where model_id=? and paper_id=? and role in ('references','tech_report')", (mid, pid))
            role = "tech_report" if any(k in names for k in keys) else "references" if ax in blob else None
            if role: db.execute("insert or ignore into model_papers(model_id,paper_id,role) values(?,?,?)", (mid, pid, role))
        db.execute("delete from model_openness_items where model_id=? and source_id=?", (mid, SRC))
        for comp, it in m.get("openness", {}).items():
            if not one("select 1 from openness_components where name=?", (comp,)): print("unknown component", comp); continue
            st = it.get("status", "unknown"); st = "na" if st in ("n/a","na","N/A") else st; st = st if st in ("open","partial","closed","unknown","na") else "unknown"; l = it.get("license")
            db.execute("insert or replace into model_openness_items(model_id,component,status,license_id,osi_ok,url,evidence,source_id,checked_at) values(?,?,?,?,?,?,?,?,?)",
                       (mid, comp, st, lic(l), osi(l) if comp in ("license","weights") or l else None, it.get("url"), it.get("evidence"), SRC, today))
        db.execute("delete from training_stages where model_id=? and extra::text like '%oss_research%'", (mid,))
        db.execute("delete from model_datasets where model_id=? and role in ('pretrain','midtrain','sft','preference','rl')", (mid,))
        for s in m.get("stages", []):
            db.execute("insert into training_stages(model_id,stage_order,name,objective,tokens,seq_len,global_batch_tokens,steps,optimizer,lr_peak,lr_min,lr_schedule,warmup_steps,weight_decay,precision,framework,extra) values(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                       (mid, s["order"], s["name"], s.get("objective"), s.get("tokens"), s.get("seq_len"), s.get("global_batch_tokens"), s.get("steps"), s.get("optimizer"), s.get("lr_peak"), s.get("lr_min"), s.get("lr_schedule"), s.get("warmup_steps"), s.get("weight_decay"), s.get("precision"), s.get("framework"),
                        json.dumps({"src": "oss_research", "url": s.get("source_url"), "hardware": s.get("hardware"), "gpu_hours": s.get("gpu_hours"), "init_from": s.get("init_from_slug")})))
            for d in s.get("datasets", []):
                did = ds_ids.get(d.get("hf_id") or d["name"]) or dataset({"hf_id": d.get("hf_id"), "name": d["name"], "kind": d.get("role")})
                db.execute("insert or replace into model_datasets(model_id,dataset_id,role,tokens,weight,epochs) values(?,?,?,?,?,?)", (mid, did, d["role"], d.get("tokens"), d.get("weight"), d.get("epochs")))
        c = m.get("checkpoints") or {}
        if c.get("intermediate") and c.get("url"):
            db.execute("insert or ignore into model_checkpoints(model_id,url,kind,hf_revision) values(?,?,'intermediate',?)", (mid, c["url"], c.get("how")))
        for r in m.get("relations", []):
            p = one("select id from models where slug=? or id=(select model_id from external_ids where external_id=? limit 1)", (r["parent_slug_or_hf_id"], r["parent_slug_or_hf_id"]))
            if p and p != mid: db.execute("insert or ignore into model_relations(child_id,parent_id,relation) values(?,?,?)", (mid, p, r["relation"]))
        for url, rid in repos.items(): db.execute("insert or ignore into code_usage(repo_id,model_id,role) select ?,?,kind from code_repos where id=?", (rid, mid, rid))
    al = f.get("alive")
    if al: db.execute("insert or replace into oss_family_status values(?,?,?,?,?,?,?,?)", (fam, f.get("org"), al.get("verdict"), al.get("last_model_release"), al.get("last_code_commit"), al.get("last_data_release"), al.get("evidence"), today))
db.execute("create table if not exists oss_family_status(family text primary key, org text, verdict text, last_model_release text, last_code_commit text, last_data_release text, evidence text, checked_at text)")
db.execute("create table if not exists oss_candidates(name text primary key, org text, verdict text, evidence text, checked_at text)")
for fn in sys.argv[2:]:
    j = json.load(open(fn))
    for c in j.get("other_alive_candidates", []):
        if isinstance(c, dict):
            db.execute("insert or replace into oss_candidates values(?,?,?,?,?)", (c.get("name") or c.get("family"), c.get("org"), c.get("verdict"), json.dumps(c), today))
    for f in (j["families"] if "families" in j else [j]): load_family(f); print("loaded", f.get("family"))
db.commit()
