"""Corpus overlap / ancestry, contamination evidence and data-repetition evidence (#/overlap, extra blocks on #/dataset, #/bench, #/model). Read live from the registry.
 Ancestry reuses the lineage graph (lineage_api._edges: dataset_relations + dataset_components). Evidence rows come from scripts/load_overlap.py (paper quote + anchor each).
 pair(a, b): do corpora A and B share ancestors / one built from the other / published overlap / Common Crawl dump spans -> what a mix of both double-counts.
 contam_*(): contamination evidence for a benchmark / dataset / model, and which eval results are flagged (model trained on a corpus with known contamination for that benchmark).
 repeat(): epochs-vs-value evidence and the published data-constrained fit."""
import re, math, os, json, pgdb
import lineage_api as L
_c = L._c; _rows = L._rows
KIND_ICON = {"overlap_found": "warn", "known_contaminated": "warn", "clean_dirty_gap": "warn", "decontaminated": "shield", "no_contamination": "ok"}
BAD = ("overlap_found", "known_contaminated", "clean_dirty_gap")
TRAIN_ROLES = ("pretrain", "midtrain", "sft", "rl", "preference", "anneal")
STRONG = ("filtered_from", "subset_of", "component")     # the child holds (a part of) the parent's documents unchanged
def _graph(c):
    E = L._edges(c, "dataset", True); par = {}; ch = {}
    for e in E: par.setdefault(e["t"], []).append(e); ch.setdefault(e["s"], []).append(e)
    names = {r["id"]: r for r in _rows(c, "select id, name, kind, size_tokens, data_from, data_to from datasets")}
    return E, par, ch, names
def _reach(start, nxt):
    """BFS along nxt (node -> edges); {node: (distance, path of edges)}."""
    seen = {start: (0, [])}; fr = [start]
    while fr:
        n2 = []
        for n in fr:
            for e in nxt.get(n, []):
                o = e["s"] if e["t"] == n and nxt is not None and e in _P.get(n, []) else e["t"]
                if o not in seen: seen[o] = (seen[n][0] + 1, seen[n][1] + [e]); n2.append(o)
        fr = n2
    return seen
_P = {}
def _up(par, start):
    seen = {start: (0, [])}; fr = [start]
    while fr:
        n2 = []
        for n in fr:
            for e in par.get(n, []):
                o = e["s"]
                if o not in seen: seen[o] = (seen[n][0] + 1, [e] + seen[n][1]); n2.append(o)
        fr = n2
    return seen        # ancestor -> (distance, edge path ancestor -> start)
def _down(ch, start):
    seen = {start: (0, [])}; fr = [start]
    while fr:
        n2 = []
        for n in fr:
            for e in ch.get(n, []):
                o = e["t"]
                if o not in seen: seen[o] = (seen[n][0] + 1, seen[n][1] + [e]); n2.append(o)
        fr = n2
    return seen
def _hop(e, names): return {"s": e["s"], "t": e["t"], "sn": names[e["s"]]["name"], "tn": names[e["t"]]["name"], "rel": e["rel"], "share": e.get("share")}
CCR = re.compile(r"CC-MAIN-(\d{4})-(\d{2})")
def cc_info(c, did):
    """Common Crawl span of one corpus: from corpus_source (paper quotes) and crawl steps (card / paper quotes)."""
    out = []
    for r in _rows(c, "select dataset_label, detail, n_dumps, first, last, quote, paper, anchor from corpus_source where dataset_id = %d and source = 'common_crawl'" % did):
        out.append({"n": r["n_dumps"], "first": r["first"], "last": r["last"], "detail": r["detail"], "quote": r["quote"], "paper": r["paper"], "anchor": r["anchor"], "src": "paper"})
    for r in _rows(c, "select tool, notes, url from pipeline_steps where dataset_id = %d and step_type = 'crawl' and (tool ~* 'common ?crawl|cc_net|cc-main' or notes ~* 'common ?crawl|snapshot|dumps?')" % did):
        t = (r["tool"] or "") + " " + (r["notes"] or ""); yrs = CCR.findall(t); n = re.search(r"(\d+|five|four|three|two) (CommonCrawl |Common Crawl )?(dumps?|snapshots?)", t, re.I)
        W = {"two": 2, "three": 3, "four": 4, "five": 5}
        out.append({"n": (float(W.get(n.group(1).lower(), n.group(1))) if n else None), "first": ("%s-%s" % yrs[0]) if yrs else None, "last": ("%s-%s" % yrs[-1]) if yrs else None, "detail": (r["tool"] or "")[:120], "quote": (r["notes"] or "")[:300], "paper": None, "anchor": None, "src": "pipeline_steps", "url": r["url"]})
    return out
