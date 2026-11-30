"""Research ideas for the catalogue (GET /api/ideas, POST /api/idea-decision). Stdlib only; the Rust serve must port it.
Ideas: scripts/pilot/ideas_registry.json (override: $ZOO_IDEAS_REGISTRY). Mentions: paragraph labels of every paper in the library
(library/arxiv/<yymm>/<id>/extract/paragraphs.v2.json, $ZOO_LIBRARY overrides the library root), chunk.label.ideas[].
Human decisions: seeds/idea_decisions.csv (a,b,decision,decided_at), the only place they live. same = b becomes an alias of a,
child_of = b's parent is a, different = never suggest the pair again."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, glob, json, math, os, re, pgdb, time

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
    invalidate()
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


def _same_outcome(a, b):
    """Two outcome strings measure the same thing: equal, or stemmed content words overlap by >= 50% (Jaccard) or one contains the other."""
    ta, tb = _toks(a), _toks(b)
    if not ta or not tb: return False
    return ta == tb or len(ta & tb) / len(ta | tb) >= 0.5 or (min(len(ta), len(tb)) >= 2 and (ta <= tb or tb <= ta))


def _comparable(x, y):
    """Two claims are about the same experiment question: both MEASURED with a number each (a "models fail" claim without a counterpart is not a comparison),
    the same counterpart (a real one: vs is not empty), the same outcome, and a benchmark / setting and metric that do not differ (when both state them)."""
    if x.get("basis") != "measured" or y.get("basis") != "measured": return False
    if not (x.get("vs") or "") or (x.get("vs") or "") != (y.get("vs") or ""): return False
    nx = [n for n in x.get("numbers") or [] if isinstance(n, dict) and n.get("value")]
    ny = [n for n in y.get("numbers") or [] if isinstance(n, dict) and n.get("value")]
    if not nx or not ny or not _same_outcome(x.get("outcome") or "", y.get("outcome") or ""): return False
    cx, cy = _toks(x.get("conditions") or ""), _toks(y.get("conditions") or "")
    if cx and cy and not cx & cy: return False   # both state a setting or benchmark and share no word: different experiments
    mx = {t for n in nx for t in _toks(n.get("metric") or "")}
    my = {t for n in ny for t in _toks(n.get("metric") or "")}
    return not (mx and my and not mx & my)


def _compare(claims):
    """(contested, agreeing). A pair of claims from DIFFERENT papers is comparable (see _comparable); opposite directions (positive vs negative) = disagreement,
    equal direction = agreement. Each entry: {vs, outcome, positive: [papers], negative: [papers]} for contested, {vs, outcome, direction, papers} for agreeing.
    Audit 2026-11-29: 6 of 6, then 2 of 2 flags were false (a claim with no counterpart reads "positive/negative" as sentiment, not as an effect), so vs is required."""
    cs = [x for x in claims if x["direction"] in ("positive", "negative") and (x.get("outcome") or "").strip() and x.get("basis") == "measured" and x.get("vs")]
    con, agr = {}, {}
    for i, x in enumerate(cs):
        for y in cs[i + 1:]:
            if x["paper"] == y["paper"] or not _comparable(x, y): continue
            if x["direction"] != y["direction"]:
                p, n = (x, y) if x["direction"] == "positive" else (y, x)
                e = con.setdefault((x["vs"], x["outcome"]), {"vs": x["vs"], "outcome": x["outcome"], "positive": set(), "negative": set()}); e["positive"].add(p["paper"]); e["negative"].add(n["paper"])
            else:
                e = agr.setdefault((x["vs"], x["direction"], x["outcome"]), {"vs": x["vs"], "outcome": x["outcome"], "direction": x["direction"], "papers": set()}); e["papers"] |= {x["paper"], y["paper"]}
    return ([dict(e, positive=sorted(e["positive"]), negative=sorted(e["negative"])) for e in con.values()],
            [dict(e, papers=sorted(e["papers"])) for e in agr.values()])


def _contested(claims): return _compare(claims)[0]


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
        o["contested"], o["agreeing"] = _compare(c)
        o["claim_papers"] = len({x["paper"] for x in c})
        o["claims"].sort(key=lambda x: (x["vs"] or "~", x["direction"], x["paper"]))


BASIS_W = {"measured": 1.0, "asserted": 0.4, "cited": 0.2}   # experiment/ablation > author assertion > citing others


def _importance(out, cites):
    """importance = evidence + citations + contested + mentions (all components kept in o["imp"] so the UI can show why):
      evidence  = sum over papers with a claim of the strongest basis weight in that paper (measured 1, asserted .4, cited .2); mention-only paper .1
      citations = 0.25 * sum over the idea's papers of log1p(citations)
      contested = +1.5 if two papers disagree (one positive, one negative, same counterpart and same outcome)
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
    pos = {i["slug"]: n for n, i in enumerate(ideas)}
    tok, tgt = {}, {}   # inverted indexes: pairs that can score >= .5 share a name token, or an acronym with the other's name/initials/alias
    for n, i in enumerate(ideas):
        ta, aa, ia, la, na = info[i["slug"]]
        for t in ta: tok.setdefault(t, []).append(n)
        for k in aa | la | {ia, na}:
            if k: tgt.setdefault(k, []).append(n)
    cand = set()
    for n, i in enumerate(ideas):
        ta, aa = info[i["slug"]][:2]
        for t in ta: cand.update((n, m) if n < m else (m, n) for m in tok[t] if m != n)
        for a in aa: cand.update((n, m) if n < m else (m, n) for m in tgt.get(a, ()) if m != n)
    cand.update((pos[a], pos[b]) if pos[a] < pos[b] else (pos[b], pos[a]) for a, b in map(tuple, rel) if a in pos and b in pos and a != b)
    if True:
        for x, y in sorted(cand):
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


