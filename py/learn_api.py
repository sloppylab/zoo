"""One-paper-at-a-time learning path (#/learn): GET /api/learn-next and /api/learn-card?id=. Read-only on the DB; the Rust serve must port it.
Rules first: lineage order from seeds/learn_lineage.csv, key ideas from paragraph labels (rel=proposes, headline chunks, claims), adopters from
labels + citations. Haiku only writes the reading questions (and the key ideas of papers without labels), cached in seeds/learn_cards.jsonl and
loaded into live.learn_cards by scripts/load_learn.py. Read state: seeds/paper_read.csv (open_api.read_set)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, glob, json, re, pgdb, ideas_api, open_api, papers_api

GENERIC_PAPERS = 40     # an idea mentioned by more papers than this is background, not a paper's own contribution
HEAD = ("abstract", "contribution", "motivation")


def lineage(root):
    f = os.path.join(root, "seeds", "learn_lineage.csv")
    with open(f, newline="", encoding="utf-8") as fh: return [r for r in csv.DictReader(fh) if r.get("arxiv_id")]


def _label_file(root, ax):
    for v in ("v3", "v2", "v1", "pilot"):
        f = os.path.join(ideas_api._library(root), "arxiv", ax.split(".")[0], ax, "extract", "paragraphs.%s.json" % v)
        if os.path.isfile(f): return f
    return None


def _doc(root, ax):
    f = os.path.join(ideas_api._library(root), "arxiv", ax.split(".")[0], ax, "parsed", "doc.json")
    try: return json.load(open(f, encoding="utf-8"))
    except Exception: return {}


def _stats(root, ax):
    """{slug: {prop, head, claims, quote, anchor, rels}} from the paper's labels."""
    f = _label_file(root, ax)
    if not f: return None
    try: d = json.load(open(f, encoding="utf-8"))
    except Exception: return None
    S = {}
    for ch in d.get("chunks") or []:
        l = ch.get("label") or {}; head = l.get("type") in HEAD or ch.get("kind") == "abstract"
        for i in l.get("ideas") or []:
            s = i.get("slug")
            if not s: continue
            x = S.setdefault(s, {"prop": 0, "head": 0, "claims": 0, "quote": "", "anchor": "", "rels": {}})
            r = i.get("rel") or ""; x["rels"][r] = x["rels"].get(r, 0) + 1
            if r == "proposes": x["prop"] += 1
            if head and r in ("proposes", "uses"): x["head"] += 1
            if r == "proposes" and (not x["quote"] or head): x["quote"] = i.get("quote") or ""; x["anchor"] = ch.get("anchor") or ""
        for c in l.get("claims") or []:
            s = c.get("about_slug")
            if s: S.setdefault(s, {"prop": 0, "head": 0, "claims": 0, "quote": "", "anchor": "", "rels": {}})["claims"] += 1
    return S


def _idea_row(o, d):
    m = o["imp"]
    return {"slug": o["slug"], "name": o["name"], "def": (o["definition"] or "")[:240], "meas": m["measured"], "asrt": m["asserted"], "pf": m["papers_for"], "pa": m["papers_against"], "np": len(o["papers"])}


def _in_abstract(root, ax, o):
    """The paper's own abstract names the idea (or one of its aliases)."""
    ab = re.sub(r"[\s\-_/]+", " ", (_doc(root, ax).get("abstract") or "").lower())
    return any(t in ab for t in _terms(o["name"], o.get("aliases")))