def _yr(x):
    m = re.match(r"(?:CC-MAIN-)?(\d{4})", str(x or "")); return int(m.group(1)) if m else None
def pair(a, b):
    c = _c(); a = int(a or 0); b = int(b or 0); E, par, ch, names = _graph(c)
    if a not in names or b not in names: return None
    ua, ub = _up(par, a), _up(par, b); da, db_ = _down(ch, a), _down(ch, b)
    rel = []
    if b in da and a != b: rel.append({"kind": "a_upstream_of_b", "path": [_hop(e, names) for e in da[b][1]]})
    if a in db_ and a != b: rel.append({"kind": "b_upstream_of_a", "path": [_hop(e, names) for e in db_[a][1]]})
    shared = []
    for x in set(ua) & set(ub):
        if x in (a, b): continue
        shared.append({"id": x, "name": names[x]["name"], "root": x not in par, "da": ua[x][0], "db": ub[x][0], "path_a": [_hop(e, names) for e in ua[x][1]], "path_b": [_hop(e, names) for e in ub[x][1]], "kind": names[x]["kind"]})
    shared.sort(key=lambda s: (s["root"], s["da"] + s["db"]))
    # prune: keep a shared ancestor only if no nearer shared ancestor already explains it (one below it on both paths)
    keep = []
    for s in shared:
        if any(o is not s and s["id"] in {h["s"] for h in o["path_a"]} | {h["s"] for h in o["path_b"]} and False for o in shared): continue
        keep.append(s)
    pub = _rows(c, "select o.id_, o.pct, o.what, o.method, o.quote, o.paper, o.anchor, o.a_label, o.b_label from (select paper || '~' || uid id_, * from corpus_overlap) o where (o.a_id = %d and o.b_id = %d) or (o.a_id = %d and o.b_id = %d) order by o.pct desc nulls last" % (a, b, b, a))
    ta, tb = names[a]["size_tokens"], names[b]["size_tokens"]
    strong = [r for r in rel if all(h["rel"] in STRONG for h in r["path"])]
    dbl = None
    if strong:
        r = strong[0]; child, par_ = (names[b], names[a]) if r["kind"] == "a_upstream_of_b" else (names[a], names[b])
        dbl = {"tokens_max": child["size_tokens"], "why": "%s is %s %s, so its documents are all in %s" % (child["name"], "/".join(sorted({h["rel"].replace("_", " ") for h in r["path"]})), par_["name"], par_["name"])}
    elif rel: dbl = {"tokens_max": None, "why": "one is derived from the other (not a pure filter): part of it repeats, the share is not recorded"}
    return {"a": names[a], "b": names[b], "relations": rel, "shared": keep, "published": pub, "double_count": dbl, "cc": {"a": cc_info(c, a), "b": cc_info(c, b)}, "tokens": [ta, tb]}
def corpora():
    """Corpora that sit in the ancestry graph (a parent or a child of something), roots first, with their upstream roots."""
    c = _c(); E, par, ch, names = _graph(c)
    ids = sorted({e["s"] for e in E} | {e["t"] for e in E}); roots = {}
    for i in ids:
        u = _up(par, i)
        roots[i] = sorted(x for x in u if x not in par and x != i)
    pub = {}
    for r in _rows(c, "select a_id, b_id, count(*) n, max(pct) pct from corpus_overlap where a_id is not null and b_id is not null group by 1, 2"): pub[(r["a_id"], r["b_id"])] = r
    rootset = sorted({x for v in roots.values() for x in v}, key=lambda x: -sum(x in v for v in roots.values()))
    rows = [{"id": i, "name": names[i]["name"], "kind": names[i]["kind"], "tokens": names[i]["size_tokens"], "roots": roots[i], "n_parents": len(par.get(i, [])), "n_children": len(ch.get(i, [])),
             "desc": len(_down(ch, i)) - 1, "anc": len(_up(par, i)) - 1} for i in ids]
    srcs = _rows(c, "select dataset_id, source, count(*) n, max(n_dumps) n_dumps, min(first) first, max(last) last from corpus_source where dataset_id is not null group by 1, 2")
    return {"corpora": rows, "roots": [{"id": x, "name": names[x]["name"], "kind": names[x]["kind"]} for x in rootset if names[x]["kind"] in ("pretrain", "pretrain?", "midtrain", None)], "published": [{"a": k[0], "b": k[1], "n": v["n"], "pct": v["pct"]} for k, v in pub.items()], "sources": srcs, "edges": len(E)}
