"""Research ideas for the catalogue (GET /api/ideas, POST /api/idea-decision). Stdlib only; the Rust serve must port it.
Ideas: scripts/pilot/ideas_registry.json (override: $ZOO_IDEAS_REGISTRY). Mentions: paragraph labels of every paper in the library
(library/arxiv/<yymm>/<id>/extract/paragraphs.v2.json, $ZOO_LIBRARY overrides the library root), chunk.label.ideas[].
Human decisions: seeds/idea_decisions.csv (a,b,decision,decided_at), the only place they live. same = b becomes an alias of a,
child_of = b's parent is a, different = never suggest the pair again."""
import csv, glob, json, math, os, re, sqlite3, time

DECISIONS = ("same", "child_of", "different")
STOP = set("the of for model models based a an and in on to with via using by from as at is are its their into over".split())
_label_cache = {}


def _registry(root):
    f = os.environ.get("ZOO_IDEAS_REGISTRY") or os.path.join(root, "scripts", "pilot", "ideas_registry.json")
    return json.load(open(f, encoding="utf-8")) if os.path.isfile(f) else []


def decisions_file(root):
    return os.path.join(root, "seeds", "idea_decisions.csv")


def read_decisions(root):
    f = decisions_file(root)
    if not os.path.isfile(f): return []
    with open(f, newline="", encoding="utf-8") as fh: return [r for r in csv.DictReader(fh) if r.get("a") and r.get("b")]


def save_decision(root, a, b, decision):
    """Append one decision. Returns (ok, error)."""
    slugs = {i["slug"] for i in _registry(root)}
    if decision not in DECISIONS: return False, "decision must be one of " + ", ".join(DECISIONS)
    if a not in slugs or b not in slugs: return False, "unknown idea slug"
    if a == b: return False, "a and b are the same slug"
    f = decisions_file(root); new = not os.path.isfile(f) or os.path.getsize(f) == 0
    os.makedirs(os.path.dirname(f), exist_ok=True)
    with open(f, "a", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh, lineterminator="\n")
        if new: w.writerow(["a", "b", "decision", "decided_at"])
        w.writerow([a, b, decision, time.strftime("%Y-%m-%dT%H:%M:%S")])
    return True, None


def _library(root):
    return os.environ.get("ZOO_LIBRARY") or os.path.join(root, "library")


def _chunks(path):
    """Idea mentions and claims of one labels file, cached by mtime: (title, [(slug, rel, quote, anchor)], [claim dicts])."""
    st = os.stat(path); c = _label_cache.get(path)
    if c and c[0] == st.st_mtime_ns: return c[1]
    try: d = json.load(open(path, encoding="utf-8"))
    except Exception: d = {}
    out = [(i.get("slug"), i.get("rel") or "", i.get("quote") or "", ch.get("anchor") or "")
           for ch in d.get("chunks") or [] for i in ((ch.get("label") or {}).get("ideas") or []) if i.get("slug")]
    cl = [dict(k, anchor=ch.get("anchor") or "") for ch in d.get("chunks") or [] for k in ((ch.get("label") or {}).get("claims") or []) if k.get("about_slug")]
    res = (d.get("title") or "", out, cl); _label_cache[path] = (st.st_mtime_ns, res)
    return res


def _mentions(root):
    """({slug: {paper: [(rel, quote, anchor)]}}, {paper: title}, [claims with "paper"]). One file per paper, newest labelling version wins."""
    out, titles, seen, claims = {}, {}, set(), []
    for name in ("v3", "v2", "v1", "pilot"):
        for f in sorted(glob.glob(os.path.join(_library(root), "arxiv", "*", "*", "extract", "paragraphs.%s.json" % name))):
            ax = f.split(os.sep)[-3]
            if ax in seen: continue
            seen.add(ax); title, ms, cl = _chunks(f); titles[ax] = title; claims += [dict(k, paper=ax) for k in cl]
            for slug, rel, quote, anchor in ms: out.setdefault(slug, {}).setdefault(ax, []).append((rel, quote, anchor))
    return out, titles, claims


FLIP = {"positive": "negative", "negative": "positive"}


