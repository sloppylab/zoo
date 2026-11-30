"""Papers for the catalogue (GET /api/papers, /api/paper?id=<arxiv>, /api/paper-pdf?id=<arxiv>). Read-only; the Rust serve must port it.
Signals per paper: total citations and per year (OpenAlex, `zoo paper counts`), FWCI, builder citations (cited by a model tech report
in the registry: model_papers.role = tech_report), models / datasets / benchmarks it belongs to, a derived kind."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import os, re, pgdb

ARXIV = re.compile(r"^(\d{4}\.\d{4,5}|[a-z\-]+(\.[A-Z]{2})?/\d{7})$")


def _db(path):
    return pgdb.connect(f"file:{path}?mode=ro", uri=True)


def _cols(db, t):
    return {r[1] for r in db.execute(f"pragma table_info({t})")}


def _years(db):
    if not db.execute("select 1 from sqlite_master where name='paper_citation_years'").fetchone(): return {}
    out = {}
    for pid, y, n in db.execute("select paper_id, year, n from paper_citation_years"): out.setdefault(pid, {})[y] = n
    return out


REPORT = re.compile(r"technical report|tech(nical)? report|herd of models|model card|: (open|efficient)[^:]*(foundation|language) models|^(gpt|llama|qwen|gemma|mistral|mixtral|phi|olmo|deepseek|glm|kimi|falcon|yi|baichuan|internlm|minicpm|smollm)[\w.\- ]*[:\s]", re.I)
BENCHY = re.compile(r"bench|eval|benchmark|leaderboard|exam|test|questions|\bqa\b|dataset|challenge|arena|tasks?\b", re.I)


def kind(linked_report, bench_link, dataset_link, title):
    """Paper kind for filters. A benchmark link alone is not enough (benchmarks often cite the model paper they come from)."""
    if linked_report or REPORT.search(title): return "model report"
    if bench_link and BENCHY.search(title): return "benchmark"
    if dataset_link: return "dataset"
    if re.search(r"\bsurvey\b|\breview of\b", title, re.I): return "survey"
    return "research"


def first_year(ax):
    """Year of first submission from a new-style arXiv id (YYMM.NNNNN); papers.year can be the latest version's year."""
    m = re.match(r"^(\d{2})(\d{2})\.\d{4,5}$", ax or "")
    return 2000 + int(m.group(1)) if m and 1 <= int(m.group(2)) <= 12 else None


def build_list(path):
    db = _db(path); pc = _cols(db, "papers")
    opt = lambda c: c if c in pc else "null"
    rows = db.execute(f"select id, arxiv_id, title, year, citations, {opt('fwci')}, {opt('cite_pct')}, hf_upvotes, fetch_tier, published from papers").fetchall()
    tech = {r[0] for r in db.execute("select distinct paper_id from model_papers where role='tech_report'")}
    builder = {}
    if tech:
        q = "select cited_id, count(distinct citing_id) from citations where cited_id is not null and citing_id in (%s) group by 1" % ",".join(map(str, tech))
        builder = dict(db.execute(q).fetchall())
    models = dict(db.execute("select paper_id, count(*) from model_papers where role in ('tech_report','introduces') group by 1").fetchall())
    dsets = dict(db.execute("select paper_id, count(*) from dataset_papers group by 1").fetchall())
    bench_ax = {r[0].lower() for r in db.execute("select arxiv_id from benchmark_info where arxiv_id is not null and arxiv_id<>''")}
    yrs = _years(db)
    out = []
    for pid, ax, t, y, c, fw, pct, up, tier, pub in rows:
        k = kind(pid in tech or bool(models.get(pid)), bool(ax and ax.lower() in bench_ax), bool(dsets.get(pid)), t or "")
        out.append({"id": pid, "ax": ax, "t": t, "y": first_year(ax) or y or (int(pub[:4]) if pub and pub[:4].isdigit() else None), "c": c, "fw": fw, "pct": pct,
                    "up": up, "tier": tier, "b": builder.get(pid, 0), "m": models.get(pid, 0), "d": dsets.get(pid, 0), "k": k,
                    "by": yrs.get(pid) or {}})
    return {"papers": out, "tech_reports": len(tech), "with_counts": sum(1 for p in out if p["c"] is not None)}


