"""Build catalogue JSON from registry.db (used live by serve.py; CLI dumps static files). Usage: python3 -I py/export_catalog.py registry.db outdir"""
import re, os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys, json, os
# Raw config.json keys that facets.js needs for architecture detection (QK-norm, norm kind, NoPE, ALiBi, SSM) but that have no
# param_definitions row. Additive: exported as model["cfg"] = {key: value}; text_config wins over a top-level key of the same name.
CFG_KEYS = ("use_qk_norm", "qk_norm", "qk_layernorm", "apply_qk_norm", "normalize_qk_projections", "qk_norm_type",
            "rms_norm_eps", "layer_norm_eps", "layer_norm_epsilon", "norm_type", "layer_norm_type", "normalization_layer_name", "do_layer_norm_before",
            "alibi", "position_embedding_type", "positional_embedding_type", "no_rope_layers", "no_rope_layer_interval", "nope_layer_interval",
            "mla_use_nope", "full_nope", "hybrid_override_pattern", "layers_block_type", "mamba_d_state", "mamba_n_heads", "mamba_num_heads", "ssm_state_size")
def raw_cfg(db, mid):
    r = db.execute("select r.payload from raw_imports r join external_ids e on e.external_id||'#config.json'=r.external_id where e.model_id=? order by r.id desc limit 1", (mid,)).fetchone()
    if not r: return {}
    try: c = json.loads(r[0])
    except Exception: return {}
    if not isinstance(c, dict): return {}
    t = c.get("text_config") if isinstance(c.get("text_config"), dict) else {}
    return {k: (t[k] if k in t else c[k]) for k in CFG_KEYS if k in t or k in c}
def model_lang(db, mid):
    """languages of one model, three kinds of evidence apart (py/import_languages.py): c claimed, t trained, m measured; None when nothing is known"""
    rows = db.execute("select lang,evidence,source,ref,role,value,n,raw,url,eval_id from model_languages where model_id=? order by evidence,lang", (mid,)).fetchall()
    dt = db.execute("select count(distinct dataset_id) from model_datasets where model_id=? and role in ('pretrain','midtrain','anneal','sft','preference','rl')", (mid,)).fetchone()[0]
    du = db.execute("""select count(distinct md.dataset_id) from model_datasets md where md.model_id=? and md.role in ('pretrain','midtrain','anneal','sft','preference','rl')
                       and not exists (select 1 from dataset_languages dl where dl.dataset_id=md.dataset_id)""", (mid,)).fetchone()[0]
    if not rows and not dt: return None
    c, t, m = [], {}, []
    for r in rows:
        if r[1] == "claimed": c.append({"l": r[0], "s": r[2], "r": r[3], "raw": r[7], "u": r[8], "n": r[6]})
        elif r[1] == "trained": t.setdefault(r[0], []).append(int(r[3]))
        else: m.append({"l": r[0], "b": r[3], "v": r[5], "e": r[9], "u": r[8], "raw": r[7], "n": r[6]})
    return {"c": c, "t": [[k, v] for k, v in t.items()], "m": m, "dt": dt, "du": du}