def _owner_review(root, ideas, decided):
    """Gold-set pairs the owner should label first (tests/ideas/owner_review.csv, made by scripts/pilot/gold_owner.py pick). They head the
    suggestion queue with score 9; once clicked they land in seeds/idea_decisions.csv and `gold_owner.py import` turns them into source=owner gold rows."""
    f = os.path.join(root, "tests", "ideas", "owner_review.csv")
    if not os.path.isfile(f): return []
    slugs = {i["slug"] for i in ideas}
    with open(f, newline="", encoding="utf-8") as fh:
        return [{"a": r["a_slug"], "b": r["b_slug"], "score": 9, "why": ["gold set: owner label needed"]} for r in csv.DictReader(fh)
                if r["a_slug"] in slugs and r["b_slug"] in slugs and frozenset((r["a_slug"], r["b_slug"])) not in decided]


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
    if db_path:
        need = sorted({ax for m in ments.values() for ax in m} | {ax for i in by.values() for ax in i["papers"]})
        try:
            db = pgdb.connect("file:%s?mode=ro" % db_path, uri=True)
            for k in range(0, len(need), 500):
                ch = need[k:k + 500]
                for a, t, c in db.execute("select arxiv_id, title, citations from papers where arxiv_id in (%s)" % ",".join("?" * len(ch)), ch): titles_db[a] = t; cites[a] = c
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
    kids = {}
    for c, x in out.items():
        if x["parent"]: kids.setdefault(x["parent"], []).append(c)
    def _desc(s, seen=None):
        seen = seen if seen is not None else {s}; r = []
        for c in kids.get(s, []):
            if c not in seen: seen.add(c); r.append(c); r += _desc(c, seen)
        return r
    roll = {}
    for s, o in out.items():   # roll-up: a broader idea also counts the papers and mentions of its narrower ideas (shown as "including N narrower ideas")
        ds = _desc(s); roll[s] = ds
        o["narrower"] = len(ds); o["papers_rolled"] = set(o["papers"]).union(*[out[c]["papers"] for c in ds]) if ds else set(o["papers"])
        o["mentions_rolled"] = o["mentions"] + sum(out[c]["mentions"] for c in ds)
        o["rollup_note"] = ("including %d narrower idea%s" % (len(ds), "" if len(ds) == 1 else "s")) if ds else ""
    for s, o in out.items():
        o["np_rolled"] = len(o.pop("papers_rolled"))
        o["children"] = sorted(kids.get(s, []))
        o["papers"] = [{"id": ax, "title": titles_db.get(ax) or titles.get(ax) or "", "n": o["pm"].get(ax, 0)}
                       for ax in sorted(o["papers"], key=lambda a: (-o["pm"].get(a, 0), a))]
        del o["pm"]; o["quotes"] = o["quotes"][:10]
    _claims(out, claims, top, titles)
    _importance(out, cites)
    live = [dict(by[s], aliases=out[s]["aliases"], parent=out[s]["parent"]) for s in out]
    sug = _owner_review(root, live, decided) + suggest(live, decided)
    return {"ideas": sorted(out.values(), key=lambda o: (-o["imp"]["score"], o["name"].lower())), "suggestions": sug, "decided": len(decs), "claims": len(claims),
            "papers_labelled": len(titles), "labelled_ids": set(titles)}