def build_one(path, ax):
    if not ax or not ARXIV.match(ax): return None
    db = _db(path); pc = _cols(db, "papers")
    opt = lambda c: c if c in pc else "null"
    r = db.execute(f"select id, arxiv_id, title, year, citations, {opt('fwci')}, {opt('cite_pct')}, abstract, hf_summary, hf_upvotes, url, published, primary_category, {opt('citations_at')} from papers where lower(arxiv_id)=lower(?)", (ax,)).fetchone()
    if not r: return None
    pid = r[0]
    p = dict(zip(["id", "ax", "t", "y", "c", "fw", "pct", "abs", "hfsum", "up", "url", "pub", "cat", "cat_at"], r))
    p["y"] = first_year(p["ax"]) or p["y"]
    p["authors"] = [a for (a,) in db.execute("select a.name from paper_authors pa join authors a on a.id=pa.author_id where pa.paper_id=? order by pa.pos", (pid,))]
    p["by"] = _years(db).get(pid) or {}
    tech = {x for (x,) in db.execute("select distinct paper_id from model_papers where role='tech_report'")}

    def plist(q, args):
        return [{"id": i, "ax": a, "t": t, "y": y, "c": c, "tr": i in tech} for i, a, t, y, c in db.execute(q, args)]
    p["refs"] = plist("select distinct q.id, q.arxiv_id, q.title, q.year, q.citations from citations c join papers q on q.id=c.cited_id where c.citing_id=? order by q.citations desc nulls last", (pid,))
    p["refs_raw"] = db.execute("select count(*) from citations where citing_id=? and cited_id is null", (pid,)).fetchone()[0]
    p["citedby"] = plist("select distinct q.id, q.arxiv_id, q.title, q.year, q.citations from citations c join papers q on q.id=c.citing_id where c.cited_id=? order by q.year desc, q.citations desc nulls last", (pid,))
    p["models"] = [{"slug": s, "role": ro} for s, ro in db.execute("select m.slug, mp.role from model_papers mp join models m on m.id=mp.model_id where mp.paper_id=? order by m.slug", (pid,))]
    p["datasets"] = [{"id": i, "name": n} for i, n in db.execute("select d.id, d.name from dataset_papers dp join datasets d on d.id=dp.dataset_id where dp.paper_id=?", (pid,))]
    p["benches"] = [n for (n,) in db.execute("select b.name from benchmark_info bi join benchmarks b on b.id=bi.benchmark_id where lower(bi.arxiv_id)=lower(?)", (r[1],))]
    p["ideas"] = [{"slug": s, "name": n, "role": ro} for s, n, ro in db.execute("select i.slug, i.name, l.role from idea_links l join ideas i on i.id=l.idea_id where l.from_kind='paper' and l.from_id=?", (pid,))]
    return p


def pdf_path(root, ax):
    """Newest library PDF of an arXiv id, or None. Ids are validated: no path traversal."""
    if not ax or not ARXIV.match(ax): return None
    d = os.path.join(root, "library", "arxiv", ax.split(".")[0] if "." in ax and "/" not in ax else ax.split("/")[0], ax.replace("/", "_"))
    if not os.path.isdir(d): return None
    vs = sorted((v for v in os.listdir(d) if re.fullmatch(r"v\d+", v)), key=lambda v: int(v[1:]), reverse=True)
    for v in vs:
        f = os.path.join(d, v, "paper.pdf")
        if os.path.isfile(f): return f
    return None


def labels(root, ax, v=""):
    """Paragraph labels of one paper: library/arxiv/<yymm>/<id>/extract/paragraphs.<v>.json (v3 default: scripts/pilot/label_v3.py,
    concepts + claims; v2: label_v2.py; v1: label_paragraphs.py). Falls back to the older file when the asked version is missing."""
    if not ax or not ARXIV.match(ax) or "/" in ax: return None
    d = os.path.join(root, "library", "arxiv", ax.split(".")[0], ax, "extract")
    for name in ([f"paragraphs.{v}.json"] if v in ("v1", "v2", "v3") else []) + ["paragraphs.v3.json", "paragraphs.v2.json", "paragraphs.v1.json", "paragraphs.pilot.json"]:
        f = os.path.join(d, name)
        if os.path.isfile(f): return open(f, "rb").read()
    return None


# ---- full-text search (GET /api/paper-search?q=) and library state (what is downloaded / parsed / labelled) ----
import glob, json, statistics