def dataset(did):
    """Everything overlap-related about one corpus: ancestors, descendants, corpora sharing a root or parent (ranked), sources, published overlaps."""
    c = _c(); did = int(did or 0); E, par, ch, names = _graph(c)
    if did not in names: return None
    up, dn = _up(par, did), _down(ch, did)
    mk = lambda x, d: {"id": x, "name": names[x]["name"], "tokens": names[x]["size_tokens"], "dist": d[x][0], "path": [_hop(e, names) for e in d[x][1]], "root": x not in par}
    sib = {}
    for x, (dist, pth) in up.items():
        if x == did or x not in par and False: continue
        for y, (d2, p2) in _down(ch, x).items():
            if y in (did, x) or y in up or y in dn: continue
            cur = sib.get(y)
            if cur is None or d2 + dist < cur["d"]: sib[y] = {"id": y, "name": names[y]["name"], "tokens": names[y]["size_tokens"], "via": names[x]["name"], "via_id": x, "d": dist + d2, "root": x not in par}
    out = {"dataset": names[did], "ancestors": sorted([mk(x, up) for x in up if x != did], key=lambda r: r["dist"]), "descendants": sorted([mk(x, dn) for x in dn if x != did], key=lambda r: r["dist"]),
           "siblings": sorted(sib.values(), key=lambda r: (r["root"], r["d"]))[:60], "cc": cc_info(c, did),
           "sources": _rows(c, "select source, source_name, relation, detail, n_dumps, first, last, quote, paper, anchor from corpus_source where dataset_id = %d" % did),
           "published": _rows(c, "select a_label, a_id, b_label, b_id, pct, what, method, quote, paper, anchor from corpus_overlap where a_id = %d or b_id = %d order by pct desc nulls last" % (did, did))}
    out["contam"] = _contam_rows(c, "e.dataset_id = %d" % did)
    return out
# ---------------- contamination ----------------
_CE = ("select e.id_, e.paper, e.anchor, e.benchmark_label, e.benchmark_id, b.name bench, e.subject_label, e.subject_kind, e.dataset_id, d.name dname, e.model_id, m.slug mslug, m.name mname, e.kind, e.value, e.unit, e.method, e.quote, e.check_ok "
       "from (select paper || '~' || uid id_, * from contam_evidence) e left join benchmarks b on b.id = e.benchmark_id left join datasets d on d.id = e.dataset_id left join models m on m.id = e.model_id")
def _contam_rows(c, where): return _rows(c, _CE + " where " + where + " order by (e.kind in ('overlap_found','known_contaminated','clean_dirty_gap')) desc, e.value desc nulls last")
def _bids(c, ident):
    """Benchmark ids behind a name or id: the canonical row plus rows merged into it."""
    if str(ident).isdigit(): base = [int(ident)]
    else: base = [r["id"] for r in _rows(c, "select id from benchmarks where lower(name) = '%s'" % L._safe(str(ident).lower()).replace("'", ""))]
    if not base: return []
    il = ",".join(map(str, base)); r = _rows(c, "select id from benchmarks where id in (%s) or merged_into in (%s)" % (il, il)); return sorted({x["id"] for x in r} | set(base))
def _affected(c):
    """dataset id -> set of corpora that contain it (itself, mixes with it as a component, derived/subset copies); filtered_from / synthetic_from children are NOT assumed contaminated."""
    E, par, ch, names = _graph(c); out = {}
    for d in names:
        s = {d}; fr = [d]
        while fr:
            n2 = []
            for n in fr:
                for e in ch.get(n, []):
                    if e["rel"] in ("component", "derived_from", "subset_of") and e["t"] not in s: s.add(e["t"]); n2.append(e["t"])
            fr = n2
        out[d] = s
    return out
def _review_drops():
    """Evidence ids an Opus review (data/overlap/review_opus.jsonl, 2026-11-30, all 294 rows) says must not raise a warning flag."""
    p = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data", "overlap", "review_opus.jsonl")
    try: return {r["id"] for r in map(json.loads, open(p)) if r.get("flag") == "remove" or r.get("verdict") == "wrong"}
    except OSError: return set()


def _flag_pairs(c, bids=None, model=None):
    """[(model_id, benchmark_id, evidence id, via dataset)] for models that trained on a corpus with contamination evidence for that benchmark (or have it themselves)."""
    where = ("e.benchmark_id is not null and (e.kind = 'known_contaminated' or (e.kind = 'overlap_found' and e.unit = '%' and e.value >= 1) "
             "or (e.kind = 'clean_dirty_gap' and e.value >= 1))")
    if bids: where += " and e.benchmark_id in (%s)" % ",".join(map(str, bids))
    drop = _review_drops()
    ev = [e for e in _contam_rows(c, where) if (e.get("id_") or e.get("id")) not in drop]; aff = _affected(c); res = []
    md = {}
    for r in _rows(c, "select model_id, dataset_id, role from model_datasets where role in ('%s')" % "','".join(TRAIN_ROLES)): md.setdefault(r["dataset_id"], set()).add(r["model_id"])
    for e in ev:
        if e["model_id"]: res.append((e["model_id"], e["benchmark_id"], e["id_"], None))
        if e["dataset_id"]:
            for x in aff.get(e["dataset_id"], {e["dataset_id"]}):
                for m in md.get(x, ()): res.append((m, e["benchmark_id"], e["id_"], x))
    return res, {e["id_"]: e for e in ev}
