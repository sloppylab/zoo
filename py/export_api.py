"""Downloads for the catalogue (GET /api/export?t=<table>&fmt=csv|json, GET /api/bibtex?id=<arxiv>[,<arxiv>...]). Every row carries `source_url`
(where the value came from). Tables: models, datasets, benchmarks, results (one row per published number; ?bench= / ?model= narrow it), papers
(same query as /api/papers: k,w,sort,have,ax; at most 2000), ideas, idea-results (?slug= narrows). Read-only; the Rust serve must port it."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, io, json, re, unicodedata, pgdb

SQL = {
 "models": "select m.slug, m.name, m.series, m.size_label, m.release_date, m.params_total, m.params_active, m.context_length, m.is_moe, m.access_type, m.license_tag, m.license_kind, m.openness_class, m.openness_reason, m.repo_url, coalesce(m.model_card_url, (select e.url from external_ids e where e.model_id=m.id and e.url is not null limit 1), m.repo_url) source_url from models m order by m.slug",
 "datasets": "select id, name, hf_id, kind, domain, size_tokens, num_rows, languages, license_raw, downloads, data_from, data_to, url source_url from datasets order by id",
 "benchmarks": "select name, version, subset, category, default_metric, higher_is_better, random_baseline, score_ceiling, release_date, hf_dataset_id, url source_url from benchmarks order by name, version, subset",
 "results": "select m.slug model, b.name benchmark, r.subset, r.metric, r.value, r.stderr, r.harness, r.n_shot, r.reasoning_effort, r.eval_date, s.name source, r.source_kind, r.trust_tier, r.url source_url from eval_results r join models m on m.id=r.model_id join benchmarks b on b.id=r.benchmark_id left join sources s on s.id=r.source_id where r.dup_of is null and (?='' or b.name=?) and (?='' or m.slug=?) order by b.name, r.subset, r.value desc",
}
ICOLS = "uid paper idea idea_name source anchor comparison a_label b_label metric benchmark value_a value_b unit delta delta_rel higher_better direction scale params_b tokens_b setting quote section".split()


def _rows(db, sql, args=()):
    cur = db.execute(sql, args); cols = [d[0] for d in cur.description]
    return cols, [list(r) for r in cur.fetchall()]


def table(db, root, key, qs):
    """-> (columns, rows). qs: dict of single values."""
    g = lambda k, d="": (qs.get(k) or d)
    if key in SQL:
        a = (g("bench"), g("bench"), g("model"), g("model")) if key == "results" else ()
        return _rows(db, SQL[key], a)
    if key == "papers":
        import papers_api
        j = json.loads(papers_api.list_page(pgdb.DSN, root, qs.get("_key", (1,)), g("k"), g("w", "24"), g("sort", "now"), g("have"), g("ax"), "2000"))
        ids = [p["ax"] for p in j["papers"] if p.get("ax")]; meta = {}
        if ids:
            ph = ",".join("?" * len(ids))
            cur = db.execute("select p.arxiv_id, p.doi, p.venue, p.published, p.primary_category, (select string_agg(a.name, '; ' order by pa.pos) from paper_authors pa join authors a on a.id=pa.author_id where pa.paper_id=p.id) from papers p where p.arxiv_id in (%s)" % ph, ids)
            meta = {r[0]: r[1:] for r in cur.fetchall()}
        cols = "arxiv_id title year citations kind doi venue published primary_category authors source_url".split(); out = []
        for p in j["papers"]:
            m = meta.get(p.get("ax")) or (None,) * 5
            out.append([p.get("ax"), p.get("t"), p.get("y"), p.get("c"), p.get("k"), m[0], m[1], m[2], m[3], m[4], "https://arxiv.org/abs/" + p["ax"] if p.get("ax") else None])
        return cols, out
    if key == "ideas":
        import ideas_api
        j = ideas_api.list_page(root, pgdb.DSN, g("q"), g("status"), g("sort", "importance"), g("contested") == "1", g("basis"), "100000")
        cols = "slug name status basis mentions papers score parent definition source_url".split()
        def src(sl):  # the papers that mention the idea (most mentions first)
            d = ideas_api.detail(root, pgdb.DSN, sl) or {}
            return " ".join("https://arxiv.org/abs/" + p["id"] for p in (d.get("papers") or [])[:5])
        return cols, [[i["slug"], i["name"], i["status"], i.get("basis"), i.get("mentions"), i.get("np"), i.get("score"), i.get("parent"), i.get("def"), src(i["slug"])] for i in j["ideas"]]
    if key == "idea-results":
        import results_api
        slug = g("slug"); rs = results_api._rows(root, pgdb.DSN)
        rs = [r for r in rs if not slug or r["idea"] == slug]
        return ICOLS + ["gain_pct", "source_url"], [[r[c] for c in ICOLS] + [r.get("gain"), "https://arxiv.org/abs/%s" % r["paper"] if r["paper"] else None] for r in rs]
    raise KeyError(key)


def render(cols, rows, fmt):
    if fmt == "json": return json.dumps([dict(zip(cols, r)) for r in rows], ensure_ascii=False, separators=(",", ":")), "application/json"
    o = io.StringIO(); w = csv.writer(o); w.writerow(cols); w.writerows(["" if v is None else v for v in r] for r in rows)
    return o.getvalue(), "text/csv"


def export(root, db_path, key, fmt, qs):
    """-> (body, content_type, filename) or raises KeyError."""
    db = pgdb.connect("file:%s?mode=ro" % db_path, uri=True)
    cols, rows = table(db, root, key, qs)
    body, ct = render(cols, rows, "json" if fmt == "json" else "csv")
    return body, ct + "; charset=utf-8", "zoo-%s.%s" % (key, "json" if fmt == "json" else "csv")


def _tex(s): return re.sub(r"([&%$#_{}])", r"\\\1", s or "")


def _bib_key(authors, year, title):
    last = (authors[0].split()[-1] if authors else "anon"); w = (re.findall(r"[A-Za-z]{4,}", title or "") or ["paper"])[0]
    k = unicodedata.normalize("NFKD", last + str(year or "") + w).encode("ascii", "ignore").decode()
    return re.sub(r"[^A-Za-z0-9]", "", k).lower()


def bibtex(db_path, ids):
    """BibTeX for arXiv ids (metadata from the papers table: title, authors, year, DOI, venue, category)."""
    db = pgdb.connect("file:%s?mode=ro" % db_path, uri=True); out = []; seen = set()
    for ax in ids[:2000]:
        r = db.execute("select p.id, p.title, p.year, p.doi, p.venue, p.primary_category from papers p where p.arxiv_id=?", (ax,)).fetchone()
        if not r: continue
        au = [a[0] for a in db.execute("select a.name from paper_authors pa join authors a on a.id=pa.author_id where pa.paper_id=? order by pa.pos", (r[0],))]
        k = _bib_key(au, r[2], r[1]); n = k
        while n in seen: n += "a"
        seen.add(n)
        f = [("title", "{%s}" % _tex(r[1])), ("author", "{%s}" % " and ".join(_tex(a) for a in au)) if au else None, ("year", "{%s}" % r[2]) if r[2] else None,
             ("journal", "{%s}" % _tex(r[4])) if r[4] else None, ("doi", "{%s}" % r[3]) if r[3] else None, ("eprint", "{%s}" % ax), ("archivePrefix", "{arXiv}"),
             ("primaryClass", "{%s}" % r[5]) if r[5] else None, ("url", "{https://arxiv.org/abs/%s}" % ax)]
        out.append("@%s{%s,\n%s\n}\n" % ("article" if r[4] or r[3] else "misc", n, ",\n".join("  %s = %s" % x for x in f if x)))
    return "\n".join(out)