FTS_RAW = re.compile(r'["()*]|\b(OR|AND|NOT|NEAR)\b')


def _stem(w):
    for s in ("ers", "er", "ing", "ed", "es", "s"):
        if w.endswith(s) and len(w) - len(s) >= 4: return w[:-len(s)]
    return w


def fts_query(q):
    """User text -> FTS5 query. Text with quotes, parentheses, * or OR/AND/NOT is passed as is (FTS5 syntax);
    otherwise every word is cut to a crude stem and matched as a prefix, all words required (workers -> work*)."""
    q = (q or "").strip()
    if FTS_RAW.search(q): return q
    ws = [w for w in re.findall(r"[^\W_]+", q.lower()) if len(w) > 1]
    return " AND ".join(_stem(w) + "*" for w in ws)


def pg_tsquery(q):
    """(sql expression, param) for the user's text: FTS5-style syntax (quotes, parens, *, OR/AND/NOT) -> websearch_to_tsquery;
    plain words -> every stemmed word as a prefix, all required (to_tsquery 'work:* & foo:*')."""
    q = (q or "").strip()
    if FTS_RAW.search(q): return "websearch_to_tsquery('english', %s)", q.replace("*", "")
    ws = [w for w in re.findall(r"[^\W_]+", q.lower()) if len(w) > 1]
    return "to_tsquery('english', %s)", " & ".join(_stem(w) + ":*" for w in ws)


_LIBC = {}


def library_state(root):
    """Cached: the scan reads ~4k library folders and every doc.json (20+ s under load). Fresh for 10 min; after that the
    stale value is returned at once and a background thread refreshes it, so no request waits for the scan."""
    import threading, time as _t
    hit = _LIBC.get(root)
    if hit:
        if _t.time() - hit[0] > 600 and not _LIBC.get(("busy", root)):
            _LIBC[("busy", root)] = True
            def _refresh():
                try: _LIBC[root] = (_t.time(), _library_state(root))
                finally: _LIBC[("busy", root)] = False
            threading.Thread(target=_refresh, daemon=True).start()
        return hit[1]
    v = _library_state(root); _LIBC[root] = (_t.time(), v); return v


def _library_state(root):
    """{arxiv: {"f": source fetched, "p": parsed, "l": labelled (v3 claims)}} from library/arxiv/<yymm>/<id>/, plus parse stats."""
    have, chunks, tables, other, notab = {}, [], [], [], 0
    for st in glob.glob(os.path.join(root, "library", "arxiv", "*", "*", "status.json")):
        d = os.path.dirname(st); ax = os.path.basename(d)
        h = {"f": bool(glob.glob(os.path.join(d, "v*", "source.tar.gz")) or glob.glob(os.path.join(d, "v*", "paper.pdf"))),
             "p": os.path.isfile(os.path.join(d, "parsed", "doc.json")),
             "l": os.path.isfile(os.path.join(d, "extract", "paragraphs.v3.json"))}
        if not any(h.values()): continue
        have[ax] = {k: 1 for k, v in h.items() if v}
        if h["p"]:
            try: cs = json.load(open(os.path.join(d, "parsed", "doc.json"))).get("chunks", [])
            except Exception: continue
            chunks.append(len(cs)); t = sum(1 for c in cs if c.get("kind") == "table"); tables.append(t); notab += t == 0
            other.append(sum(1 for c in cs if c.get("role") == "other") / max(1, len(cs)))
    med = lambda v: statistics.median(v) if v else None
    q = {"parsed": len(chunks), "chunks_median": med(chunks), "chunks_min": min(chunks) if chunks else None, "tables_median": med(tables),
         "no_tables": notab, "other_role_median": med(other), "mostly_other": sum(1 for x in other if x > 0.5)}
    return have, q


ID_Q = re.compile(r"^(?:arxiv:)?\s*(\d{4}\.\d{4,5})(?:v\d+)?$", re.I)


def word_ids(db, q, k=100):
    """Paper ids matching the FTS query, best bm25 first (title weight 8). [] on an empty or invalid query."""
    fq = fts_query(q)
    if not fq: return []
    tq, arg = pg_tsquery(q)
    try: return [r[0] for r in db.execute(f"with q as (select {tq} as q) select p.id from papers p, q where p.tsv @@ q.q order by ts_rank_cd(p.tsv, q.q) desc, p.id limit ?".replace("%s", "?"), (arg, k))]
    except pgdb.Error: db.rollback(); return []


