"""Lineage, data-mix and pipeline-step APIs (#/lineage, #/mix/<id>, #/step/<type>), all read live from the registry.
 lineage(kind, id): connected sub-graph of datasets (dataset_relations + dataset_components) or models (model_relations).
 mix(id) / mixes(): composition of one dataset by source, domain, language, licence; the list of all datasets with components.
 steps() / step(type): pipeline_steps grouped by type: datasets using it, settings, ablation evidence (within one paper's setup only)."""
import re, pgdb
from recipe_api import domain
def _c():
    c = pgdb.connect("file:%s?mode=ro" % pgdb.DSN, uri=True); c.row_factory = pgdb.Row; return c
def _rows(c, sql): return [dict(r) for r in c.execute(sql)]
def _safe(s): return re.sub(r"[^A-Za-z0-9_\-.]", "", str(s or ""))
def _dnode(r): return {"id": r["id"], "name": r["name"], "tokens": r["size_tokens"], "lic": r.get("lic") or r.get("license_raw"), "to": r.get("data_to"), "kind": r.get("kind"), "dom": r.get("domain")}
_DS = "select d.id, d.name, d.size_tokens, d.kind, d.domain, d.data_to, d.license_raw, l.spdx_id lic from datasets d left join licenses l on l.id = d.license_id"
_MD = "select m.id, m.slug, m.name, m.params_total, m.release_date, m.openness_class from models m"
def _edges(c, kind, comps):
    if kind == "model":
        return [{"s": r["parent_id"], "t": r["child_id"], "rel": r["relation"]} for r in _rows(c, "select child_id, parent_id, relation from model_relations")]
    E = [{"s": r["parent_id"], "t": r["child_id"], "rel": r["relation"]} for r in _rows(c, "select child_id, parent_id, relation from dataset_relations")]
    if comps:  # a component feeds its mix: component -> mix
        E += [{"s": r["child_id"], "t": r["parent_id"], "rel": "component", "share": r["share_pct"], "tokens": r["tokens"]} for r in _rows(c, "select distinct child_id, parent_id, share_pct, tokens from dataset_components where child_id is not null and child_id <> parent_id")]
    return E
def _levels(ids, E):
    """Longest-path layer per node (sources 0); cycles are cut by capping the passes."""
    lv = {i: 0 for i in ids}
    for _ in range(len(ids) + 1):
        ch = False
        for e in E:
            if e["s"] in lv and e["t"] in lv and lv[e["t"]] < lv[e["s"]] + 1 and lv[e["s"]] < len(ids): lv[e["t"]] = lv[e["s"]] + 1; ch = True
        if not ch: break
    return lv
def lineage(kind, ident, depth=4, comps=True):
    c = _c(); kind = "model" if kind == "model" else "dataset"; E = _edges(c, kind, comps)
    if kind == "model" and not str(ident).isdigit():
        r = _rows(c, "select id from models where slug = '%s'" % _safe(ident)); ident = r[0]["id"] if r else 0
    ident = int(ident or 0)
    adj = {}
    for e in E: adj.setdefault(e["s"], []).append(e); adj.setdefault(e["t"], []).append(e)
    seen = {ident: 0}; frontier = [ident]
    for d in range(1, depth + 1):
        nxt = []
        for n in frontier:
            for e in adj.get(n, []):
                o = e["t"] if e["s"] == n else e["s"]
                if o not in seen: seen[o] = d; nxt.append(o)
        frontier = nxt
    ids = sorted(seen); sub = [e for e in E if e["s"] in seen and e["t"] in seen]
    return _pack(c, kind, ids, sub, ident, len(E))
def _pack(c, kind, ids, sub, focus, total_edges):
    if not ids: return {"kind": kind, "focus": focus, "nodes": [], "edges": [], "total_edges": total_edges}
    il = ",".join(str(i) for i in ids)
    nodes = [_dnode(r) for r in _rows(c, _DS + " where d.id in (%s)" % il)] if kind == "dataset" else [dict(id=r["id"], slug=r["slug"], name=r["name"], params=r["params_total"], date=r["release_date"], cls=r["openness_class"]) for r in _rows(c, _MD + " where m.id in (%s)" % il)]
    lv = _levels([n["id"] for n in nodes], sub)
    for n in nodes: n["lv"] = lv[n["id"]]
    return {"kind": kind, "focus": focus, "nodes": nodes, "edges": sub, "total_edges": total_edges}
