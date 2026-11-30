"""Metric values for the stage pages (#/stage/<id>, GET /api/stage?id=). Specs (name, definition, thresholds) live in py/pipeline_stages.py METRICS;
this file computes them: FUNCS[fn](ctx) -> dict(value, text?, n?, ci?, detail?, worst=[{label, link:[route,arg,params], note}], series=[[label, v]], todo?).
value None = "not measured yet" (todo says how to measure it). Cheap ones are computed live and cached by input mtimes (library, audit, evals);
the table-recall tar scan is persisted in reports/stage_cache.json by input_sha. No LLM calls. Read-only (Postgres via pgdb, obs via obs.connect())."""
import os, re, json, glob, time, math, tarfile, hashlib, statistics, collections
import pgdb

_mem = {}
HAS_LATEX = re.compile(r"\\begin\{(?:tabular\*?|tabularx|longtable|tabulary|tabu)\}")
DANGLING = re.compile(r"\b(?:in|see|and|from|of|to)\s+(?:and\s+)?[.,;)]|\b(?:Figure|Figures|Table|Tables|Section|Sections|Eq\.|Equation|Algorithm)\s*(?:[.,;)]|and\b)|\bFig\.?\s*[,;)]|\bFig\.\s*[.]|\b(?:Fig\.|Figure|Table|Section)\s+(?:Figure|Table|Section|Appendix)\s+\d")
STOP = {"for", "of", "and", "the", "in", "with", "based", "llm", "model", "models", "using", "via", "on", "to", "a"}


def wilson(k, n, z=1.96):
    if not n: return None
    p = k / n; d = 1 + z * z / n; c = p + z * z / (2 * n); h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return [round((c - h) / d, 3), round((c + h) / d, 3)]


def _mt(*paths):
    out = []
    for p in paths:
        for f in glob.glob(p): 
            try: out.append((f, os.stat(f).st_mtime_ns))
            except OSError: pass
    return tuple(sorted(out))


def cached(key, fn, ttl=0):
    c = _mem.get(key[0])
    if c and c[0] == key[1] and (not ttl or time.time() - c[2] < ttl): return c[1]
    v = fn(); _mem[key[0]] = (key[1], v, time.time()); return v


def _persist(root):
    return os.path.join(root, "reports", "stage_cache.json")


def _load_persist(root):
    try: return json.load(open(_persist(root)))
    except Exception: return {}


def _save_persist(root, d):
    try:
        os.makedirs(os.path.join(root, "reports"), exist_ok=True); json.dump(d, open(_persist(root) + ".tmp", "w")); os.replace(_persist(root) + ".tmp", _persist(root))
    except OSError: pass


TAB_ENV = r"(?:tabular\*?|tabularx|longtable\*?|tabulary|xltabular|supertabular|NiceTabular\*?|tabu|longtabu|tblr|longtblr|talltblr)"
TAB_TOK = re.compile(r"\\(begin|end)\{(" + TAB_ENV + r"|(?:figure|wrapfigure|sidewaysfigure|subfigure)\*?)\}")
INPUT = re.compile(r"\\(?:input|include|subfile)\s*(?:\{([^{}]*)\}|([^\s{}\\]+))")


def _tex_resolve(files, frm, arg):
    arg = arg.strip()
    while True:
        d = frm.rsplit("/", 1)[0] if "/" in frm else ""
        for base in ("", d):
            n = os.path.normpath(base + "/" + arg if base else arg).lstrip("./")
            for c in (n, n + ".tex"):
                if c in files: return c
        m = re.match(r"\\[A-Za-z]+\s*", arg)
        if not m: return None
        arg = arg[m.end():]


def tex_tables(path, main=None):
    """Number of outermost tabular-like environments (tabular, tabularx, longtable, tabu, tblr, ...) in the files reachable from the main .tex through
    input/include (all .tex when main is unknown or missing), comments stripped; None when unreadable."""
    try:
        files = {}
        with tarfile.open(path) as t:
            for m in t:
                if m.isfile() and m.name.endswith(".tex") and m.size < 8_000_000:
                    files[os.path.normpath(m.name).lstrip("./")] = re.sub(r"(?m)(?<!\\)%.*$", "", t.extractfile(m).read().decode("utf-8", "replace"))
        root = os.path.normpath(main).lstrip("./") if main else None
        if root in files:
            seen, todo = set(), [root]
            while todo:
                f = todo.pop()
                if f in seen: continue
                seen.add(f)
                for m in INPUT.finditer(files[f]):
                    k = _tex_resolve(files, f, m.group(1) or m.group(2))
                    if k: todo.append(k)
            use = [files[f] for f in seen]
        else: use = list(files.values())
        n = 0
        for txt in use:
            depth = fig = 0
            for m in TAB_TOK.finditer(txt):
                if "figure" in m.group(2): fig = max(0, fig + (1 if m.group(1) == "begin" else -1))  # tabulars in a figure lay out images
                elif m.group(1) == "begin":
                    if depth == 0 and not fig: n += 1
                    depth += 1
                else: depth = max(0, depth - 1)
        return n
    except Exception: return None