def key_ideas(root, d, ax, k=3):
    """Top ideas the paper itself proposes. Rule: score = 3*proposes + claims + 3*headline mentions; background ideas (many papers) and
    siblings under one parent are dropped. None when the paper has no labels."""
    S = _stats(root, ax)
    if S is None: return None
    cand = []
    for s, x in S.items():
        s = d["gone"].get(s, s); o = d["by"].get(s)
        if not o or not x["prop"] or len(o["papers"]) > GENERIC_PAPERS: continue
        sc = 3 * x["prop"] + x["claims"] + 3 * x["head"] + (10 if _in_abstract(root, ax, o) else 0)
        cand.append((sc, o, x))
    cand.sort(key=lambda t: (-t[0], t[1]["name"])); out, fam = [], set()
    nt = lambda o: set(re.findall(r"[a-z0-9]+", o["name"].lower()))
    cand = [t for t in cand if not any(t[1] is not u[1] and nt(t[1]) < nt(u[1]) for u in cand)]   # drop "scaling laws" when "hyperparameter scaling laws" is there
    for sc, o, x in cand:
        f = o["parent"] or o["slug"]
        if f in fam or o["slug"] in fam: continue
        fam.add(f); fam.add(o["slug"])
        mine = [c for c in o["claims"] if c["paper"] == ax]
        mine.sort(key=lambda c: (c.get("basis") != "measured", c.get("direction") != "positive"))
        r = _idea_row(o, d); r.update(src="labels", score=sc, quote=x["quote"], anchor=x["anchor"],
                                      claim=(mine[0].get("claim") if mine else ""), claim_anchor=(mine[0].get("anchor") if mine else ""), n_claims=len(mine))
        out.append(r)
        if len(out) >= k: break
    return out


def _cached(db, ax):
    try:
        r = db.execute("select ideas, questions, model, made_at from learn_cards where arxiv_id=?", (ax,)).fetchone()
    except Exception: return None
    return {"ideas": json.loads(r[0] or "[]"), "questions": json.loads(r[1] or "[]"), "model": r[2], "made_at": r[3]} if r else None


def _same_name(a, b):
    """Haiku picked this registry idea for the paper's idea: keep the link only when the two names share at least half of their words (stems)."""
    t = lambda x: {w.rstrip("s") for w in re.findall(r"[a-z0-9]+", (x or "").lower()) if w not in ("of", "the", "a", "and", "with", "for", "in")}
    b2 = re.sub(r"\([^)]*\)", " ", b or "")      # "GRPO (group relative policy optimization)" is also "GRPO"
    for y in (b, b2):
        A, B = t(a), t(y)
        if A and B and len(A & B) / len(A | B) >= 0.5: return True
    return False


def _title(db, ax):
    r = db.execute("select id, title, year, citations from papers where arxiv_id=?", (ax,)).fetchone()
    return {"id": r[0], "t": r[1], "y": r[2], "c": r[3]} if r else {"id": None, "t": ax, "y": None, "c": None}


def _titles(db, axs):
    axs = sorted({a for a in axs if a}); out = {}
    for k in range(0, len(axs), 400):
        ch = axs[k:k + 400]
        for a, t, y in db.execute("select arxiv_id, title, year from papers where arxiv_id in (%s)" % ",".join("?" * len(ch)), ch): out[a] = {"t": t, "y": y}
    return out


def _short(t):
    t = re.sub(r"^\s*DeepSeek[\- ]?", "DeepSeek ", t or "").strip()
    return re.split(r"[:—]| -- ", t)[0].strip() or t


def _strip(rows, done, cur, T):
    """The lineage as a graph: nodes with state, edges `after`."""
    return [{"ax": r["arxiv_id"], "after": r["after"] or None, "role": r["role"], "t": r["name"], "read": r["arxiv_id"] in done, "cur": r["arxiv_id"] == cur} for r in rows]


def _models_citing(db, ax):
    return [r[0] for r in db.execute("select distinct m.slug from citations c join papers p on p.id=c.cited_id join model_papers mp on mp.paper_id=c.citing_id and mp.role='tech_report' "
                                     "join models m on m.id=mp.model_id where p.arxiv_id=? order by 1", (ax,))]


def _cites_in(db, ax, axs):
    """Which of `axs` this paper cites (citations table)."""
    q = ",".join("?" * len(axs))
    return [r[0] for r in db.execute("select distinct p2.arxiv_id from papers p1 join citations c on c.citing_id=p1.id join papers p2 on p2.id=c.cited_id where p1.arxiv_id=? and p2.arxiv_id in (%s)" % q, [ax] + list(axs))]