WORD_W = float(os.environ.get("ZOO_WORD_W", "0.5"))   # weight of the word list in hybrid fusion (meaning list = 1)


PHRASE_W = float(os.environ.get("ZOO_PHRASE_W", "0.5"))   # weight of the expanded-phrase list
_EXPANDING = set()


def expansion(q):
    """Cached LLM expansion of a short query (py/search_expand.py, Claude Haiku via the subscription CLI, about 8 s): returns it when cached; otherwise
    starts it in the background (once per query) and returns None, so this search is plain and the next identical one is expanded.
    ZOO_EXPAND=0 turns it off; whole-title and arXiv-id queries are not expanded."""
    q = " ".join((q or "").split())
    if os.environ.get("ZOO_EXPAND", "1") == "0" or ID_Q.match(q) or len(q.split()) > 12: return None
    import search_expand, threading
    x = search_expand.expand(q, live=False)
    if x is None and q not in _EXPANDING:
        _EXPANDING.add(q); threading.Thread(target=search_expand.expand, args=(q,), daemon=True).start()
    return x


def rrf(lists, k=60, weights=None):
    """Weighted reciprocal rank fusion of ranked id lists: score = sum w/(k+rank)."""
    sc = {}
    for n, ids in enumerate(lists):
        w = weights[n] if weights else 1
        for r, i in enumerate(ids): sc[i] = sc.get(i, 0) + w / (k + r + 1)
    return sorted(sc, key=lambda i: -sc[i])


def dedupe(db, ids):
    """Drop repeated rows of one paper (same normalized title; the arXiv-id row wins its place)."""
    info = {}
    for s in range(0, len(ids), 500):
        part = ids[s:s + 500]
        info.update({r[0]: (r[1], re.sub(r"\W+", " ", (r[2] or "").lower()).strip()) for r in db.execute("select id, arxiv_id, title from papers where id in (%s)" % ",".join(map(str, part)))})
    seen, out = {}, []
    for i in ids:
        ax, t = info.get(i, (None, str(i)))
        if t in seen:
            j = seen[t]
            if ax and not info[out[j]][0]: out[j] = i
            continue
        seen[t] = len(out); out.append(i)
    return out


def _norm(t): return re.sub(r"\W+", " ", (t or "").lower()).strip()


def exact_title_ids(db, q):
    """Papers whose whole title equals the query (ignoring case and punctuation); only for queries of 3+ words."""
    n = _norm(q)
    if n.count(" ") < 2 or FTS_RAW.search(q or ""): return []
    phrase = " <-> ".join("'%s':A" % w for w in n.split())   # weight A = title
    try: rows = db.execute("select id, arxiv_id, title from papers where tsv @@ to_tsquery('english', ?) limit 20", (phrase,)).fetchall()
    except pgdb.Error: db.rollback(); return []
    return [r[0] for r in sorted(rows, key=lambda r: r[1] is None) if _norm(r[2]) == n]


def rank(db, q, mode="hybrid", sem=None, k=100):
    """Ranked paper ids for a query. mode word: FTS only; semantic: vectors only; hybrid: RRF of both (falls back to word when `sem` is None
    or fails). `sem(q, k)` -> [(paper_id, score)]. A bare arXiv id (optionally arXiv:-prefixed) puts that paper first. Returns (ids, mode used)."""
    lists, used, ws, x = [], "word", [], None
    if mode in ("semantic", "hybrid") and sem:
        x = expansion(q)
        try:
            h = sem(q, k, x["descriptions"]) if x and x.get("descriptions") else sem(q, k)
            if h: lists.append([i for i, _ in h]); ws.append(1); used = "semantic" if mode == "semantic" else "hybrid"
        except Exception: pass
    if mode != "semantic" or not lists: lists.append(word_ids(db, q, k)); ws.append(WORD_W)
    if x and x.get("phrases") and mode == "hybrid":   # title-phrase boost: papers whose title/abstract contain an expanded synonym phrase, in the order of the phrases
        ph = []
        for p in x["phrases"]:
            for i in word_ids(db, '"%s"' % p.replace('"', "") if " " in p.strip() else p, 100):
                if i not in ph: ph.append(i)
        if ph: lists.append(ph); ws.append(PHRASE_W)
    ids = dedupe(db, rrf(lists, weights=ws) if len(lists) > 1 else lists[0])
    first = exact_title_ids(db, q)
    if first: ids = first + [i for i in ids if i not in first]
    m = ID_Q.match((q or "").strip())
    if m:
        r = db.execute("select id from papers where lower(arxiv_id)=?", (m.group(1),)).fetchone()
        if r: ids = [r[0]] + [i for i in ids if i != r[0]]
    return ids, used