def library(root):
    """One pass over library/arxiv: per paper fetch flags, parse stats (from doc.json), label stats (from paragraphs.v3.json). Cached by file mtimes."""
    key = _mt(os.path.join(root, "library/arxiv/*/*/status.json"), os.path.join(root, "library/arxiv/*/*/parsed/doc.json"), os.path.join(root, "library/arxiv/*/*/extract/paragraphs.v3.json"))
    def build():
        P = _load_persist(root); tabs = P.setdefault("tables", {}); papers = {}
        for st in glob.glob(os.path.join(root, "library/arxiv/*/*/status.json")):
            d = os.path.dirname(st); ax = os.path.basename(d)
            try: s = json.load(open(st))
            except Exception: s = {}
            f = s.get("fetched") or {}; o = dict(ax=ax, src=bool(f.get("source.tar.gz")), pdf=bool(f.get("paper.pdf")), ver=(s.get("parsed") or {}).get("version"), sha=(s.get("parsed") or {}).get("input_sha"))
            doc = os.path.join(d, "parsed", "doc.json")
            if os.path.isfile(doc):
                try: D = json.load(open(doc)); ch = D.get("chunks") or []
                except Exception: D, ch = {}, []
                paras = [c for c in ch if c.get("kind") == "para"]
                o["parsed"] = dict(ver=D.get("version") or o["ver"], chunks=len(ch), tables=sum(c.get("kind") == "table" for c in ch), paras=len(paras),
                                   other=sum(c.get("role") == "other" for c in paras), dangling=sum(bool(DANGLING.search(c.get("text") or "")) for c in ch if c.get("kind") != "table"), mtime=os.path.getmtime(doc))
                if o["src"] and o["sha"]:
                    k = "t3:" + o["sha"]
                    if k not in tabs:
                        src = glob.glob(os.path.join(d, "v*", "source.tar.gz")); tabs[k] = tex_tables(src[-1], D.get("main_tex")) if src else None
                    o["parsed"]["tex_tables"] = tabs[k]
            v3 = os.path.join(d, "extract", "paragraphs.v3.json")
            if os.path.isfile(v3):
                try: L = json.load(open(v3))
                except Exception: L = {}
                use = sum(((u.get("opencode") or {}).get("list_cost") or 0) for u in L.get("usage") or [])
                chs = L.get("chunks") or []
                o["label"] = dict(stats=L.get("stats") or {}, usd=use, title=L.get("title"), mtime=os.path.getmtime(v3),
                    ideas=sorted({i["slug"] for c in chs for i in ((c.get("label") or {}).get("ideas") or []) if i.get("slug")}),
                    claims=[(k.get("about_slug"), k.get("direction"), k.get("basis")) for c in chs for k in ((c.get("label") or {}).get("claims") or [])])
            papers[ax] = o
        _save_persist(root, P); return papers
    return cached(("library", key), build)


def audit_rows(root):
    def build():
        P = {}
        for n in ("parse", "label", "link", "disagree", "gold", "parse_extra"):
            pass
        V = {}
        for line in open(os.path.join(root, "tests/audit/verdicts_sonnet.jsonl")):
            v = json.loads(line); V.setdefault(v["stage"], []).append(v)
        rep = open(os.path.join(root, "tests/audit/REPORT.md"), errors="replace").readline()
        m = re.search(r"(\d{4}-\d{2}-\d{2})", rep)
        return dict(V=V, date=m.group(1) if m else None)
    try: return cached(("audit", _mt(os.path.join(root, "tests/audit/*"))), build)
    except Exception: return dict(V={}, date=None)


def _frac(v, n, ci=True): return dict(value=v / n, n=n, ci=wilson(v, n) if ci else None) if n else dict(value=None)


def _paper_link(ax, note=None, read=False): return dict(label=ax, link=["read" if read else "paper", ax, {}], note=note)


def _db(ctx):
    if "db" not in ctx: ctx["db"] = pgdb.connect(autocommit=True, readonly=True)
    return ctx["db"]


def _q(ctx, sql, a=()):
    try: return _db(ctx).execute(sql, a).fetchall()
    except Exception: return []


def _evals(ctx, suite, metric, method=None):
    try:
        import obs
        c = ctx.setdefault("obs", obs.connect())
        r = c.execute("select ts, value, method from evals where suite=? and metric=? " + ("and method=? " if method else "") + "order by ts", (suite, metric) + ((method,) if method else ())).fetchall()
        return [(float(t), float(v)) for t, v, _ in r]
    except Exception: return []


def _from_eval(ctx, suite, metric, method=None):
    s = _evals(ctx, suite, metric, method)
    if not s: return dict(value=None, todo="no eval of %s %s recorded in obs; run its eval script" % (suite, metric))
    return dict(value=s[-1][1], series=[[time.strftime("%m-%d %H:%M", time.localtime(t)), v] for t, v in s[-12:]], detail="latest of %d recorded runs, %s" % (len(s), time.strftime("%Y-%m-%d", time.localtime(s[-1][0]))))


# ---------------- Sources
def src_fresh(ctx):
    import sources
    try: import obs; c = ctx.setdefault("obs", obs.connect())
    except Exception: return dict(value=None, todo="obs unavailable")
    rows = sources.status(c); bad = [r for r in rows if r["status"] not in ("fresh", "running")]
    return dict(value=sources.fresh_pct(rows), n=len(rows), detail="%d of %d sources fresh" % (len(rows) - len(bad), len(rows)),
                worst=[dict(label=r["id"], link=["pipeline", "", {"step": "import"}], note="%s, %s" % (r["status"], r["cadence"])) for r in bad[:12]])


# ---------------- Index
def idx_missing_abstract(ctx):
    r = _q(ctx, "select count(*), count(*) filter (where abstract is null or abstract='') from papers")[0]
    w = _q(ctx, "select arxiv_id, title from papers where (abstract is null or abstract='') and arxiv_id is not null order by published desc limit 8")
    return dict(value=r[1] / r[0], n=r[0], detail="%s of %s papers have no abstract" % ("{:,}".format(r[1]), "{:,}".format(r[0])), worst=[_paper_link(a, t[:70]) for a, t in w])


def idx_dupes(ctx):
    r = _q(ctx, "select count(arxiv_id), count(distinct arxiv_id), count(distinct split_part(arxiv_id,'v',1)) from papers")[0]
    t = _q(ctx, "select lower(title), count(*), min(arxiv_id) from papers where arxiv_id is not null group by 1 having count(*)>1 order by 2 desc limit 8")
    return dict(value=r[0] - r[1], n=r[0], detail="duplicate arXiv ids (unique constraint makes it 0 by design); %d titles are shared by 2+ rows (listed, may be v-variants)" % len(t),
                worst=[_paper_link(a, "%dx %s" % (n, s[:60])) for s, n, a in t])