def _claims(out, claims, top, titles):
    """Attach claims to concepts. A claim "A vs B: positive" is listed on A as is and on B flipped ("B vs A: negative").
    Per concept: counts by direction and the counterparts where papers disagree (one paper positive, another negative)."""
    for o in out.values(): o["claims"] = []
    for k in claims:
        a = top(k.get("about_slug")); b = top(k.get("vs_slug")) if k.get("vs_slug") else None
        base = {"paper": k["paper"], "claim": k.get("claim") or "", "outcome": k.get("outcome") or "", "conditions": k.get("conditions"),
                "basis": k.get("basis") or "", "numbers": k.get("numbers") or [], "quote": k.get("quote") or "", "anchor": k.get("anchor")}
        if a in out: out[a]["claims"].append(dict(base, vs=b if b in out else None, vs_name=k.get("vs") if b not in out else None, direction=k.get("direction") or "neutral", side="about"))
        if b in out and b != a: out[b]["claims"].append(dict(base, vs=a if a in out else None, direction=FLIP.get(k.get("direction"), k.get("direction") or "neutral"), side="vs"))
    for o in out.values():
        c = o["claims"]; o["dir"] = {d: sum(1 for x in c if x["direction"] == d) for d in ("positive", "negative", "neutral", "mixed")}
        by = {}
        for x in c: by.setdefault(x["vs"] or "", {}).setdefault(x["direction"], set()).add(x["paper"])
        o["contested"] = [{"vs": v or None, "positive": sorted(d.get("positive", ())), "negative": sorted(d.get("negative", ()))}
                          for v, d in by.items() if any(p != q for p in d.get("positive", ()) for q in d.get("negative", ()))]
        o["claim_papers"] = len({x["paper"] for x in c})
        o["claims"].sort(key=lambda x: (x["vs"] or "~", x["direction"], x["paper"]))


BASIS_W = {"measured": 1.0, "asserted": 0.4, "cited": 0.2}   # experiment/ablation > author assertion > citing others


def _importance(out, cites):
    """importance = evidence + citations + contested + mentions (all components kept in o["imp"] so the UI can show why):
      evidence  = sum over papers with a claim of the strongest basis weight in that paper (measured 1, asserted .4, cited .2); mention-only paper .1
      citations = 0.25 * sum over the idea's papers of log1p(citations)
      contested = +1.5 if two papers disagree (one positive, one negative, same counterpart)
      mentions  = 0.5 * log1p(paragraph mentions)
    Support/against counts and outcome balance are reported, not scored. Adoption (models using it) is not included: no cheap concept->model mapping."""
    for o in out.values():
        ev, sup, ag = {}, set(), set()
        for c in o["claims"]:
            w = BASIS_W.get(c["basis"], 0.2); ev[c["paper"]] = max(ev.get(c["paper"], 0), w)
            if c["direction"] == "positive": sup.add(c["paper"])
            elif c["direction"] == "negative": ag.add(c["paper"])
        ids = [p["id"] for p in o["papers"]]
        for a in ids: ev.setdefault(a, 0.1)
        cw = sum(math.log1p(cites.get(a) or 0) for a in ids)
        pos, neg = o["dir"]["positive"], o["dir"]["negative"]
        c = {"evidence": round(sum(ev.values()), 2), "citations": round(0.25 * cw, 2), "contested": 1.5 if o["contested"] else 0.0,
             "mentions": round(0.5 * math.log1p(o["mentions"]), 2)}
        o["imp"] = dict(c, score=round(sum(c.values()), 2), n_papers=len(ids), claim_papers=o["claim_papers"], papers_for=len(sup), papers_against=len(ag),
                        measured=sum(1 for x in o["claims"] if x["basis"] == "measured"), asserted=sum(1 for x in o["claims"] if x["basis"] == "asserted"),
                        cited=sum(1 for x in o["claims"] if x["basis"] == "cited"), balance=round((pos - neg) / (pos + neg), 2) if pos + neg else None,
                        citations_raw=sum(cites.get(a) or 0 for a in ids))


def _toks(s):
    ws = [w for w in re.findall(r"[a-z0-9]+", (s or "").lower().replace("-", " ")) if w not in STOP]
    return {w[:-1] if len(w) > 3 and w.endswith("s") else w for w in ws}


ACR = re.compile(r"[A-Z][A-Z0-9\-]{1,7}")


def _acronyms(i):
    """Upper-case short aliases (MHA, GQA; not config keys) and the name itself when it is one, lower-cased."""
    out = {a.lower() for a in i["aliases"] if ACR.fullmatch(a)}
    if ACR.fullmatch(i["name"]): out.add(i["name"].lower())
    return out


def _initials(i):
    w = [x for x in re.findall(r"[A-Za-z0-9]+", i["name"].replace("-", " ")) if x.lower() not in STOP]
    return "".join(x[0] for x in w).lower() if len(w) >= 2 else ""