def search(path, root, q, limit=300, sem=None, mode="hybrid"):
    """Paper search. Hybrid (meaning + words) when `sem` works, else words only. Result rows carry a snippet for word hits."""
    q = (q or "").strip(); fq = fts_query(q)
    if not fq: return {"q": q, "fts": fq, "total": 0, "papers": [], "mode": "word"}
    db = _db(path)
    ids, used = rank(db, q, mode, sem, limit)
    snip = {}
    tq, arg = pg_tsquery(q)
    for i in ids[:30]:   # snippets for the top 30 only
        try:
            r = db.execute("select ts_headline('english', abstract, " + tq.replace("%s", "?") + ", 'StartSel=[[, StopSel=]], MaxWords=24, MinWords=12, MaxFragments=1') from papers where id=? and abstract is not null", (arg, i)).fetchone()
        except pgdb.Error as e:
            db.rollback()
            if used == "word": return {"q": q, "fts": fq, "error": str(e), "total": 0, "papers": [], "mode": used}
            break
        if r: snip[i] = r[0]
    rows = {r[0]: r for r in db.execute("select id, arxiv_id, title, year, published, citations, fetch_tier from papers where id in (%s)" % ",".join(map(str, ids or [0])))}
    have, _ = library_state(root)
    out = []
    for i in ids[:limit]:
        _, a, t, y, pub, c, tier = rows[i]
        out.append({"id": i, "ax": a, "t": t, "y": first_year(a) or y or (int(pub[:4]) if pub and pub[:4].isdigit() else None), "c": c,
                    "tier": tier, "s": snip.get(i, ""), "h": have.get(a) or {}})
    return {"q": q, "fts": fq, "total": len(out), "papers": out, "mode": used}


# ---- server-side paged list (GET /api/papers?k=&w=&sort=&have=&ax=&n=): paged SQL; only the ~25k papers that have counts or links are held in memory ----
import heapq, threading, time as _time
_LC = {"key": None, "rows": None, "meta": None, "rank": None, "ctx": None, "nonres": None, "pages": {}, "lib": (0, None)}
_LL = threading.Lock()
_COLS = "id, arxiv_id, title, year, citations, fwci, cite_pct, hf_upvotes, fetch_tier, published"
# titles that can be a "model report" or "survey" (superset of REPORT / survey in kind(); kind() decides). Each term on its own so Postgres can use
# papers_title_trgm (substring terms) and papers_title_lower (prefix terms): one OR-ed regex scan of 1M titles takes 25 s.
_T_SUB = ["technical report", "tech report", "herd of models", "model card", ": (open|efficient)[^:]*(foundation|language) models", "survey", "review of"]
# (prefix terms use `~ ^x`: the shim turns LIKE into ILIKE, which cannot use papers_title_lower)
_T_PRE = ["gpt", "llama", "qwen", "gemma", "mistral", "mixtral", "phi", "olmo", "deepseek", "glm", "kimi", "falcon", "yi", "baichuan", "internlm", "minicpm", "smollm"]
_YEAR_SQL = ("coalesce(case when arxiv_id ~ '^[0-9]{2}(0[1-9]|1[0-2])\\.[0-9]{4,5}$' then 2000 + substr(arxiv_id,1,2)::int end, nullif(year,0), "
             "case when substr(published,1,4) ~ '^[0-9]+$' then substr(published,1,4)::int end)")


def _mk(r, ctx):
    pid, ax, t, y, c, fw, pct, up, tier, pub = r
    k = kind(pid in ctx["tech"] or bool(ctx["models"].get(pid)), bool(ax and ax.lower() in ctx["bench_ax"]), bool(ctx["dsets"].get(pid)), t or "")
    return {"id": pid, "ax": ax, "t": t, "y": first_year(ax) or y or (int(pub[:4]) if pub and pub[:4].isdigit() else None), "c": c, "fw": fw, "pct": pct,
            "up": up, "tier": tier, "b": ctx["builder"].get(pid, 0), "m": ctx["models"].get(pid, 0), "d": ctx["dsets"].get(pid, 0), "k": k, "by": ctx["yrs"].get(pid) or {}}