def idx_fresh(ctx):
    r = _q(ctx, "select max(substr(published,1,10)) from papers")[0][0]
    try: lag = (time.time() - time.mktime(time.strptime(r, "%Y-%m-%d"))) / 86400
    except Exception: return dict(value=None, todo="no published dates")
    m = _q(ctx, "select substr(published,1,7) m, count(*) from papers where published >= to_char(now() - interval '8 months','YYYY-MM') group by 1 order by 1")
    return dict(value=lag, text="%.0f days" % lag, detail="newest paper %s; papers per month: %s" % (r, ", ".join("%s %s" % (a, "{:,}".format(b)) for a, b in m)), series=[[a, b] for a, b in m])


def idx_coverage(ctx):
    return dict(value=None, todo="Compare papers per month with the arXiv listing totals (https://arxiv.org/list/cs/YYMM shows 'total of N entries'; stat.ML via the Atom API with max_results=0 and totalResults). "
                "Needs a network fetch of ~60 pages once a week, stored as an eval series (obs.eval_record('index-coverage', 'cs', 'share', x)).")


# ---------------- Citations
def c_cov(ctx):
    r = _q(ctx, "select count(*), count(*) filter (where citations_at is not null) from papers where fetch_tier='linked'")[0]
    w = _q(ctx, "select arxiv_id, title from papers where fetch_tier='linked' and citations_at is null and arxiv_id is not null limit 8")
    o = _frac(r[1], r[0]); o.update(detail="papers we care about = fetch_tier 'linked' (tied to a model, dataset or benchmark); counted = has citations_at", worst=[_paper_link(a, t[:70]) for a, t in w]); return o


def c_label_cov(ctx):
    L = library(ctx["root"]); ids = [a for a, p in L.items() if "label" in p]
    r = {a: c for a, c in _q(ctx, "select arxiv_id, citations from papers where arxiv_id = any(?)", (ids,))} if ids else {}
    miss = [a for a in ids if r.get(a) is None]
    o = _frac(len(ids) - len(miss), len(ids)); o.update(detail="labelled papers with a citation count", worst=[_paper_link(a) for a in miss[:8]]); return o


def c_stale(ctx):
    r = _q(ctx, "select count(*), count(*) filter (where citations_at < to_char(now() - interval '30 days','YYYY-MM-DD')), percentile_cont(0.5) within group (order by (current_date - citations_at::date)) from papers where citations_at is not null and fetch_tier='linked'")[0]
    if not r[0]: return dict(value=None, todo="no citations_at yet")
    w = _q(ctx, "select arxiv_id, citations_at from papers where fetch_tier='linked' and citations_at is not null order by citations_at limit 8")
    return dict(value=r[1] / r[0], n=r[0], detail="share of linked papers whose count is older than 30 days; median age %.0f days" % (r[2] or 0), worst=[_paper_link(a, "counted " + d) for a, d in w])


def c_match(ctx):
    r = _q(ctx, "select count(*) filter (where citations_at is not null), count(*) filter (where citations_at is not null and citations is not null) from papers where arxiv_id is not null")[0]
    w = _q(ctx, "select arxiv_id, title from papers where citations_at is not null and citations is null and arxiv_id is not null limit 8")
    o = _frac(r[1], r[0]); o.update(detail="of papers we asked OpenAlex about, share that came back with a count (the rest: id not matched)", worst=[_paper_link(a, t[:70]) for a, t in w]); return o


# ---------------- Link
def l_arxiv(ctx):
    r = _q(ctx, "select count(*), count(*) filter (where arxiv_id is not null) from papers where fetch_tier='linked'")[0]
    return _frac(r[1], r[0])


# ---------------- Fetch
def f_success(ctx):
    """Of the linked papers a body fetch was tried for (library/ has a status.json with a fetched step), the share that got a source or PDF.
    Linked papers never reached by the fetch queue are pending (stage page shows them), not failures."""
    L = library(ctx["root"]); linked = {a for (a,) in _q(ctx, "select arxiv_id from papers where fetch_tier='linked' and arxiv_id is not null")}
    got = {a for a, p in L.items() if p["src"] or p["pdf"]}; tried = linked & set(L); miss = sorted(tried - got); o = _frac(len(tried & got), len(tried))
    o.update(detail="linked papers with a source or PDF in library/, of those already in library/ (%d of %d linked are not yet fetched: pending, not counted)" % (len(linked - set(L)), len(linked)),
             worst=[_paper_link(a, "in library/, no source or PDF (404 or not yet bulk-fetched)") for a in miss[:8]]); return o


def f_latex(ctx):
    L = library(ctx["root"]); got = [p for p in L.values() if p["src"] or p["pdf"]]; pdf = [p for p in got if not p["src"]]
    o = _frac(len(got) - len(pdf), len(got)); o.update(detail="%d of %d fetched papers are PDF-only (no LaTeX: cannot be parsed by the LaTeX parser)" % (len(pdf), len(got)), worst=[_paper_link(p["ax"], "PDF only") for p in pdf[:8]]); return o


def f_fail(ctx):
    try:
        import obs
        c = ctx.setdefault("obs", obs.connect())
        ok, err = c.execute("select count(*) filter (where status='ok'), count(*) filter (where status in ('error','killed')) from runs where step='fetch'").fetchone()
        rs = c.execute("select id, item, substr(error,1,60) from runs where step='fetch' and status in ('error','killed') order by started desc limit 200").fetchall()
    except Exception: return dict(value=None, todo="obs runs table unavailable")
    by = collections.Counter(e or "no message" for _, _, e in rs)
    return dict(value=err / (ok + err) if ok + err else None, n=ok + err, detail=("by reason: " + "; ".join("%s x%d" % kv for kv in by.most_common(6))) if by else "no failed fetch runs recorded. Papers never fetched leave no reason in status.json: record the reason (404, no source, withdrawn, rate limit) in obs runs error to get a breakdown",
                worst=[dict(label=str(i or r), link=["pipeline", "", {"step": "fetch", "status": "error", "open": str(r)}], note=e) for r, i, e in rs[:8]])