def pick_next(rows, done):
    """First unread main paper of the lineage (rows are in path order); then side papers whose `after` is read; None when nothing is left."""
    for r in rows:
        if r["role"] == "main" and r["arxiv_id"] not in done: return r["arxiv_id"]
    for r in rows:
        if r["arxiv_id"] not in done and (r["after"] in done): return r["arxiv_id"]
    return None


def options(rows, done, ax, k=2):
    """Next-read options after `ax`: unread lineage papers that come right after it (main first), then the first unread main paper, then side papers whose parent is read."""
    pool = [r for r in rows if r["arxiv_id"] not in done and r["arxiv_id"] != ax]
    first = [r for r in pool if r["after"] == ax]; rest = [r for r in pool if r["after"] != ax and (r["after"] in done or r["after"] == ax)]
    main = [r for r in pool if r["role"] == "main"][:1]
    out = []
    for r in sorted(first, key=lambda r: r["role"] != "main") + main + rest:
        if r["arxiv_id"] not in [o["arxiv_id"] for o in out]: out.append(r)
    return out[:k]


def card(root, path, key, ax=None):
    d = ideas_api.build_index(root, path); db = open_api._db(path); done = open_api.read_set(root); rows = lineage(root)
    allax = [r["arxiv_id"] for r in rows]; T = _titles(db, allax)
    cur = ax or pick_next(rows, done)
    if not cur:   # lineage finished: hand over to the general path
        g = open_api.learn(root, path, key, n=2); return {"done": True, "strip": _strip(rows, done, None, T), "general": g["path"]}
    NM = {r["arxiv_id"]: r["name"] for r in rows}; nm = lambda a, T_: NM.get(a) or _short((T_.get(a) or {}).get("t") or a)
    row = next((r for r in rows if r["arxiv_id"] == cur), None); me = _titles(db, [cur]).get(cur, {}); tinfo = _title(db, cur)
    cache = _cached(db, cur) or {"ideas": [], "questions": []}
    ki = key_ideas(root, d, cur)
    if ki is None:    # no labels: the cached Haiku ideas, linked to registry ideas when the model found one
        ki = []
        for i in cache["ideas"]:
            o = d["by"].get(d["gone"].get(i.get("slug"), i.get("slug"))) if i.get("slug") else None
            if o and not _same_name(i["name"], o["name"]): o = None
            r = _idea_row(o, d) if o else {"slug": None, "name": i["name"], "def": "", "meas": 0, "asrt": 0, "pf": 0, "pa": 0, "np": 0}
            r.update(src="haiku", what=i.get("what"), quote=i.get("quote"), anchor=_anchor(root, cur, i.get("quote")), claim="", claim_anchor="", n_claims=0, name=i["name"], idea_name=r["name"]); ki.append(r)
    for i in ki:
        i.setdefault("what", i.get("def") or "")
    cited = [a for a in _cites_in(db, cur, [x for x in allax if x != cur])] if allax else []
    prev = row["after"] if row else None
    why = (row["why"] if row else "") or ""
    # what it changed: per key idea, later papers that use it (labels), and the model reports citing this paper
    ch = []
    for i in ki:
        ad = []
        if i.get("slug"):
            o = d["by"][i["slug"]]; seen = set()
            for qq in o["quotes"]:
                if qq["paper"] != cur and qq["paper"] > cur and qq["rel"] in ("uses", "adopts_from") and qq["paper"] not in seen:
                    seen.add(qq["paper"]); ad.append({"ax": qq["paper"], "rel": qq["rel"], "quote": qq["quote"], "anchor": qq["anchor"]})
        o = d["by"].get(i["slug"]) if i.get("slug") else None    # plus later lineage papers that name the idea in their text
        terms = _terms(i.get("idea_name") or i["name"], (o or {}).get("aliases")) | _terms(i["name"]); have = {x["ax"] for x in ad}
        for u in used_in(root, [r["arxiv_id"] for r in rows if r["arxiv_id"] > cur and r["arxiv_id"] not in have], terms): ad.append(dict(u, rel="named"))
        ad.sort(key=lambda x: x["ax"])
        ch.append(ad)
    T2 = _titles(db, [a["ax"] for ad in ch for a in ad] + [r["arxiv_id"] for r in options(rows, done, cur)] + ([prev] if prev else []) + cited)
    for i, ad in zip(ki, ch): i["adopters"] = [dict(a, t=nm(a["ax"], T2), y=T2.get(a["ax"], {}).get("y")) for a in ad[:6]]
    later = [r["arxiv_id"] for r in rows if r["arxiv_id"] > cur]
    cited_by = [a for a in later if cur in _cites_in(db, a, [cur])] if later else []
    models = _models_citing(db, cur)
    opts = [{"ax": r["arxiv_id"], "role": r["role"], "t": r["name"], "why": r["why"], "full": (T2.get(r["arxiv_id"], T).get("t"))} for r in options(rows, done, cur)]
    return {"done": False, "ax": cur, "t": tinfo["t"], "y": tinfo["y"], "c": tinfo["c"], "read": cur in done, "role": row["role"] if row else None, "in_lineage": bool(row),
            "why": why, "labelled": _label_file(root, cur) is not None, "prev": {"ax": prev, "t": nm(prev, T2), "read": prev in done} if prev else None,
            "cites_path": [{"ax": a, "t": nm(a, T2), "read": a in done, "later": (allax.index(a) > allax.index(cur)) if cur in allax else False} for a in cited],
            "ideas": ki, "questions": cache["questions"], "q_model": cache.get("model"), "q_made": cache.get("made_at"),
            "changed": {"models": models[:10], "n_models": len(models), "cited_by_path": [{"ax": a, "t": nm(a, T), "read": a in done} for a in cited_by]},
            "next": opts, "strip": _strip(rows, done, cur, T)}