def lineage_all(kind, comps=False):
    """Every node with at least one edge, split into connected components (largest first)."""
    c = _c(); kind = "model" if kind == "model" else "dataset"; E = _edges(c, kind, comps)
    par = {}
    def f(x):
        while par.setdefault(x, x) != x: par[x] = par[par[x]]; x = par[x]
        return x
    for e in E: par[f(e["s"])] = f(e["t"])
    g = {}
    for e in E: g.setdefault(f(e["s"]), []).append(e)
    out = []
    for r, es in sorted(g.items(), key=lambda kv: -len(kv[1])):
        ids = sorted({e["s"] for e in es} | {e["t"] for e in es}); out.append(_pack(c, kind, ids, es, 0, len(E)))
    return {"kind": kind, "groups": out, "edges": len(E)}

CATS = [("math", "math"), ("code", "code"), ("python", "code"), ("thinking", "reasoning"), ("qa", "synthetic"), ("instruction", "synthetic"), ("pdfs", "science"), ("web", "web")]
LANGN = {"en": "English", "zh": "Chinese", "de": "German", "fr": "French", "es": "Spanish", "ru": "Russian", "ja": "Japanese", "code": "Code"}
def mix(ident):
    c = _c(); did = int(ident or 0)
    d = _rows(c, _DS.replace("d.data_to,", "d.data_to, d.data_from, d.hf_id, d.languages,") + " where d.id = %d" % did)
    if not d: return None
    d = d[0]
    comps = _rows(c, "select dc.name, dc.child_id, dc.tokens, dc.share_pct, dc.weight, dc.note, dc.source_id, s.name src, cd.name child_name, cd.data_from, cd.data_to, cd.languages, cd.license_raw, l.spdx_id lic, cd.size_tokens child_tokens "
                    "from dataset_components dc left join datasets cd on cd.id = dc.child_id left join licenses l on l.id = cd.license_id left join sources s on s.id = dc.source_id where dc.parent_id = %d order by dc.share_pct desc nulls last, dc.tokens desc nulls last" % did)
    tot = sum(x["tokens"] or 0 for x in comps)
    for x in comps:
        x["dom"] = domain(x["name"]); x["lic"] = x["lic"] or x["license_raw"]
        cat = (x["note"] or "").split(";")[0].lower()  # a category written in the note by the source card (e.g. "Math (synth)") beats the name guess
        for k, v in CATS:
            if cat.startswith(k): x["dom"] = v; break
        if not x["lic"] and (d.get("lic") or d.get("license_raw")): x["lic"] = d.get("lic") or d.get("license_raw"); x["lic_mix"] = True
        if x["share_pct"] is None and tot and x["tokens"]: x["share_pct"] = 100.0 * x["tokens"] / tot; x["derived"] = True
        if x["tokens"] is None and x["share_pct"] is not None and d["size_tokens"]: x["tokens"] = int(d["size_tokens"] * x["share_pct"] / 100); x["tokens_est"] = True
        lg = [r["lang"] for r in _rows(c, "select lang from dataset_languages where dataset_id = %d order by share desc nulls last limit 2" % int(x["child_id"]))] if x["child_id"] else []
        x["lang"] = lg[0] if lg else (re.split(r"[ ,;]", x["languages"].strip())[0] if x.get("languages") else None)
        if x["dom"] == "code" and not x["lang"]: x["lang"] = "code"
        x["note"] = (x["note"] or "")[:200]
    return {"dataset": d, "components": comps, "share_sum": round(sum(x["share_pct"] or 0 for x in comps), 2),
            "languages": _rows(c, "select lang, share, source from dataset_languages where dataset_id = %d order by share desc nulls last limit 12" % did)}
def mixes():
    c = _c()
    rows = _rows(c, "select d.id, d.name, d.size_tokens, d.data_to, d.license_raw, count(*) n, count(dc.share_pct) n_share, sum(dc.share_pct) share_sum, sum(dc.tokens) tok_sum "
                    "from dataset_components dc join datasets d on d.id = dc.parent_id group by d.id order by (count(dc.share_pct) > 0) desc, count(*) desc")
    top = {}
    for r in _rows(c, "select parent_id, name, share_pct, tokens from dataset_components order by share_pct desc nulls last, tokens desc nulls last"): top.setdefault(r["parent_id"], []).append({"name": r["name"], "share": r["share_pct"], "tokens": r["tokens"], "dom": domain(r["name"])})
    for r in rows: r["top"] = top.get(r["id"], [])[:14]
    return rows