# ---------------- Parse
def _cur(L):
    vs = [p["parsed"]["ver"] for p in L.values() if p.get("parsed") and p["parsed"].get("ver")]
    return max(vs) if vs else None


def _byver(L, f):
    g = collections.defaultdict(list)
    for p in L.values():
        if p.get("parsed"):
            v = f(p["parsed"])
            if v is not None: g[p["parsed"]["ver"] or "?"].append(v)
    return [[k, sum(v) / len(v)] for k, v in sorted(g.items())]


def p_table_recall(ctx):
    L = library(ctx["root"]); cur = _cur(L); rows = [(p["ax"], p["parsed"]["tex_tables"], p["parsed"]["tables"], p["parsed"]["ver"]) for p in L.values() if p.get("parsed") and p["parsed"].get("tex_tables") is not None]
    def rec(rs): e = sum(r[1] for r in rs); return sum(min(r[1], r[2]) for r in rs) / e if e else None
    now = [r for r in rows if r[3] == cur]
    if not now: return dict(value=None, todo="no parsed paper of the current version has a readable source.tar.gz")
    ser = []
    for v in sorted({r[3] for r in rows}): ser.append([v or "?", rec([r for r in rows if r[3] == v])])
    worst = sorted(now, key=lambda r: r[2] - r[1])[:8]
    return dict(value=rec(now), n=sum(r[1] for r in now), series=[s for s in ser if s[1] is not None], detail="current parser %s: %d papers, %d tabular environments in source (outermost tabular-like environments in the .tex files reachable from the main file, comments stripped)" % (cur, len(now), sum(r[1] for r in now)),
                worst=[_paper_link(a, "%d table chunks for %d tabular envs" % (c, e)) for a, e, c, v in worst if c < e])


def p_dangling(ctx):
    L = library(ctx["root"]); cur = _cur(L); ps = [p for p in L.values() if p.get("parsed") and p["parsed"]["ver"] == cur]
    if not ps: return dict(value=None, todo="no parsed papers")
    v = sum(p["parsed"]["dangling"] for p in ps) / len(ps)
    return dict(value=v, n=len(ps), series=_byver(L, lambda s: s["dangling"]), detail="chunks per paper where a Figure/Table/Section reference was removed and left a hole (regex: 'in and.', 'Table .'); parser %s, %d papers" % (cur, len(ps)),
                worst=[_paper_link(p["ax"], "%d chunks" % p["parsed"]["dangling"], True) for p in sorted(ps, key=lambda p: -p["parsed"]["dangling"])[:8]])


def p_other(ctx):
    L = library(ctx["root"]); cur = _cur(L); ps = [p for p in L.values() if p.get("parsed") and p["parsed"]["ver"] == cur and p["parsed"]["paras"]]
    if not ps: return dict(value=None, todo="no parsed papers")
    v = sum(p["parsed"]["other"] for p in ps) / sum(p["parsed"]["paras"] for p in ps)
    return dict(value=v, n=sum(p["parsed"]["paras"] for p in ps), series=_byver(L, lambda s: s["other"] / s["paras"] if s["paras"] else None), detail="share of paragraphs whose section role fell back to 'other' (parser %s)" % cur,
                worst=[_paper_link(p["ax"], "%.0f%% other" % (100 * p["parsed"]["other"] / p["parsed"]["paras"]), True) for p in sorted(ps, key=lambda p: -p["parsed"]["other"] / p["parsed"]["paras"])[:8]])


def _audit_frac(ctx, stage, bad, extra_ok=None, note=""):
    A = audit_rows(ctx["root"]); V = A["V"].get(stage, [])
    if not V: return dict(value=None, todo="no audit verdicts for " + stage)
    w = [v for v in V if bad(v)]; o = _frac(len(V) - len(w), len(V))
    o.update(detail="%s; audit %s, %d items" % (note, A["date"], len(V)), audit=A["date"],
             worst=[dict(label=v["id"], link=["paper", v.get("paper", ""), {}] if v.get("paper") else None, note="%s: %s" % (v["error_type"], v.get("note", "")[:90])) for v in w[:8]])
    return o


def p_text(ctx): return _audit_frac(ctx, "parse", lambda v: v["verdict"] == "wrong" or (v["verdict"] == "partly" and not v["error_type"].startswith("role")), note="parse items (24 paragraphs + 6 tables) with no wrong or partly-wrong text/table, role errors excluded")
def p_role(ctx): return _audit_frac(ctx, "parse", lambda v: v["error_type"].startswith("role") or v["error_type"] in ("appendix_not_detected", "role_fallback_other"), note="parse items with the right section role")


def p_reparse(ctx):
    L = library(ctx["root"]); cur = _cur(L); ps = [p for p in L.values() if p.get("parsed")]; old = [p for p in ps if p["parsed"]["ver"] != cur]
    o = _frac(len(old), len(ps), False); o.update(detail="%d of %d parsed papers carry an older parser version than %s (re-run: zoo paper parse)" % (len(old), len(ps), cur), series=[[k, c] for k, c in sorted(collections.Counter(p["parsed"]["ver"] or "?" for p in ps).items())],
                                                  worst=[_paper_link(p["ax"], p["parsed"]["ver"]) for p in old[:8]]); return o


# ---------------- Load
def load_match(ctx):
    L = library(ctx["root"]); P = {a: p["parsed"]["chunks"] for a, p in L.items() if p.get("parsed")}
    if not P: return dict(value=None, todo="no parsed docs")
    db = {a: n for a, n in _q(ctx, "select p.arxiv_id, count(*) from paper_chunks c join papers p on p.id=c.paper_id where p.arxiv_id = any(?) group by 1", (list(P),))}
    bad = [(a, P[a], db.get(a, 0)) for a in P if db.get(a, 0) != P[a]]
    o = _frac(len(P) - len(bad), len(P), False); o.update(detail="papers whose chunk count in paper_chunks equals chunks in parsed/doc.json (%d papers)" % len(P), worst=[_paper_link(a, "doc.json %d, db %d" % (d, b)) for a, d, b in sorted(bad, key=lambda x: -abs(x[1] - x[2]))[:8]]); return o