def build_lang(path):
    """GET /api/languages: per language the models that claim / were trained on / were measured in it, best scores, and the datasets"""
    db = pgdb.connect("file:%s?mode=ro" % path, uri=True, timeout=30); db.row_factory = pgdb.Row
    if not db.execute("select 1 from sqlite_master where name='model_languages'").fetchone(): return {"languages": [], "benches": []}
    q = lambda s, a=(): [dict(r) for r in db.execute(s, a)]
    langs = {r["code"]: dict(r, claimed=[], trained=[], measured=[], datasets=[], benches=[]) for r in db.execute("select code,name,iso3,family,script from languages")}
    for r in db.execute("select model_id,lang,evidence from model_languages group by model_id,lang,evidence"):
        l = langs.get(r[1])
        if l: l[{"claimed": "claimed", "trained": "trained", "measured": "measured"}[r[2]]].append(r[0])
    for r in db.execute("""select m.model_id,m.lang,m.value v,m.ref b,m.eval_id e from model_languages m where m.evidence='measured' order by m.value desc"""):
        l = langs.get(r[1])
        if l and r[1] != "mul": l.setdefault("scores", []).append({"m": r[0], "b": r[3], "v": r[2], "e": r[4]})
    for r in db.execute("select dataset_id,lang,share,n from dataset_languages"):
        l = langs.get(r[1])
        if l: l["datasets"].append([r[0], r[2], r[3]])
    for r in db.execute("select b.id,b.name,bl.lang,bl.n from benchmark_languages bl join benchmarks b on b.id=bl.benchmark_id"):
        l = langs.get(r[2])
        if l: l["benches"].append({"id": r[0], "name": r[1]})
    out = []
    for l in langs.values():
        for k in ("claimed", "trained", "measured"): l[k] = sorted(set(l[k]))
        l["scores"] = l.get("scores", [])
        if l["claimed"] or l["trained"] or l["measured"] or l["datasets"] or l["benches"]: out.append(l)
    out.sort(key=lambda l: (-len(l["claimed"]) - len(l["measured"]) - len(l["trained"]), l["code"]))
    return {"languages": out}
def release_date_of(db, mid, m):
    """(date, approx). The stored date is a first-seen date when its provenance is 'legacy' (ingest day); then a YYMM stamp
    in the model name (pixtral-large-2502) is the better release date. approx=True for HF created_at and name-derived dates."""
    import re
    rel = m["release_date"]
    meth = {r[0] for r in db.execute("select method from field_provenance where entity='models' and entity_id=? and field='release_date'", (mid,))}
    if "legacy" in meth and not (meth - {"legacy"}):
        t = re.search(r"(?<![0-9])(2[3-6])(0[1-9]|1[0-2])(?![0-9])", m["slug"])
        if t:
            d = "20%s-%s-01" % (t.group(1), t.group(2))
            if rel is None or rel[:7] != d[:7]: return d, True
    return rel, "hf_created_at" in meth