def contam_bench(ident):
    c = _c(); bids = _bids(c, ident)
    if not bids: return {"ids": [], "evidence": [], "flagged": {}}
    ev = _contam_rows(c, "e.benchmark_id in (%s)" % ",".join(map(str, bids)))
    pairs, evm = _flag_pairs(c, bids); fl = {}
    names = {r["id"]: r for r in _rows(c, "select m.id, m.slug, m.name from models m where m.id in (%s)" % (",".join(str(p[0]) for p in pairs) or "0"))}
    dn = {r["id"]: r["name"] for r in _rows(c, "select id, name from datasets")}
    for m, b, eid, via in pairs:
        if m not in names: continue
        f = fl.setdefault(names[m]["slug"], {"name": names[m]["name"], "ev": []})
        if eid not in [x["id"] for x in f["ev"]]: f["ev"].append({"id": eid, "via": dn.get(via), "via_id": via})
    return {"ids": bids, "evidence": ev, "flagged": fl}
def contam_model(slug):
    c = _c(); r = _rows(c, "select id, name from models where slug = '%s'" % L._safe(slug))
    if not r: return {"flagged": {}, "evidence": {}}
    mid = r[0]["id"]; pairs, evm = _flag_pairs(c); dn = {x["id"]: x["name"] for x in _rows(c, "select id, name from datasets")}; fl = {}
    for m, b, eid, via in pairs:
        if m == mid:
            f = fl.setdefault(b, []); (eid not in [x["id"] for x in f]) and f.append({"id": eid, "via": dn.get(via), "via_id": via})
    ev = {i: evm[i] for f in fl.values() for i in [x["id"] for x in f]}
    if fl:
        il = ",".join(map(str, fl)); 
        for r in _rows(c, "select id, name, merged_into from benchmarks where id in (%s) or merged_into in (%s)" % (il, il)): bn.setdefault(str(r["merged_into"] or r["id"]), []).append(r["name"])
    return {"flagged": fl, "evidence": ev, "names": bn}
def contam_one(eid):
    c = _c(); eid = str(eid or "")
    if not re.fullmatch(r"[0-9a-z.\-~]+", eid): return None
    r = _contam_rows(c, "e.id_ = '%s'" % eid)
    if not r: return None
    r = r[0]; same = _contam_rows(c, "e.id_ <> '%s' and (%s)" % (eid, " or ".join(x for x in ["e.benchmark_id = %d" % r["benchmark_id"] if r["benchmark_id"] else "", "e.dataset_id = %d" % r["dataset_id"] if r["dataset_id"] else "", "e.model_id = %d" % r["model_id"] if r["model_id"] else ""] if x) or "false"))
    pairs, evm = _flag_pairs(c, [r["benchmark_id"]] if r["benchmark_id"] else [-1]); dn = {x["id"]: x for x in _rows(c, "select id, name, slug from models where id in (%s)" % (",".join(str(p[0]) for p in pairs if p[2] == eid) or "0"))}
    return {"e": r, "same": same[:40], "models": sorted({dn[p[0]]["slug"] + "|" + dn[p[0]]["name"] for p in pairs if p[2] == eid and p[0] in dn})}
def contam_all():
    c = _c(); return {"rows": _contam_rows(c, "true"), "kinds": contam_index()["kinds"]}
def contam_index():
    c = _c(); rows = _rows(c, "select kind, count(*) n, count(benchmark_id) with_bench, count(dataset_id) with_ds, count(distinct paper) papers from contam_evidence group by 1")
    return {"kinds": rows}
# ---------------- repetition ----------------
FIT = {"R_star": 15.387756, "paper": "2305.16264", "quote": "RD* = 15.387756"}
def repeat():
    c = _c(); ev = _rows(c, "select e.uid, e.paper, e.anchor, e.kind, e.epochs, e.unique_tokens, e.total_tokens, e.data, e.model_params, e.metric, e.value, e.baseline_value, e.effect, e.claim, e.quote, e.url, e.origin, p.title from repeat_evidence e left join papers p on p.arxiv_id = e.paper order by e.paper, e.epochs nulls last")
    return {"evidence": ev, "fit": FIT}