# ---------------- Label
def lab_sum(ctx, num, den, name):
    L = library(ctx["root"]); ps = [p for p in L.values() if "label" in p and p["label"]["stats"].get(den)]
    if not ps: return dict(value=None, todo="no v3 labels")
    n = sum(p["label"]["stats"][den] for p in ps); k = sum(p["label"]["stats"].get(num, 0) for p in ps)
    o = _frac(k, n); o.update(detail="%s (%d labelled papers)" % (name, len(ps)), series=[[time.strftime("%m-%d", time.localtime(p["label"]["mtime"])), p["label"]["stats"].get(num, 0) / p["label"]["stats"][den]] for p in sorted(ps, key=lambda p: p["label"]["mtime"])][-20:],
                worst=[_paper_link(p["ax"], "%.0f%%" % (100 * p["label"]["stats"].get(num, 0) / p["label"]["stats"][den]), True) for p in sorted(ps, key=lambda p: p["label"]["stats"].get(num, 0) / p["label"]["stats"][den])[:8]]); return o


def lab_quotes(ctx): return lab_sum(ctx, "summary_quote_ok", "labelled", "chunk summary quotes found verbatim in the chunk")
def lab_aligned(ctx): return lab_sum(ctx, "aligned", "labelled", "chunk labels that belong to the right chunk")
def lab_kept(ctx): return lab_sum(ctx, "claims_kept", "claims_in", "claims the model wrote that survive the checks (quote verified, shape valid)")


CLAIM_ERR = {"method_as_finding", "hypothesis_as_finding", "definition_as_finding", "prompt_text_as_claim", "background_as_claim", "overclaim", "overgeneralised", "basis_overstated", "wrong_about", "wrong_direction_about", "wrong_vs", "vs_not_supported", "junk_chunk_labelled"}


def lab_claim_prec(ctx):
    o = _audit_frac(ctx, "label", lambda v: v["verdict"] != "ok" and v["error_type"] in CLAIM_ERR, note="label items with no claim defect (not-a-finding, wrong direction/target, overclaim, junk chunk)")
    if o.get("value") is not None: o["worst"] = [dict(w, link=["read", w["label"], {}]) if False else w for w in o["worst"]]
    return o


def lab_missed(ctx):
    A = audit_rows(ctx["root"]); V = A["V"].get("label", [])
    n = 8; k = sum(1 for v in V if "missed" in (v.get("error_type") or ""))
    if not V: return dict(value=None, todo="no audit")
    o = _frac(n - k, n); o.update(detail="8 long chunks with no claim in the label audit sample; recall of 'no claim missed'. Tiny n: read the CI", audit=A["date"]); return o


def lab_basis(ctx): return _audit_frac(ctx, "label", lambda v: v["verdict"] != "ok" and v["error_type"] in ("basis_overstated", "overclaim", "overgeneralised", "hypothesis_as_finding"), note="label items whose basis (measured / anecdote / claimed) matches the text")


def lab_cost(ctx):
    L = library(ctx["root"]); ps = [p for p in L.values() if "label" in p and p["label"]["usd"]]
    if not ps: return dict(value=None, todo="no usage recorded in paragraphs.v3.json")
    xs = sorted(p["label"]["usd"] for p in ps)
    return dict(value=statistics.median(xs), text="$%.3f" % statistics.median(xs), n=len(ps), detail="median list-price USD per paper over label + resolve calls (mean $%.3f, total $%.2f)" % (sum(xs) / len(xs), sum(xs)),
                worst=[_paper_link(p["ax"], "$%.3f" % p["label"]["usd"], True) for p in sorted(ps, key=lambda p: -p["label"]["usd"])[:8]])


def lab_chunks(ctx):
    L = library(ctx["root"]); ps = [p for p in L.values() if "label" in p and p["label"]["stats"].get("chunks")]
    if not ps: return dict(value=None, todo="no v3 labels")
    xs = [p["label"]["stats"]["chunks"] for p in ps]
    return dict(value=statistics.median(xs), text="%.0f" % statistics.median(xs), n=len(ps), detail="median chunks sent to the LLM per paper (min %d, max %d); drives cost" % (min(xs), max(xs)),
                worst=[_paper_link(p["ax"], "%d chunks" % p["label"]["stats"]["chunks"], True) for p in sorted(ps, key=lambda p: -p["label"]["stats"]["chunks"])[:8]])


# ---------------- Resolve
def _registry(root):
    try: return json.load(open(os.path.join(root, "scripts/pilot/ideas_registry.json")))
    except Exception: return []


def _tok(slug): return {t[:-1] if len(t) > 3 and t.endswith("s") else t for t in slug.split("-") if t not in STOP}


def _clusters(slugs):
    T = {s: _tok(s) for s in slugs}; par = {s: s for s in slugs}
    def f(x):
        while par[x] != x: par[x] = par[par[x]]; x = par[x]
        return x
    L = list(slugs)
    for i, a in enumerate(L):
        for b in L[i + 1:]:
            ta, tb = T[a], T[b]; j = len(ta & tb) / len(ta | tb) if ta | tb else 0
            if j >= 0.5 and len(ta & tb) >= 2: par[f(a)] = f(b)
    g = collections.defaultdict(list)
    for s in L: g[f(s)].append(s)
    return [c for c in g.values() if len(c) > 1]


def r_per_paper(ctx):
    L = library(ctx["root"]); ps = [p for p in L.values() if "label" in p and p["label"]["ideas"]]
    if not ps: return dict(value=None, todo="no v3 labels")
    xs = [len(p["label"]["ideas"]) for p in ps]
    return dict(value=statistics.median(xs), text="%.0f" % statistics.median(xs), n=len(ps), detail="median distinct concepts per paper (min %d, max %d). A paper states ~10-40 ideas; far more means one idea is split into variants" % (min(xs), max(xs)),
                worst=[_paper_link(p["ax"], "%d concepts" % len(p["label"]["ideas"]), True) for p in sorted(ps, key=lambda p: -len(p["label"]["ideas"]))[:8]])