def build(path):
    db = pgdb.connect("file:%s?mode=ro" % path, uri=True, timeout=30); db.row_factory = pgdb.Row
    def q(s, a=()): return [dict(r) for r in db.execute(s, a)]
    def cut(s, n): return s if not s or len(s) <= n else s[:n - 1] + "…"
    comps = q("select name,required_for_true_oss req,license_gate gate,description from openness_components order by required_for_true_oss desc, ctid")
    res = {r["model_id"] for r in db.execute("select distinct model_id from model_openness_items")}
    models, dsused = [], set()
    has_lang = bool(db.execute("select 1 from sqlite_master where name='model_languages'").fetchone())
    for m in q("select * from models order by release_date desc"):
        mid = m["id"]; v = q("select * from v_model_openness where model_id=?", (mid,))[0]
        org = q("select o.name from model_orgs mo join organizations o on o.id=mo.org_id where mo.model_id=? limit 1", (mid,))
        lic = q("select spdx_id from licenses where id=?", (m["license_id"],)) if m["license_id"] else []
        items = {r["component"]: {"s": r["status"], "l": (db.execute("select spdx_id from licenses where id=?", (r["license_id"],)).fetchone() or [None])[0] if r["license_id"] else None, "osi": r["osi_ok"], "u": r["url"], "e": cut(r["evidence"], 420), "n": cut(r["notes"], 200)} for r in q("select * from model_openness_items where model_id=?", (mid,))}
        facts = {k: v for k, v in m.items() if v not in (None, "") and k not in ("id", "extra", "created_at", "updated_at", "license_id", "family_id")}
        params = q("select d.section,p.key,p.stage,p.value_int, p.value_real, p.value_text, p.value_json,d.unit,p.is_computed comp from model_params p left join param_definitions d on d.key=p.key where p.model_id=? order by d.section,p.key", (mid,))
        for p in params:
            p["val"] = next((p[k] for k in ("value_int", "value_real", "value_text", "value_json") if p[k] is not None), None)
            if isinstance(p["val"], str) and re.fullmatch(r"-?\d+(\.\d+)?", p["val"]) and p["value_json"] == p["val"]: p["val"] = float(p["val"]) if "." in p["val"] else int(p["val"])   # SQLite kept numbers typed in the JSON column
            for k in ("value_int", "value_real", "value_text", "value_json"): del p[k]
            if isinstance(p["val"], str): p["val"] = cut(p["val"], 160)
        layers = q("select stack,block_type,attention_scope,ffn_type,count(*) n,max(num_experts) experts,max(top_k) topk,max(\"window\") win from model_layers where model_id=? group by stack,block_type,attention_scope,ffn_type", (mid,))
        brk = q("select component,params_logical,dtype,bytes,used_per_token from param_breakdown where model_id=?", (mid,))
        arts = q("select a.format,a.dtype,a.quant_method,a.quant_bits,a.total_size_bytes,a.shard_count,a.url,(select count(*) from tensors t where t.artifact_id=a.id) tensors from artifacts a where a.model_id=?", (mid,))
        api = []
        for o in q("select id,provider,api_model_id,is_first_party,context_length,max_output_tokens,quantization,as_of,source_url from api_offerings where model_id=?", (mid,)):
            o["prices"] = q("select token_kind,time_window,context_min,context_max,usd_per_mtok from api_prices where offering_id=? order by token_kind", (o["id"],)); api.append(o)
        orep = q("select provider,tag,quantization,context_length,price_in,price_out,uptime_1d,latency_30m,throughput_30m,taken_at from or_endpoint_snapshots where model_id=? and taken_at=(select max(taken_at) from or_endpoint_snapshots where model_id=?)", (mid, mid))
        comp = q("select scope,basis,method,training_tokens,params_active_used,compute_flop,hardware_count,gpu_hours,wallclock_days,mfu,cost_usd,energy_kwh,source_url,notes from training_compute where model_id=?", (mid,))
        der = q("select metric,scenario,value,unit,method from derived_metrics where model_id=? order by metric, id limit 400", (mid,))
        for d in der: d["scenario"] = cut(d["scenario"], 140)
        alias = q("select alias,reasoning_effort eff,checkpoint,(select name from sources where id=a.source_id) src from model_aliases a where model_id=? order by alias", (mid,))
        extid = q("select (select name from sources where id=e.source_id) src,external_id,url from external_ids e where model_id=?", (mid,))
        rel = q("select 'parent' dir,m2.slug,r.relation from model_relations r join models m2 on m2.id=r.parent_id where r.child_id=? union all select 'child',m2.slug,r.relation from model_relations r join models m2 on m2.id=r.child_id where r.parent_id=?", (mid, mid))
        tags = [r[0] for r in db.execute("select t.name from model_tags mt join tags t on t.id=mt.tag_id where mt.model_id=?", (mid,))]
        stages = []
        for s in q("select * from training_stages where model_id=? order by stage_order", (mid,)):
            ex = json.loads(s["extra"]) if s["extra"] else {}
            stages.append({k: s[k] for k in ("stage_order", "name", "objective", "tokens", "seq_len", "global_batch_tokens", "steps", "optimizer", "lr_peak", "lr_min", "lr_schedule", "warmup_steps", "weight_decay", "precision", "framework")} | {"hw": ex.get("hardware"), "gpuh": ex.get("gpu_hours"), "url": ex.get("url")})
        mds = q("select dataset_id,role,tokens,weight,epochs from model_datasets where model_id=? order by role", (mid,))
        for d in mds: dsused.add(d["dataset_id"])
        ev = q("select b.name||coalesce(' '||b.version,'') bench,b.category cat,e.subset,e.metric,e.value_pct v,e.value raw,e.reasoning_effort eff,e.harness,e.trust_tier tier,e.url,s.name src,e.source_kind kind,e.n_shot shot,e.mirror_of is not null mir from eval_results e join benchmarks b on b.id=e.benchmark_id left join sources s on s.id=e.source_id where e.model_id=? and e.dup_of is null order by b.category,b.name,e.subset,e.id", (mid,))
        code = q("select distinct r.url,r.name,r.kind,(select spdx_id from licenses where id=r.license_id) lic,r.last_commit from code_usage u join code_repos r on r.id=u.repo_id where u.model_id=?", (mid,))
        pap = q("select p.title,p.url,p.arxiv_id from model_papers mp join papers p on p.id=mp.paper_id where mp.model_id=?", (mid,))
        ck = q("select url,kind,hf_revision how from model_checkpoints where model_id=?", (mid,))
        _rel = release_date_of(db, mid, m)
        models.append({"id": mid, "slug": m["slug"], "name": m["name"], "org": org[0]["name"] if org else None, "cls": m.get("openness_class"), "cls_why": m.get("openness_reason"), "gated": m.get("gated"), "lic_kind": m.get("license_kind"), "lic_tag": m.get("license_tag"), "rel": _rel[0], "rel_approx": _rel[1], "seen": (m.get("created_at") or "")[:10] or None, "upd": m.get("hf_last_modified"), "ev_last": db.execute("select max(eval_date) from eval_results where model_id=? and dup_of is null", (mid,)).fetchone()[0], "access": m["access_type"], "variant": m["variant"], "ptot": m["params_total"], "active": m["params_active"], "ctx": m["context_length"], "lic": lic[0]["spdx_id"] if lic else None, "card": m["model_card_url"],
            "verdict": v["true_oss"], "n_open": v["n_open"], "n_req": v["n_required"], "blockers": v["blockers"], "unchecked": v["unchecked"], "items": items, "stages": stages, "ds": mds, "evals": ev, "code": code, "papers": pap, "ckpt": ck, "lang": model_lang(db, mid) if has_lang else None, "facts": facts, "params": params, "cfg": raw_cfg(db, mid), "layers": layers, "brk": brk, "arts": arts, "api": api, "orep": orep, "comp": comp, "der": der, "alias": alias, "extid": extid, "relations": rel, "tags": tags, "audited": any(i for i in q("select 1 from model_openness_items where model_id=? and source_id=(select id from sources where name='oss_research') limit 1", (mid,)))})
    # datasets: ALL of them (Datasets view), with every characteristic we hold
    has_q = bool(db.execute("select 1 from sqlite_master where name='dataset_quality_evals'").fetchone())
    users = {}
    for r in q("""select md.dataset_id d, m.id mid, m.slug, m.openness_class cls, md.role, md.tokens, md.weight, md.epochs from model_datasets md join models m on m.id=md.model_id"""):
        users.setdefault(r.pop("d"), []).append(r)
    ds = {}
    for d in q("""select id,name,hf_id,url,kind,domain,modality,size_tokens,size_samples,num_rows,num_bytes,size_category,languages,task_categories,description,license_raw,
                  (select spdx_id from licenses where id=license_id) lic,gated,downloads,likes,created,modified,data_from,data_to,data_dates_how,(select name from organizations where id=org_id) org from datasets"""):
        did = d["id"]; d["description"] = cut(d["description"], 600)
        d["comps"] = q("select name,child_id,share_pct,tokens,note from dataset_components where parent_id=? order by coalesce(share_pct,-1) desc, coalesce(tokens,-1) desc", (did,))
        d["part_of"] = q("select c.parent_id id,p.name,c.share_pct from dataset_components c join datasets p on p.id=c.parent_id where c.child_id=?", (did,))
        d["rel"] = q("select parent_id id,'parent' dir,relation from dataset_relations where child_id=? union all select child_id,'child',relation from dataset_relations where parent_id=?", (did, did))   # lineage; the page derives "Similar datasets" from it
        d["pipe"] = q("select step_order o,step_type t,tool,params,docs_in,docs_out,tokens_in,tokens_out,url,notes from pipeline_steps where dataset_id=? order by step_order", (did,))
        d["feat"] = [r["name"] for r in db.execute("select distinct name from dataset_features where dataset_id=? limit 30", (did,))]
        sp = db.execute("select count(distinct config), count(*), sum(num_rows), sum(num_bytes) from dataset_splits where dataset_id=?", (did,)).fetchone()
        d["splits"] = {"configs": sp[0], "splits": sp[1], "rows": sp[2], "bytes": sp[3]} if sp[1] else None
        d["tags"] = [r[0] for r in db.execute("select tag from dataset_tags where dataset_id=? and tag not like 'license:%' limit 40", (did,))]
        d["papers"] = q("select p.title,p.url,p.arxiv_id from dataset_papers dp join papers p on p.id=dp.paper_id where dp.dataset_id=?", (did,))
        d["bench"] = q("select b.id,b.name from benchmark_datasets bd join benchmarks b on b.id=bd.benchmark_id where bd.dataset_id=?", (did,))
        d["users"] = users.get(did, [])
        d["langs"] = q("select lang l,share s,n,source src from dataset_languages where dataset_id=? order by coalesce(share,0) desc, lang", (did,)) if has_lang else []
        d["quality"] = q("""select dataset_label lbl,variant,paper,url,setup_ref ref,model_params mp,train_tokens tt,benchmark,n_shot,value,metric,rank_in_setup rk,n_in_setup n
                            from dataset_quality_evals where dataset_id=? order by paper,setup_ref,benchmark""", (did,)) if has_q else []
        ds[did] = d
    fam = q("select * from oss_family_status")
    ext = q("select source,name,maker,criteria,url from ext_catalog_entries")
    cnt = {t: db.execute(f"select count(*) from {t}").fetchone()[0] for t in ("models", "datasets", "training_stages", "dataset_components", "pipeline_steps", "eval_results", "benchmarks", "code_repos", "papers")}

    cat = {"components": comps, "models": models, "families": fam, "counts": cnt, "ext": len(ext)}
    return cat, ds, ext