def steps():
    c = _c()
    return {"types": _rows(c, "select t.name, t.phase, t.description, count(ps.id) n, count(distinct ps.dataset_id) datasets, count(ps.params) with_params, count(ps.tokens_in) with_counts from pipeline_step_types t left join pipeline_steps ps on ps.step_type = t.name group by t.name, t.phase, t.description order by n desc")}
def step(typ):
    c = _c(); typ = _safe(typ)
    t = _rows(c, "select * from pipeline_step_types where name = '%s'" % typ)
    if not t: return None
    rows = _rows(c, "select ps.id, ps.dataset_id, d.name dname, d.size_tokens, ps.model_id, m.name mname, m.slug, ps.step_order, ps.tool, ps.params::text params, ps.docs_in, ps.docs_out, ps.tokens_in, ps.tokens_out, ps.url, ps.notes, s.name src "
                    "from pipeline_steps ps left join datasets d on d.id = ps.dataset_id left join models m on m.id = ps.model_id left join sources s on s.id = ps.source_id where ps.step_type = '%s' order by d.name, ps.step_order" % typ)
    for r in rows:
        r["notes"] = (r["notes"] or "")[:300]
        ti, to = r["tokens_in"], r["tokens_out"]; di, do = r["docs_in"], r["docs_out"]
        r["removed_pct"] = round(100.0 * (1 - to / ti), 1) if ti and to is not None and ti > 0 else (round(100.0 * (1 - do / di), 1) if di and do is not None and di > 0 else None)
    ids = sorted({r["dataset_id"] for r in rows if r["dataset_id"]})
    ev = []
    if ids:
        il = ",".join(str(i) for i in ids)
        # within one paper's setup only: same paper, setup_ref, benchmark and model size; the dataset's value against the mean of the other variants there
        ev = _rows(c, "select e.dataset_id, d.name dname, e.paper, e.setup_ref, e.url, e.dataset_label, e.variant, count(*) n_bench, avg(e.rank_in_setup) rank, avg(e.n_in_setup) n_in_setup, "
                      "avg(e.value - o.m) delta, avg(e.value) value from dataset_quality_evals e join datasets d on d.id = e.dataset_id "
                      "join (select paper, setup_ref, benchmark, model_params, avg(value) m from dataset_quality_evals group by 1, 2, 3, 4) o on o.paper is not distinct from e.paper and o.setup_ref is not distinct from e.setup_ref and o.benchmark is not distinct from e.benchmark and o.model_params is not distinct from e.model_params "
                      "where e.dataset_id in (%s) and e.value is not null and e.n_in_setup > 1 and coalesce(e.variant, '') not like 'hparams:%%%%' group by e.dataset_id, d.name, e.paper, e.setup_ref, e.url, e.dataset_label, e.variant order by e.paper, avg(e.rank_in_setup::float / nullif(e.n_in_setup, 0))" % il)
        # direct before/after: a dataset with this step and the dataset it is filtered/derived from, scored in the same setup
        pairs = _rows(c, "select r.child_id, r.parent_id, r.relation, a.name child_name, b.name parent_name from dataset_relations r join datasets a on a.id = r.child_id join datasets b on b.id = r.parent_id where r.child_id in (%s)" % il)
        ab = []
        for p in pairs:
            q = _rows(c, "select x.paper, x.setup_ref, x.url, count(*) n_bench, avg(x.value - y.value) delta, avg(x.value) after, avg(y.value) before from dataset_quality_evals x join dataset_quality_evals y on y.dataset_id = %d and x.paper is not distinct from y.paper and x.setup_ref is not distinct from y.setup_ref and x.benchmark is not distinct from y.benchmark and x.model_params is not distinct from y.model_params "
                          "where x.dataset_id = %d and x.value is not null and y.value is not null group by 1, 2, 3" % (p["parent_id"], p["child_id"]))
            for x in q: x.update(child_id=p["child_id"], parent_id=p["parent_id"], relation=p["relation"], child_name=p["child_name"], parent_name=p["parent_name"]); ab.append(x)
    else: ab = []
    for r in ev: r["n_in_setup"] = round(r["n_in_setup"], 1) if r["n_in_setup"] is not None else None
    cm = {}
    for r in rows:
        if r["tool"]: cm[r["tool"]] = cm.get(r["tool"], 0) + 1
    return {"type": t[0], "rows": rows, "tools": sorted(cm.items(), key=lambda kv: -kv[1]), "evidence": ev, "pairs": ab}