def r_single(ctx):
    L = library(ctx["root"]); c = collections.Counter(s for p in L.values() if "label" in p for s in p["label"]["ideas"])
    if not c: return dict(value=None, todo="no v3 labels")
    one = [s for s, n in c.items() if n == 1]
    return dict(value=len(one) / len(c), n=len(c), detail="%d of %d concepts occur in one paper only (of %d labelled papers; falls as more papers are labelled, so compare at equal paper count)" % (len(one), len(c), sum("label" in p for p in L.values())),
                worst=[dict(label=s, link=["idea", s, {}]) for s in one[:8]])


def r_cross(ctx):
    o = r_single(ctx)
    if o.get("value") is None: return o
    n = o["n"]; k = round((1 - o["value"]) * n); return dict(value=k / n, n=n, ci=wilson(k, n), detail="share of concepts that occur in 2+ labelled papers (that is where the cross-paper graph comes from)",
                                                              worst=[dict(label=s, link=["idea", s, {}]) for s, _ in collections.Counter({s: c for s, c in collections.Counter(s for p in library(ctx["root"]).values() if "label" in p for s in p["label"]["ideas"]).items() if c == 1}).most_common(0)])


def r_cross_rolled(ctx):
    """Cross-paper share in the rolled-up view: a paper that has a narrower concept also counts for every broader concept above it (taxonomy categories excluded)."""
    L = library(ctx["root"]); RG = {i["slug"]: i for i in _registry(ctx["root"])}; P = collections.defaultdict(set)
    for ax, p in L.items():
        if "label" not in p: continue
        for s in p["label"]["ideas"]:
            x, seen = s, set()
            while x in RG and x not in seen and RG[x].get("status") != "category": seen.add(x); P[x].add(ax); x = RG[x].get("parent")
    if not P: return dict(value=None, todo="no v3 labels")
    k = sum(1 for v in P.values() if len(v) >= 2)
    return dict(value=k / len(P), n=len(P), ci=wilson(k, len(P)), detail="share of concepts in 2+ papers when a broader concept also counts the papers of its narrower concepts (own-view number is the metric above)")


def r_neardup(ctx):
    L = library(ctx["root"]); tot = inc = 0; rows = []
    for p in L.values():
        if "label" not in p: continue
        cl = _clusters(p["label"]["ideas"]); n = len(p["label"]["ideas"]); k = sum(len(c) for c in cl); tot += n; inc += k
        if cl: rows.append((max(len(c) for c in cl), p["ax"], max(cl, key=len)))
    if not tot: return dict(value=None, todo="no v3 labels")
    rows.sort(reverse=True)
    return dict(value=inc / tot, n=tot, detail="share of a paper's concepts that sit in a lexical near-duplicate cluster (slug token Jaccard >= 0.5, >= 2 shared tokens) within the same paper; proxy for one idea split into variants",
                worst=[_paper_link(a, "%d variants: %s" % (m, ", ".join(c[:3])), True) for m, a, c in rows[:8]])


def r_depth(ctx):
    R = {i["slug"]: i.get("parent") for i in _registry(ctx["root"])}
    if not R: return dict(value=None, todo="no registry")
    def d(s):
        n = 0; seen = set()
        while R.get(s) and s not in seen: seen.add(s); s = R[s]; n += 1
        return n
    ds = {s: d(s) for s in R}; deep = sorted(ds, key=lambda s: -ds[s])[:8]
    return dict(value=max(ds.values()), text=str(max(ds.values())), n=len(R), detail="longest parent chain in the registry (%d concepts, %d have a parent, mean depth of those %.1f)" % (len(R), sum(1 for s in R if R[s]), statistics.mean([x for x in ds.values() if x]) if any(ds.values()) else 0),
                worst=[dict(label="%s (depth %d)" % (s, ds[s]), link=["idea", s, {}]) for s in deep])


KNOWN = [("2611.20218", "2412.14161", "simulated colleagues / digital employees", ("colleague", "employee", "coworker"))]


def r_known(ctx):
    L = library(ctx["root"]); RG = _registry(ctx["root"]); R = {i["slug"]: i.get("parent") for i in RG}; RN = {i["slug"]: i["name"].lower() for i in RG}
    def anc(s):
        o = {s}
        while R.get(s) and R[s] not in o: s = R[s]; o.add(s)
        return o
    ok = 0; w = []
    for a, b, what, kw in KNOWN:
        if a not in L or b not in L or "label" not in L[a] or "label" not in L[b]: w.append(dict(label="%s + %s" % (a, b), note="not labelled yet")); continue
        A, B = set(L[a]["label"]["ideas"]), set(L[b]["label"]["ideas"]); sh = {x for x in A & B if any(k in x for k in kw)}
        if not sh:   # no shared concept: a shared general category (taxonomy parent) named after the topic counts
            shc = {x for x in (set().union(*[anc(s) for s in A]) & set().union(*[anc(s) for s in B])) if any(k in (RN.get(x) or x) for k in kw)}
            if shc: sh = shc
        if sh: ok += 1; w.append(dict(label="%s + %s share %s" % (a, b, sorted(sh)[0]), link=["idea", sorted(sh)[0], {}]))
        else:
            aa = set().union(*[anc(s) for s in A]) & set().union(*[anc(s) for s in B]); near = sorted(s for s in A for _ in [0] if any(t in s for t in ("colleague", "employee")))[:2] + sorted(s for s in B if any(t in s for t in ("colleague", "employee")))[:2]
            w.append(dict(label="%s %s: no shared concept (%s)" % (a, b, what), link=["read", a, {}], note="only a shared ancestor: %s" % sorted(aa)[:2] if aa else "separate variants: " + ", ".join(near)))
    return dict(value=ok / len(KNOWN), n=len(KNOWN), text="%d / %d" % (ok, len(KNOWN)), detail="known pairs of papers that must share a concept; add pairs to KNOWN in py/stage_metrics.py", worst=w)