def _fetch(db, ctx, where, args=()):
    return [_mk(r, ctx) for r in db.execute(f"select {_COLS} from papers where {where} order by id", args)]


def _loaded(path, key):
    with _LL:
        if _LC["key"] == key and _LC["rows"] is not None: return
    db = _db(path)
    tech = {r[0] for r in db.execute("select distinct paper_id from model_papers where role='tech_report'")}
    builder = {}
    if tech:
        q = "select cited_id, count(distinct citing_id) from citations where cited_id is not null and citing_id in (%s) group by 1" % ",".join(map(str, tech))
        builder = dict(db.execute(q).fetchall())
    models = dict(db.execute("select paper_id, count(*) from model_papers where role in ('tech_report','introduces') group by 1").fetchall())
    dsets = dict(db.execute("select paper_id, count(*) from dataset_papers group by 1").fetchall())
    bench_ax = {r[0].lower() for r in db.execute("select arxiv_id from benchmark_info where arxiv_id is not null and arxiv_id<>''")}
    ctx = {"tech": tech, "builder": builder, "models": models, "dsets": dsets, "bench_ax": bench_ax, "yrs": _years(db)}
    ids = set(tech) | set(models) | set(dsets) | set(builder) | {r[0] for r in db.execute("select id from papers where citations is not null")}
    if bench_ax: ids |= {r[0] for r in db.execute("select id from papers where lower(arxiv_id) = any(?)", (sorted(bench_ax),))}
    for t in _T_SUB: ids |= {r[0] for r in db.execute("select id from papers where title ~* ?", (t,))}
    for t in _T_PRE: ids |= {r[0] for r in db.execute("select id from papers where lower(title) ~ ?", ("^" + t,))}
    rows = []
    ids = sorted(ids)
    for i in range(0, len(ids), 20000): rows += _fetch(db, ctx, "id = any(?)", (ids[i:i + 20000],))
    indexed, with_counts, linked = db.execute("select count(*), count(citations), count(*) filter (where fetch_tier='linked') from papers").fetchone()
    cnt = {}
    for p in rows: cnt[p["k"]] = cnt.get(p["k"], 0) + 1
    cnt["research"] = cnt.get("research", 0) + indexed - len(rows)   # everything not fetched is plain research
    with _LL:
        _LC.update(key=key, ctx=ctx, rows=rows, rank=[p for p in rows if p["c"] is not None or p["b"]], pages={},
                   nonres={p["id"] for p in rows if p["k"] != "research"},
                   meta={"tech_reports": len(tech), "with_counts": with_counts, "indexed": indexed, "kinds": cnt, "linked": linked})


def _by_ax(path, axs):
    """Newest paper row per lower-cased arXiv id (ids missing from the registry are skipped)."""
    axs = sorted({a.lower() for a in axs if a})
    if not axs: return {}
    db = _db(path); ctx = _LC["ctx"]; out = {}
    for i in range(0, len(axs), 20000):
        for r in db.execute(f"select {_COLS} from papers where lower(arxiv_id) = any(?) order by id", (axs[i:i + 20000],)): out[r[1].lower()] = _mk(r, ctx)
    return out


def learn_rows(path, root, key):
    """Rows open_api.learn can pick from: papers with counts or links, plus library papers (labelled ones count)."""
    _loaded(path, key); H = _have(root)
    known = {p["id"]: p for p in _LC["rows"]}
    for p in _by_ax(path, [a for a, h in H.items() if h.get("l")]).values(): known.setdefault(p["id"], p)
    return list(known.values())


def _new_page(path, k, n):
    """Top n of ALL papers for sort=new (year, then citations), optionally one kind, straight from SQL."""
    db = _db(path); ctx = _LC["ctx"]; nonres = _LC["nonres"]
    if k and k != "research":
        pool = [p for p in _LC["rows"] if p["k"] == k]
        return heapq.nlargest(n, pool, key=lambda p: (p["y"] or 0) * 1e7 + (p["c"] or 0))
    lim = n + len(nonres) if k == "research" else n
    q = f"select {_COLS} from papers order by coalesce({_YEAR_SQL},0)::bigint * 10000000 + coalesce(citations,0) desc, id limit {lim}"
    ps = [_mk(r, ctx) for r in db.execute(q)]
    if k == "research": ps = [p for p in ps if p["k"] == "research"]
    return ps[:n]