# ---- cached, split endpoints: list (ranked page), detail (one idea), queue (merge suggestions); build() above stays the one source of truth ----
import threading
_C = {"key": None, "t": 0, "d": None}
_CL = threading.Lock()


def _key(root, db_path):
    ks = []
    for f in (os.environ.get("ZOO_IDEAS_REGISTRY") or os.path.join(root, "scripts", "pilot", "ideas_registry.json"), decisions_file(root),
              os.path.join(root, "tests", "ideas", "owner_review.csv")):
        try: ks.append(os.stat(f).st_mtime_ns)
        except OSError: ks.append(0)
    lab = glob.glob(os.path.join(_library(root), "arxiv", "*", "*", "extract", "paragraphs.v3.json"))
    ks.append(len(lab)); ks.append(max((os.stat(f).st_mtime_ns for f in lab), default=0))
    return tuple(ks)


def invalidate():
    with _CL: _C["key"] = None; _C["t"] = 0


def build_index(root, db_path=None):
    """build() cached; the inputs' mtimes are re-checked at most every 5 s."""
    with _CL:
        if _C["d"] is not None and time.time() - _C["t"] < 5: return _C["d"]
    k = _key(root, db_path)
    with _CL:
        if _C["d"] is not None and _C["key"] == k: _C["t"] = time.time(); return _C["d"]
    d = build(root, db_path); d["by"] = {o["slug"]: o for o in d["ideas"]}
    byp = {}
    for o in d["ideas"]:
        for p in o["papers"]: byp.setdefault(p["id"], []).append(o)
    d["byp"] = byp
    d["gone"] = {m["slug"]: o["slug"] for o in d["ideas"] for m in o["merged"]}
    with _CL: _C.update(key=k, t=time.time(), d=d)
    return d


def _row(o):
    m = o["imp"]; dr = o["dir"]
    return {"slug": o["slug"], "name": o["name"], "status": o["status"], "def": (o["definition"] or "")[:200], "mentions": o["mentions"], "np": len(o["papers"]),
            "dir": dr, "contested": len(o["contested"]), "cp": o["claim_papers"], "nm": len(o["merged"]), "parent": o["parent"], "nn": o.get("narrower", 0), "np_rolled": o.get("np_rolled", 0), "rollup_note": o.get("rollup_note", ""),
            "score": m["score"], "meas": m["measured"], "asrt": m["asserted"], "cited": m["cited"], "imp": {k: m[k] for k in ("evidence", "citations", "contested", "mentions", "citations_raw", "n_papers")},
            "basis": "measured" if m["measured"] else "asserted" if m["asserted"] else "cited" if m["cited"] else ""}