def suggest(ideas, decided, limit=80):
    """Pairs likely to be duplicates, best first: [{a, b, score, why[]}]. Cheap, no embeddings: token Jaccard, name containment,
    shared acronym, registry related/relation links. Pairs in `decided` (frozensets of slugs) are skipped."""
    info = {i["slug"]: (_toks(i["name"]), _acronyms(i), _initials(i), {a.lower() for a in i["aliases"]}, i["name"].lower()) for i in ideas}
    rel = {}
    for i in ideas:
        o = i.get("related")
        for x in ([o] if isinstance(o, str) else o or []): rel[frozenset((i["slug"], x))] = i.get("relation") or "related"
    out = []
    for x in range(len(ideas)):
        for y in range(x + 1, len(ideas)):
            A, B = ideas[x], ideas[y]; key = frozenset((A["slug"], B["slug"]))
            if key in decided: continue
            ta, aa, ia, la, na = info[A["slug"]]; tb, ab, ib, lb, nb = info[B["slug"]]
            score, why = 0.0, []
            if ta and tb:
                j = len(ta & tb) / len(ta | tb)
                if j >= 0.5: score, why = j, ["name overlap %d%%" % round(100 * j)]
                if (ta < tb or tb < ta) and min(len(ta), len(tb)) >= 2: score, why = max(score, 0.7), why + ["one name contains the other"]
            if (aa & ab) or (aa & {ib, nb}) or (ab & {ia, na}) or (aa & lb) or (ab & la):
                score, why = max(score, 0.8), why + ["same acronym"]
            if key in rel: score, why = max(score, 0.6), why + ["registry: " + rel[key]]
            if A.get("parent") == B["slug"] or B.get("parent") == A["slug"]: score *= 0.5   # already parent and child
            if score >= 0.5 and why: out.append({"a": A["slug"], "b": B["slug"], "score": round(score, 2), "why": why})
    out.sort(key=lambda s: (-s["score"], s["a"], s["b"]))
    return out[:limit]


def build(root, db_path=None):
    by = {i["slug"]: i for i in _registry(root)}
    for i in by.values(): i["aliases"] = list(i.get("aliases") or []); i["papers"] = list(i.get("papers") or [])
    decs = [d for d in read_decisions(root) if d["a"] in by and d["b"] in by]
    merged, parent_set = {}, {}

    def top(s):
        seen = set()
        while s in merged and s not in seen: seen.add(s); s = merged[s]
        return s
    for d in decs:   # in file order: same -> b merged into a (chains followed), child_of -> b's parent is a
        if d.get("decision") == "same":
            if top(d["a"]) != top(d["b"]): merged[top(d["b"])] = top(d["a"])
        elif d.get("decision") == "child_of": parent_set[d["b"]] = d["a"]
    decided = {frozenset((d["a"], d["b"])) for d in decs}
    ments, titles, claims = _mentions(root)
    titles_db, cites = {}, {}
    if db_path and os.path.isfile(db_path):
        try:
            db = sqlite3.connect("file:%s?mode=ro" % db_path, uri=True)
            titles_db = {a: t for a, t in db.execute("select arxiv_id, title from papers where arxiv_id is not null")}
            cites = {a: c for a, c in db.execute("select arxiv_id, citations from papers where arxiv_id is not null")}
        except Exception: pass
    out = {s: {"slug": s, "name": i["name"], "aliases": list(i["aliases"]), "definition": i.get("definition") or "", "status": i.get("status") or "candidate",
               "merged": [], "papers": set(i["papers"]), "rels": {}, "mentions": 0, "quotes": [], "pm": {}} for s, i in by.items() if s not in merged}
    for s, i in by.items():
        o = out[top(s)]
        if s != o["slug"]:
            o["merged"].append({"slug": s, "name": i["name"]})
            o["aliases"] += [x for x in [i["name"]] + i["aliases"] if x not in o["aliases"]]
            o["papers"] |= set(i["papers"])
            o["definition"] = o["definition"] or i.get("definition") or ""
        for ax, ms in (ments.get(s) or {}).items():
            o["papers"].add(ax); o["pm"][ax] = o["pm"].get(ax, 0) + len(ms)
            for rel, q, anchor in ms:
                o["mentions"] += 1; o["rels"][rel] = o["rels"].get(rel, 0) + 1
                o["quotes"].append({"paper": ax, "rel": rel, "quote": q, "anchor": anchor})
    for s, o in out.items():
        p = parent_set.get(s) or by[s].get("parent")
        p = top(p) if p in by else None
        o["parent"] = p if p in out and p != s else None
    for s, o in out.items():
        o["children"] = sorted(c for c, x in out.items() if x["parent"] == s)
        o["papers"] = [{"id": ax, "title": titles_db.get(ax) or titles.get(ax) or "", "n": o["pm"].get(ax, 0)}
                       for ax in sorted(o["papers"], key=lambda a: (-o["pm"].get(a, 0), a))]
        del o["pm"]; o["quotes"] = o["quotes"][:10]
    _claims(out, claims, top, titles)
    _importance(out, cites)
    live = [dict(by[s], aliases=out[s]["aliases"], parent=out[s]["parent"]) for s in out]
    sug = suggest(live, decided)
    return {"ideas": sorted(out.values(), key=lambda o: (-o["imp"]["score"], o["name"].lower())), "suggestions": sug, "decided": len(decs), "claims": len(claims),
            "papers_labelled": len(titles)}