# ---------------- Search embeddings
def s_recall(ctx): return _from_eval(ctx, "search-gold", "recall@10", "hybrid")
def s_mrr(ctx): return _from_eval(ctx, "search-gold", "mrr", "hybrid")


def s_cov(ctx):
    d = os.path.join(ctx["root"], "data", "search_index"); done = 0
    for f in glob.glob(os.path.join(d, "ids.[0-8]*.npy")): done += (os.path.getsize(f) - 128) // 8
    try: tot = int(open(os.path.join(d, "priority_count.txt")).read().strip())
    except Exception: return dict(value=None, todo="no priority_count.txt")
    return dict(value=done / tot, n=tot, detail="%s of %s priority papers (CS / stat.ML) have a vector" % ("{:,}".format(done), "{:,}".format(tot)))


def s_endtask(ctx):
    ax = "2611.20218"; q = "Digital workers"
    return _load_persist(ctx["root"]).get("endtask") or dict(value=None, todo="Run .venv/bin/python -I scripts/stage_probe.py (loads the e5 worker, ~10 s): stores the rank of %s for '%s' and the query latency. Not run on page load because it spawns the search model." % (ax, q))


def s_latency(ctx):
    r = s_endtask(ctx)
    return dict(value=r.get("latency"), text="%.0f ms" % (r["latency"] * 1000) if r.get("latency") else None, todo="Measured by the same probe as the end-task rank (scripts/stage_probe.py)" if r.get("latency") is None else None, detail="one semantic query over the index, warm worker")


# ---------------- Idea embeddings
def _vecs(root):
    import numpy as np, hashlib
    z = np.load(os.path.join(root, "scripts/pilot/emb_cache.npz"), allow_pickle=True); return dict(zip(z["k"].tolist(), z["v"]))


def ie_contrast(ctx):
    try: import numpy as np, random
    except Exception: return dict(value=None, todo="numpy not available in this server; run with .venv/bin/python")
    try: E = _vecs(ctx["root"])
    except Exception: return dict(value=None, todo="scripts/pilot/emb_cache.npz missing")
    R = _registry(ctx["root"]); V = {}; 
    for i in R:
        k = hashlib.sha1(("query: " + i["name"] + (": " + i["definition"] if i.get("definition") else "")).encode()).hexdigest()
        if k in E: V[i["slug"]] = E[k]
    if len(V) < 50: return dict(value=None, todo="fewer than 50 registry concepts have a cached vector")
    rnd = random.Random(7); S = list(V); rs = [float(V[a] @ V[b]) for a, b in (rnd.sample(S, 2) for _ in range(3000))]
    par = [float(V[i["slug"]] @ V[i["parent"]]) for i in R if i.get("parent") and i["slug"] in V and i["parent"] in V]
    rm = statistics.mean(rs)
    return dict(value=rm, text="%.2f" % rm, n=len(rs), detail="mean cosine of random concept pairs (%d cached vectors); parent-child pairs %.2f (n=%d), gap %.2f. e5 vectors are crowded in [0.7, 1]: a shortlist threshold must sit in the gap" % (len(V), statistics.mean(par) if par else 0, len(par), (statistics.mean(par) - rm) if par else 0),
                series=[["random", rm], ["parent-child", statistics.mean(par) if par else 0]])


def ie_shortlist(ctx):
    return dict(value=None, todo="Add to scripts/pilot/eval_linking.py: for each gold 'same' pair, rank of the partner among the concept's e5 neighbours; record obs.eval_record('linking-gold','e5-shortlist','recall@k', x) for k=5,10,20 (it embeds locally, no LLM).")


def r_shortlist(ctx): return ie_shortlist(ctx)


def r_judge(ctx, which):
    return dict(value=None, todo="eval_linking.py computes judge %s on gold pairs with the cached judge outputs (tests/ideas/judge_cache.json) but only the registry-merge result is recorded; record obs.eval_record('linking-gold','judge','same-%s', x) there." % (which, which))


def r_merge(ctx, which): return _from_eval(ctx, "linking-gold", "same-" + which, "registry-merge")


def r_link_audit(ctx): return _audit_frac(ctx, "link", lambda v: v["verdict"] == "wrong", note="merged and near-not-merged pairs the audit judged correct (one or two silly cases do not hide: 'partly' counts as right here)")


# ---------------- Quality
def q_disagree(ctx):
    o = _audit_frac(ctx, "disagree", lambda v: v["verdict"] == "wrong" and v.get("id", "").startswith("dis-flag"), note="pairs flagged as disagreement that are real disagreements (the 10 random pairs are excluded)")
    V = audit_rows(ctx["root"])["V"].get("disagree", []); fl = [v for v in V if v["id"].startswith("dis-flag")]
    if fl: k = sum(v["verdict"] == "ok" for v in fl); o.update(_frac(k, len(fl)))
    return o


def q_both(ctx):
    L = library(ctx["root"]); S = collections.defaultdict(lambda: collections.defaultdict(set))
    for p in L.values():
        for s, d, b in (p.get("label") or {}).get("claims", []):
            if s and d: S[s][p["ax"]].add(d)
    multi = {s: m for s, m in S.items() if len(m) >= 2}
    if not multi: return dict(value=None, todo="no concept has claims from 2+ papers")
    both = [s for s, m in multi.items() if {"positive", "negative"} <= set().union(*m.values())]
    return dict(value=len(both) / len(multi), n=len(multi), detail="of %d concepts with claims in 2+ papers, share with both a positive and a negative claim (the contested ones, the interesting ones)" % len(multi), worst=[dict(label=s, link=["idea", s, {}]) for s in both[:8]])


def q_fresh(ctx):
    A = audit_rows(ctx["root"])
    if not A["date"]: return dict(value=None, todo="no audit report")
    age = (time.time() - time.mktime(time.strptime(A["date"], "%Y-%m-%d"))) / 86400
    return dict(value=age, text="%.0f days" % age, detail="age of tests/audit/REPORT.md (%s). Re-audit after every parser, prompt or judge change" % A["date"])