def build_div(path):
    """cross-source divergence (tables written by divergence.py); empty when it has not run"""
    db = pgdb.connect("file:%s?mode=ro" % path, uri=True, timeout=30); db.row_factory = pgdb.Row
    q = lambda s, a=(): [dict(r) for r in db.execute(s, a)]
    if not db.execute("select 1 from sqlite_master where name='eval_divergence'").fetchone(): return {"items": [], "bias": [], "bench": []}
    items = q("""select d.model_id mid,m.slug,b.name||coalesce(' '||b.version,'') bench,d.subset,d.n_sources n,d.min_pct lo,d.max_pct hi,d.spread,d.min_src lo_src,d.max_src hi_src,
                 d.vendor_pct vp,d.indep_pct ip,d.vendor_gap gap,d.strict_spread strict,d.cause,d.detail from eval_divergence d join models m on m.id=d.model_id join benchmarks b on b.id=d.benchmark_id order by d.spread desc""")
    for i in items: i["detail"] = json.loads(i["detail"])
    bias = q("select * from source_bias order by mean_dev desc")
    bench = q("""select b.name||coalesce(' '||b.version,'') bench,a.n_items n,a.median_spread med,a.max_spread mx,a.mean_vendor_gap gap,a.n_vendor_pairs nv
                 from benchmark_agreement a join benchmarks b on b.id=a.benchmark_id order by a.median_spread desc""")
    return {"items": items, "bias": bias, "bench": bench}
if __name__ == "__main__":
    out = sys.argv[2]; os.makedirs(out, exist_ok=True)
    cat, ds, ext = build(sys.argv[1])
    json.dump(cat, open(out + "/catalog.json", "w"), separators=(",", ":")); json.dump(ds, open(out + "/datasets.json", "w"), separators=(",", ":")); json.dump(ext, open(out + "/external.json", "w"), separators=(",", ":"))
    print(len(cat["models"]), "models", len(ds), "datasets")