def _have(root):
    t, v = _LC["lib"]
    if v is None or _time.time() - t > 30: v = library_state(root)[0]; _LC["lib"] = (_time.time(), v)
    return v


def list_page(path, root, key, k="", w=24, sort="now", have="", ax="", n=100):
    """One ranked page of papers (same ranking as the old browser code) + funnel counts. Cached per (db key, params)."""
    _loaded(path, key)
    n = max(1, min(int(n or 100), 2000)); w = 12 if str(w) == "12" else 24
    pk = (k, w, sort, have, ax, n)
    with _LL:
        hit = _LC["pages"].get(pk)
        if hit and _time.time() - hit[0] < 60: return hit[1]
    H = _have(root); rows, meta = _LC["rows"], _LC["meta"]
    now = _time.localtime(); CY = now.tm_year
    FRAC = max(0.05, (_time.time() - _time.mktime((CY, 1, 1, 0, 0, 0, 0, 0, -1))) / (365.25 * 86400)); CM = FRAC * 12

    def win(p, a, b):
        s, by = 0.0, p["by"]
        for y in range(CY, CY - 5, -1):
            ln = CM if y == CY else 12; end = 0 if y == CY else CM + (CY - 1 - y) * 12; start = end + ln
            lo, hi = max(a, end), min(b, start)
            if hi > lo: s += (by.get(y) or by.get(str(y)) or 0) * (hi - lo) / ln
        return s
    def age(p): return max(3, (CY - p["y"]) * 12 + CM - 6) if p["y"] else None
    def growth(p):
        a, b = win(p, 12, 24), win(p, 0, 12)
        return b / a if a >= 20 else (9 if b >= 50 else 0)
    keys = {"now": lambda p: win(p, 0, w), "rising": lambda p: growth(p) if win(p, 0, 12) >= 30 else 0,
            "young": lambda p: ((p["c"] or 0) / age(p) if age(p) else 0) if p["y"] and p["y"] >= CY - 1 else 0,
            "builder": lambda p: p["b"] * 1e7 + (p["c"] or 0), "total": lambda p: p["c"] or 0,
            "fwci": lambda p: (p["fw"] or 0) if (p["c"] or 0) >= 20 else 0, "new": lambda p: (p["y"] or 0) * 1e7 + (p["c"] or 0)}
    kf = keys.get(sort, keys["now"])
    isax = bool(ax)
    big = False   # pool is every paper (total from the kind counts, rows from SQL)
    if isax: pool = list(_by_ax(path, [ax]).values())
    elif have in ("f", "p", "l"):
        byax = _by_ax(path, [a for a, h in H.items() if h.get(have)])
        pool = [byax[a.lower()] for a, h in H.items() if h.get(have) and a.lower() in byax]
    elif have == "linked": pool = _fetch(_db(path), _LC["ctx"], "fetch_tier='linked'")
    elif sort == "new": big = True
    else: pool = _LC["rank"]
    if not big and k: pool = [p for p in pool if p["k"] == k]
    if big: top = _new_page(path, k, n); total = meta["kinds"].get(k, 0) if k else meta["indexed"]
    else: top = heapq.nlargest(n, pool, key=kf) if not isax else pool; total = len(pool)
    out = []
    for p in top:
        r = {f: p[f] for f in ("id", "ax", "t", "y", "c", "fw", "tier", "b", "k", "by")}; r["h"] = H.get(p["ax"]) or {}; out.append(r)
    hc = {"linked": meta["linked"], "f": sum(1 for h in H.values() if h.get("f")), "p": sum(1 for h in H.values() if h.get("p")), "l": sum(1 for h in H.values() if h.get("l"))}
    res = json.dumps({"papers": out, "total": total, "tech_reports": meta["tech_reports"], "with_counts": meta["with_counts"], "indexed": meta["indexed"],
                      "kinds": meta["kinds"], "have": hc}, separators=(",", ":"))
    with _LL: _LC["pages"][pk] = (_time.time(), res)
    return res
