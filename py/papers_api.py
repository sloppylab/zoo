"""Papers for the catalogue (GET /api/papers, /api/paper?id=<arxiv>, /api/paper-pdf?id=<arxiv>). Read-only; the Rust serve must port it.
Signals per paper: total citations and per year (OpenAlex, `zoo paper counts`), FWCI, builder citations (cited by a model tech report
in the registry: model_papers.role = tech_report), models / datasets / benchmarks it belongs to, a derived kind."""
import os, re, sqlite3

ARXIV = re.compile(r"^(\d{4}\.\d{4,5}|[a-z\-]+(\.[A-Z]{2})?/\d{7})$")


def _db(path):
    return sqlite3.connect(f"file:{path}?mode=ro", uri=True)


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
