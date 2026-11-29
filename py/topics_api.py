"""Saved topics (#/topics, #/topic/<slug>): GET /api/topics, GET /api/topic?slug=, POST /api/topic (save), POST /api/topic-delete. Read-only on the DB; the Rust serve must port it.
A topic lives in seeds/topics.csv (slug,name,focus,queries,seeds,include,exclude; lists separated by `|`, seeds by spaces) and optionally seeds/topics/<slug>.txt (more seed arXiv ids, one per line).
Papers = union of query hits (words + meaning), meaning neighbours of the seed centroid (pgvector; prefers bge-small when it covers enough papers, else the largest vector table),
and citation neighbours of the seeds (references and cited-by), fused by weighted reciprocal rank; excluded terms drop a paper, a paper needs an include word in title or abstract.
Each paper carries its "why" chips. Read status: seeds/paper_read.csv (shared with #/learn)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, re, time, threading, pgdb, papers_api, open_api

FIELDS = ["slug", "name", "focus", "queries", "seeds", "include", "exclude"]
SLUG = re.compile(r"^[a-z0-9][a-z0-9\-]{0,60}$")
_C = {}; _L = threading.Lock()
W_VEC, W_Q, W_CIT, W_WORD = 1.0, 1.0, 0.7, 0.5


def _file(root): return os.path.join(root, "seeds", "topics.csv")
def _split(s): return [x.strip() for x in (s or "").split("|") if x.strip()]


def load_all(root):
    try:
        with open(_file(root), newline="", encoding="utf-8") as fh: rows = list(csv.DictReader(fh))
    except OSError: return []
    out = []
    for r in rows:
        if not SLUG.match(r.get("slug") or ""): continue
        seeds = re.findall(r"\d{4}\.\d{4,5}", r.get("seeds") or "")
        try: seeds += re.findall(r"\d{4}\.\d{4,5}", open(os.path.join(root, "seeds", "topics", r["slug"] + ".txt"), encoding="utf-8").read())
        except OSError: pass
        out.append({"slug": r["slug"], "name": r.get("name") or r["slug"], "focus": r.get("focus") or "", "queries": _split(r.get("queries")),
                    "seeds": list(dict.fromkeys(seeds)), "include": _split(r.get("include")), "exclude": _split(r.get("exclude"))})
    return out


def _write(root, cur):
    with open(_file(root), "w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh); w.writerow(FIELDS)
        for t in cur: w.writerow([t["slug"], t["name"], t["focus"], "|".join(t["queries"]), " ".join(t["seeds"]), "|".join(t["include"]), "|".join(t["exclude"])])
    with _L: _C.clear()


def save(root, j):
    slug = (j.get("slug") or "").strip().lower()
    if not SLUG.match(slug): return False, "bad slug (a-z, 0-9, -)"
    cur = {t["slug"]: t for t in load_all(root)}; old = cur.get(slug, {})
    def lst(k):
        if k not in j: return old.get(k, [])
        v = j[k] if isinstance(j[k], list) else (j[k] or "").split("|")
        return [x.strip() for x in v if x.strip()]
    seeds = re.findall(r"\d{4}\.\d{4,5}", " ".join(j["seeds"]) if isinstance(j.get("seeds"), list) else (j.get("seeds") or "")) if "seeds" in j else old.get("seeds", [])
    cur[slug] = {"slug": slug, "name": (j.get("name") or old.get("name") or slug).strip(), "focus": j.get("focus", old.get("focus", "")), "queries": lst("queries"),
                 "seeds": seeds, "include": lst("include"), "exclude": lst("exclude")}
    _write(root, list(cur.values())); return True, None


def delete(root, slug):
    _write(root, [t for t in load_all(root) if t["slug"] != slug]); return True, None


def _db(path): return pgdb.connect(f"file:{path}?mode=ro", uri=True)


def vec_table(db):
    """bge-small when it holds at least half as many vectors as the largest table, else the largest (paper_vec / e5-small)."""
    import search_models as sm
    n = {}
    for c in sm.MODELS.values():
        try: n[c["table"]] = db.execute("select count(*) from %s" % c["table"]).fetchone()[0]
        except pgdb.Error: db.rollback()
    if not n: return None
    best = max(n, key=n.get)
    return "paper_vec_bge_small" if n.get("paper_vec_bge_small", 0) * 2 >= n[best] else best


def _terms(ts): return [re.compile(r"\b" + re.escape(t.lower()), re.I) for t in ts]
def _short(q): return q if len(q) < 60 else q[:57] + "..."


def build(root, path, slug, sem=None, k=150):
    T = next((t for t in load_all(root) if t["slug"] == slug), None)
    if not T: return None
    rf = open_api.read_file(root); ck = (slug, repr(T), os.path.getmtime(rf) if os.path.exists(rf) else 0)
    with _L:
        hit = _C.get(ck)
        if hit and time.time() - hit[0] < 300: return hit[1]
    db = _db(path); seed_ids = {}
    for s in T["seeds"]:
        r = db.execute("select id from papers where lower(arxiv_id)=?", (s.lower(),)).fetchone()
        if r: seed_ids[s] = r[0]
    sid = list(seed_ids.values()); why = {}; lists = []   # lists: (ranked ids, weight)

    def add(i, kind, text, rank=None, n=None): why.setdefault(i, []).append({"k": kind, "t": text, **({"r": rank} if rank else {}), **({"n": n} if n else {})})
    for q in T["queries"]:
        wl = papers_api.word_ids(db, q, k); ml = []
        for r, i in enumerate(wl[:50]): add(i, "words", _short(q), r + 1)
        if sem and not papers_api.FTS_RAW.search(q):
            try:
                ml = [i for i, _ in sem(q, k)]
                for r, i in enumerate(ml[:50]): add(i, "meaning", _short(q), r + 1)
            except Exception: pass
        lists.append((papers_api.rrf([ml, wl], weights=[1, W_WORD]) if ml else wl, W_Q))
    used = vec_table(db) if sid else None
    if used:
        try:
            rows = db.execute(f"with c as (select avg(emb) e from {used} where paper_id in ({','.join(map(str, sid))})) select v.paper_id, 1 - (v.emb <=> c.e) from {used} v, c where c.e is not null order by v.emb <=> c.e limit {k}").fetchall()
            for r, (i, s) in enumerate(rows):
                if i not in sid and r < 80: add(i, "neighbour", "near the seeds (%.2f)" % s, r + 1)
            lists.append(([i for i, _ in rows], W_VEC))
        except pgdb.Error: db.rollback()
    if sid:
        L = ",".join(map(str, sid)); cnt = {}
        for kind, q in (("cites", f"select distinct citing_id, cited_id from citations where cited_id in ({L}) and citing_id not in ({L})"),
                        ("cited", f"select distinct cited_id, citing_id from citations where citing_id in ({L}) and cited_id is not null and cited_id not in ({L})")):
            for i, s in db.execute(q): cnt.setdefault(i, {}).setdefault(kind, set()).add(s)
        inv = {v: a for a, v in seed_ids.items()}
        ranked = sorted(cnt, key=lambda i: -sum(len(v) for v in cnt[i].values()))
        for i in ranked[:600]:
            for kind, lab in (("cites", "cites "), ("cited", "cited by ")):
                if kind in cnt[i]:
                    ss = sorted(inv[s] for s in cnt[i][kind]); add(i, kind, lab + ", ".join(ss[:3]) + (" +%d" % (len(ss) - 3) if len(ss) > 3 else ""), n=len(ss))
        lists.append((ranked[:k], W_CIT))
    sc = {}
    for ids, w in lists:
        for r, i in enumerate(ids): sc[i] = sc.get(i, 0) + w / (60 + r + 1)
    for i in sid: sc[i] = sc.get(i, 0) + 1
    cand = sorted(sc, key=lambda i: -sc[i])[:500]; info = {}
    for s in range(0, len(cand), 250):
        for r in db.execute("select id, arxiv_id, title, year, published, citations, abstract from papers where id in (%s)" % ",".join(map(str, cand[s:s + 250]))): info[r[0]] = r
    inc, exc = _terms(T["include"]), _terms(T["exclude"])
    done = open_api.read_set(root); now = time.time(); out = []
    for i in cand:
        if i not in info: continue
        _, ax, t, y, pub, c, ab = info[i]; txt = (t or "") + " " + (ab or "")
        if i not in sid and any(e.search(txt) for e in exc): continue
        ni = sum(1 for e in inc if e.search(txt))
        if i not in sid and inc and ni == 0: continue   # on topic only when the title or abstract carries a focus word
        ch = list(why.get(i, []))
        if i in sid: ch.insert(0, {"k": "seed", "t": "seed"})
        s = sc[i] + 0.006 * min(ni, 4) + 0.006 * sum(1 for e in inc if e.search(t or "")) + 0.003 * (len({w["k"] for w in ch}) - 1)
        isnew = False
        if pub and ax not in done:
            try: isnew = now - time.mktime(time.strptime(pub[:10], "%Y-%m-%d")) < 30 * 86400
            except ValueError: pass
        out.append({"id": i, "ax": ax, "t": t, "y": papers_api.first_year(ax) or y, "c": c, "pub": (pub or "")[:10], "score": round(s, 5), "why": ch, "seed": i in sid,
                    "status": "read" if ax in done else ("new" if isnew else "unread")})
    out.sort(key=lambda p: -p["score"])
    res = {"topic": T, "seeds_found": len(sid), "vectors": used, "papers": out[:300], "total": len(out),
           "counts": {s: sum(1 for p in out if p["status"] == s) for s in ("unread", "new", "read")}}
    with _L: _C[ck] = (time.time(), res)
    return res


def index(root):
    done = open_api.read_set(root)
    return {"topics": [{"slug": t["slug"], "name": t["name"], "focus": t["focus"], "seeds": len(t["seeds"]), "queries": len(t["queries"]),
                        "seeds_read": sum(1 for s in t["seeds"] if s in done)} for t in load_all(root)]}