def list_page(root, db_path, q="", status="", sort="importance", contested=False, basis="", n=150):
    d = build_index(root, db_path); A = d["ideas"]; q = q.lower().strip()
    R = [o for o in A if (not status or o["status"] == status) and (not contested or o["contested"]) and (not basis or _row_basis(o) == basis)
         and (not q or q in (o["name"] + " " + " ".join(o["aliases"]) + " " + o["definition"]).lower())]
    ks = {"mentions": lambda o: (-o["mentions"], -len(o["papers"]), o["name"].lower()), "name": lambda o: o["name"].lower(), "papers": lambda o: (-len(o["papers"]), o["name"].lower()),
          "claims": lambda o: (-o["claim_papers"], -len(o["claims"]), o["name"].lower()), "positive": lambda o: (-o["dir"]["positive"], o["name"].lower()),
          "negative": lambda o: (-o["dir"]["negative"], o["name"].lower())}
    R.sort(key=ks.get(sort, lambda o: (-o["imp"]["score"], o["name"].lower())))
    st = {}
    for o in A: st[o["status"]] = st.get(o["status"], 0) + 1
    return {"ideas": [_row(o) for o in R[:max(1, min(int(n), 1000))]], "total": len(R), "all": len(A), "status": st, "contested": sum(1 for o in A if o["contested"]),
            "max": max([0.01] + [o["imp"]["score"] for o in A]), "decided": d["decided"], "claims": d["claims"], "papers_labelled": d["papers_labelled"], "queue": len(d["suggestions"])}


def _row_basis(o):
    m = o["imp"]
    return "measured" if m["measured"] else "asserted" if m["asserted"] else "cited" if m["cited"] else "none"


def detail(root, db_path, slug):
    d = build_index(root, db_path); o = d["by"].get(slug)
    if o is None:
        g = d["gone"].get(slug)
        return {"redirect": g} if g else None
    names = {}
    for s in [o["parent"]] + o["children"] + [c.get("vs") for c in o["claims"]]:
        if s and s in d["by"]: names[s] = d["by"][s]["name"]
    return dict(o, names=names)


def queue(root, db_path):
    d = build_index(root, db_path); out = []
    for p in d["suggestions"]:
        card = lambda s: {k: (d["by"][s][k] if k != "def" else d["by"][s]["definition"][:260]) for k in ("slug", "name", "status")} | {"def": d["by"][s]["definition"][:260],
              "mentions": d["by"][s]["mentions"], "np": len(d["by"][s]["papers"]), "aka": [a for a in d["by"][s]["aliases"] if "_" not in a][:4]} if s in d["by"] else {"slug": s, "name": s}
        out.append(dict(p, A=card(p["a"]), B=card(p["b"])))
    return {"suggestions": out}


def paper_ideas(root, db_path, ax):
    """Ideas and claims one paper contributes: {labelled, ideas: [{slug, name, n, claims[]}]}; claims first, then mention-only ideas."""
    d = build_index(root, db_path); out = []
    for o in d["byp"].get(ax, []):
        n = next((p["n"] for p in o["papers"] if p["id"] == ax), 0)
        cl = [{k: c.get(k) for k in ("claim", "direction", "outcome", "basis", "vs", "vs_name", "anchor", "side")} for c in o["claims"] if c["paper"] == ax]
        for c in cl:
            if c["vs"] and c["vs"] in d["by"]: c["vs_name"] = d["by"][c["vs"]]["name"]
        out.append({"slug": o["slug"], "name": o["name"], "n": n, "claims": cl})
    out.sort(key=lambda i: (-len(i["claims"]), -i["n"], i["name"].lower()))
    return {"labelled": ax in d["labelled_ids"], "ideas": out}