_DOCS = {}


def _paras(root, ax):
    f = os.path.join(ideas_api._library(root), "arxiv", ax.split(".")[0], ax, "parsed", "doc.json")
    try: m = os.stat(f).st_mtime_ns
    except OSError: return []
    c = _DOCS.get(ax)
    if c and c[0] == m: return c[1]
    P = [(x.get("anchor") or "", x.get("text") or "", re.sub(r"[\s\-_/]+", " ", (x.get("text") or "").lower())) for x in (_doc(root, ax).get("chunks") or []) if x.get("kind") == "para"]
    _DOCS[ax] = (m, P); return P


def _terms(name, aliases=()):
    """Phrases that mean the idea in running text: its name, aliases and a parenthetical acronym; a lone generic word is never a term."""
    out = set()
    for n in [name] + list(aliases or []):
        for t in re.findall(r"\(([A-Za-z0-9\-]{3,})\)", n or ""): out.add(t.lower())
        t = re.sub(r"\([^)]*\)", " ", n or ""); t = re.sub(r"[\s\-_/]+", " ", t.lower()).strip()
        if len(t.split()) >= 2 or len(t) >= 6: out.add(t)
        m = re.match(r"\s*([A-Z][A-Z0-9]{3,})\b", n or "")      # a leading acronym such as GRPO
        if m: out.add(m.group(1).lower())
    return out


def used_in(root, axs, terms):
    """[{ax, anchor, quote}]: the first paragraph of each paper in `axs` that names the idea."""
    out = []
    for a in axs:
        for anchor, text, low in _paras(root, a):
            hit = next((t for t in terms if re.search(r"(?<![a-z0-9])" + re.escape(t) + r"(?![a-z0-9])", low)), None)
            if hit:
                i = low.find(hit); out.append({"ax": a, "anchor": anchor, "quote": text[max(0, i - 80):i + 160].strip(), "term": hit}); break
    return out


def _anchor(root, ax, quote):
    if not quote: return ""
    norm = lambda s: " ".join(re.sub(r"[\$\\{}]", "", s or "").lower().split()); nq = norm(quote)
    for c in _doc(root, ax).get("chunks") or []:
        if nq and nq in norm(c.get("text")): return c.get("anchor") or ""
    return ""