# ---------------- Extract facts
def _haiku_files(root):
    out = []
    for f in glob.glob(os.path.join(root, "library", "arxiv", "*", "*", "extract", "*.haiku.*.json")):
        try: out.append(json.load(open(f)))
        except Exception: pass
    return out


def ex_precision(ctx):
    try: a = json.load(open(os.path.join(ctx["root"], "tests", "audit", "extract_audit.json")))
    except Exception: return dict(value=None, todo="Run scripts/extract_audit_sample.py 40 <seed>, read each item, write tests/audit/extract_audit.json")
    o = _frac(a["correct"], a["n"]); o.update(detail="seed %s, %d values from %d pilot papers; strata: %s" % (a["seed"], a["n"], len(a["pilot_papers"]), "; ".join("%s %d/%d" % (k, v["correct"], v["n"]) for k, v in a["strata"].items())),
                                              worst=[dict(label="item %s" % w["item"], note=w["why"]) for w in a.get("wrong", [])]); return o


def ex_verified(ctx):
    F = [j for j in _haiku_files(ctx["root"]) if j.get("stats")]; n = sum(j["stats"]["items"] for j in F); k = sum(j["stats"]["verified"] for j in F)
    o = _frac(k, n); o.update(detail="%d extract files, %d items" % (len(F), n)); return o


def ex_values_per_paper(ctx):
    P = collections.defaultdict(int)
    for j in _haiku_files(ctx["root"]):
        if j.get("complete"): P[j["paper"]] += j["stats"]["verified"]
    if not P: return dict(value=None, todo="no Haiku extraction yet")
    v = sorted(P.values()); return dict(value=statistics.median(v), n=len(v), detail="median of %d papers; max %d, total %d" % (len(v), v[-1], sum(v)))


def ex_loaded(ctx):
    ver = sum((j["stats"]["verified"]) for j in _haiku_files(ctx["root"]) if j.get("pass") == "evals" and j.get("complete"))
    r = _q(ctx, "select count(*) from eval_results e join sources s on s.id=e.source_id where s.name='paper'")[0][0]
    return _frac(r, ver) if ver else dict(value=None, todo="no eval results extracted yet")


_GAIN = {"ex_gain_train": ("select count(distinct model_id) from model_datasets where role in ('pretrain','midtrain','sft','rl','preference','anneal')", "train_data_models"),
         "ex_gain_cutoff": ("select count(distinct entity_id) from field_provenance where entity='models' and field='knowledge_cutoff'", "cutoff_any_src"),
         "ex_gain_evals": ("select count(distinct model_id) from eval_results", "eval_models"),
         "ex_gain_arch": ("select count(distinct entity_id) from field_provenance where entity='model_params' and field in ('hidden_size','num_layers','num_hidden_layers')", "arch_spec_models"),
         "ex_gain_comp": ("select count(distinct parent_id) from dataset_components", "datasets_with_components")}


def _gain(ctx, fn):
    sql, key = _GAIN[fn]
    try: before = json.load(open(os.path.join(ctx["root"], "tests", "audit", "extract_coverage_before.json")))["values"]
    except Exception: return dict(value=None, todo="tests/audit/extract_coverage_before.json missing")
    now = _q(ctx, sql)[0][0]; tot = before.get("datasets_total") if fn == "ex_gain_comp" else before.get("models", 410)
    return dict(value=now / tot if tot else None, n=tot, detail="%d now vs %d before the stage (+%d)" % (now, before[key], now - before[key]) + (" of %d datasets" % tot if fn == "ex_gain_comp" else " of %d models" % tot))

for _k in _GAIN: globals()[_k] = (lambda k: (lambda ctx: _gain(ctx, k)))(_k)


FUNCS = {k[0]: k[1] for k in []}
for _n, _f in list(globals().items()):
    if callable(_f) and not _n.startswith("_") and _n not in ("wilson", "cached", "build", "compute"): FUNCS[_n] = _f
FUNCS["r_judge_precision"] = lambda ctx: r_judge(ctx, "precision")
FUNCS["r_judge_recall"] = lambda ctx: r_judge(ctx, "recall")
FUNCS["r_merge_precision"] = lambda ctx: r_merge(ctx, "precision")
FUNCS["r_merge_recall"] = lambda ctx: r_merge(ctx, "recall")


def status_of(spec, v):
    if v is None: return "none"
    g, a = spec.get("green"), spec.get("amber")
    if g is None: return "info"
    if spec.get("dir", "up") == "up": return "green" if v >= g else "amber" if v >= a else "red"
    return "green" if v <= g else "amber" if v <= a else "red"


def compute(root, stage):
    """stage: STAGES entry merged with its METRICS (pipeline_stages.METRICS[id]). Returns the JSON for the stage page."""
    import pipeline_stages as ps
    ctx = {"root": root}; out = []
    for m in ps.METRICS.get(stage, []):
        fn = FUNCS.get(m["fn"])
        try: r = fn(ctx) if fn else dict(value=None, todo="no function " + m["fn"])
        except Exception as e: r = dict(value=None, todo="computation failed: %s: %s" % (type(e).__name__, e))
        o = dict(m); o.update(r); o["status"] = status_of(m, r.get("value")); out.append(o)
    A = audit_rows(root); au = ps.STAGES_BY_ID.get(stage, {}).get("audit")
    n = {"Parse": "parse", "Label": "label", "Link": "link"}.get(au)
    aud = None
    if n and A["V"].get(n):
        V = A["V"][n]; w = sum(v["verdict"] == "wrong" for v in V); p = sum(v["verdict"] in ("wrong", "partly") for v in V)
        aud = dict(date=A["date"], n=len(V), wrong=w, wrong_ci=wilson(w, len(V)), partly=p, partly_ci=wilson(p, len(V)))
    return dict(id=stage, metrics=out, audit=aud, now=time.time())
