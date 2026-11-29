"""Recipe compare (#/recipe): per model its pretraining stages, the data mix of each stage (components, shares, licences, dates),
the dedup/filter steps behind the datasets and the optimisation schedule, all read live from the registry.
Stage -> mix dataset links come from seeds/recipe_mixes.csv; a model absent from it falls back to model_datasets rows when
the number of stages and datasets per role agree (else the mixes are reported as unmapped, never guessed)."""
import csv, os, re, pgdb
STAGE_KINDS = ("pretrain", "anneal", "midtrain", "long_context")
STEP_KINDS = ("dedup_exact", "dedup_fuzzy", "heuristic_filter", "classifier_filter", "language_id", "decontaminate", "pii_scrub", "mix", "synthetic_gen", "rewrite")
# first match wins; order matters (finemath before web, pes2o before generic)
DOMAINS = [("math", r"math|gsm|infiwebmath|finemath|megamath"), ("code", r"stack|code|starcoder|jupyter|kaggle|github|python|swe"),
           ("science", r"pes2o|arxiv|s2pdf|olmocr|pdf|science|paper"), ("reference", r"wiki|stackexchange|stack exchange"),
           ("reasoning", r"reason|tulu|mcq|flan|natural_reasoning|thought|nemotron|meta-|instruct"), ("synthetic", r"cosmopedia|synth|rewrit"),
           ("web", r"crawl|dclm|fineweb|web")]
def domain(name):
    n = (name or "").lower()
    for d, rx in DOMAINS:
        if re.search(rx, n): return d
    return "other"
def _rows(c, sql): return [dict(r) for r in c.execute(sql)]
def _csv(root):
    with open(os.path.join(root, "seeds", "recipe_mixes.csv"), newline="", encoding="utf-8") as fh: return list(csv.DictReader(fh))
def candidates(db_path, root):
    c = pgdb.connect("file:%s?mode=ro" % db_path, uri=True); c.row_factory = pgdb.Row
    slugs = sorted({r["model_slug"] for r in _csv(root)})
    return _rows(c, "select slug, name, params_total, release_date from models where slug in (%s) order by release_date" % ",".join("'%s'" % s for s in slugs))
def build(db_path, root, slugs):
    c = pgdb.connect("file:%s?mode=ro" % db_path, uri=True); c.row_factory = pgdb.Row
    seeds = _csv(root); out = []
    for slug in slugs:
        m = _rows(c, "select id, slug, name, params_total, params_active, release_date, openness_class, license_tag, context_length from models where slug = '%s'" % slug.replace("'", ""))
        if not m: out.append({"slug": slug, "error": "no such model"}); continue
        m = m[0]; mid = int(m["id"])
        st = [s for s in _rows(c, "select * from training_stages where model_id = %d order by stage_order" % mid)]
        link = {int(r["stage_order"]): int(r["dataset_id"]) for r in seeds if r["model_slug"] == slug}
        how = "seeds/recipe_mixes.csv" if link else None
        md = _rows(c, "select md.dataset_id, md.role, md.tokens, d.name from model_datasets md join datasets d on d.id = md.dataset_id where md.model_id = %d order by md.role, md.dataset_id" % mid)
        if not link:  # fallback: only when the counts per role agree
            role_of = {"pretrain": "pretrain", "anneal": "midtrain", "midtrain": "midtrain", "long_context": "midtrain"}
            byrole = {}
            for s in st:
                if s["name"] in role_of: byrole.setdefault(role_of[s["name"]], []).append(s)
            ok = byrole and all(len([x for x in md if x["role"] == r]) == len(v) for r, v in byrole.items())
            if ok:
                how = "model_datasets (by role order)"
                for r, v in byrole.items():
                    for s, d in zip(v, [x for x in md if x["role"] == r]): link[int(s["stage_order"])] = int(d["dataset_id"])
        stages = []; dsids = set()
        for s in st:
            if s["name"] not in STAGE_KINDS: continue
            did = link.get(int(s["stage_order"])); mix = None
            if did:
                d = _rows(c, "select d.id, d.name, d.hf_id, d.size_tokens, d.data_from, d.data_to, d.domain, l.spdx_id lic, d.license_raw from datasets d left join licenses l on l.id = d.license_id where d.id = %d" % did)[0]
                comps = _rows(c, "select dc.name, dc.child_id, dc.tokens, dc.share_pct, dc.weight, dc.note, d.name child_name, d.data_from, d.data_to, d.domain child_domain, l.spdx_id lic, d.license_raw, d.hf_id from dataset_components dc left join datasets d on d.id = dc.child_id left join licenses l on l.id = d.license_id where dc.parent_id = %d order by dc.share_pct desc nulls last, dc.tokens desc nulls last" % did)
                tot = sum(x["tokens"] or 0 for x in comps) if all(x["share_pct"] is None for x in comps) else None
                for x in comps:
                    if x["share_pct"] is None and tot and x["tokens"]: x["share_pct"] = 100.0 * x["tokens"] / tot
                    x["dom"] = domain(x["name"]); x["note"] = (x["note"] or "")[:160]
                    if x["child_id"]: dsids.add(int(x["child_id"]))
                dsids.add(did); sp = sum(x["share_pct"] or 0 for x in comps)
                mix = dict(d, components=comps, share_sum=round(sp, 2), n_unshared=sum(1 for x in comps if x["share_pct"] is None))
            stages.append({"order": int(s["stage_order"]), "name": s["name"], "tokens": s["tokens"], "seq_len": s["seq_len"], "batch": s["global_batch_tokens"], "lr_peak": s["lr_peak"], "lr_min": s["lr_min"],
                           "lr_schedule": s["lr_schedule"], "warmup": s["warmup_steps"], "wd": s["weight_decay"], "optimizer": s["optimizer"], "mix": mix})
        steps = []
        if dsids:
            ids = ",".join(str(i) for i in sorted(dsids))
            steps = _rows(c, "select ps.dataset_id, d.name dname, ps.step_order, ps.step_type, ps.tool, ps.params::text params, ps.notes, ps.url from pipeline_steps ps join datasets d on d.id = ps.dataset_id where ps.dataset_id in (%s) and ps.step_type in (%s) order by ps.dataset_id, ps.step_order" % (ids, ",".join("'%s'" % k for k in STEP_KINDS)))
            for x in steps: x["notes"] = (x["notes"] or "")[:200]; x["params"] = (x["params"] or "")[:200]
            ev = {int(r["dataset_id"]): r for r in _rows(c, "select dataset_id, count(*) n, count(distinct paper) papers from dataset_quality_evals where dataset_id in (%s) group by 1" % ids)}
            for s in stages:
                for x in (s["mix"] or {}).get("components", []):
                    e = ev.get(x["child_id"]) if x["child_id"] else None; x["evals"] = e["n"] if e else 0; x["eval_papers"] = e["papers"] if e else 0
        tok = _rows(c, "select evidence, url, status from model_openness_items where model_id = %d and component = 'tokenizer'" % mid)
        out.append({"model": m, "stages": stages, "steps": steps, "mapped_by": how, "tokenizer": tok[0] if tok else None,
                    "datasets_attached": [{"id": x["dataset_id"], "role": x["role"], "name": x["name"]} for x in md], "tokens_total": sum(s["tokens"] or 0 for s in stages)})
    return out
