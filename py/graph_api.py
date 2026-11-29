"""Idea graph for #/graph (GET /api/graph, /api/graph?slug=<idea>). Read-only; the Rust serve must port it.
Overview: the top ideas by importance with outcome counts, parent links, first-paper year and "co-used in a paper" edges.
Per idea: its papers with year, models, datasets and benchmarks tied to each paper (model_papers, dataset_papers, benchmark_info)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import re, pgdb, ideas_api

_AX = re.compile(r"^(\d{2})(\d{2})\.\d{4,5}$")


def _year(ax):
    m = _AX.match(ax or "")
    return 2000 + int(m.group(1)) if m and 1 <= int(m.group(2)) <= 12 else None


def overview(root, db_path, n=2000):
    d = ideas_api.build_index(root, db_path)
    A = d["ideas"][:max(1, min(int(n), 3000))]; keep = {o["slug"]: i for i, o in enumerate(A)}
    nodes = []
    for o in A:
        dr = o["dir"]; ys = [y for y in (_year(p["id"]) for p in o["papers"]) if y]
        nodes.append({"s": o["slug"], "n": o["name"], "sc": o["imp"]["score"], "d": [dr.get("positive", 0), dr.get("negative", 0), dr.get("mixed", 0), dr.get("neutral", 0)],
                      "p": o["parent"] if o["parent"] in keep else None, "np": len(o["papers"]), "y": min(ys) if ys else None, "def": (o["definition"] or "")[:160]})
    pair = {}
    for ax, os_ in d["byp"].items():
        ids = sorted(keep[o["slug"]] for o in os_ if o["slug"] in keep)
        if 2 <= len(ids) <= 25:
            for a in range(len(ids)):
                for b in range(a + 1, len(ids)): pair[(ids[a], ids[b])] = pair.get((ids[a], ids[b]), 0) + 1
    per, edges = {}, []
    for (a, b), w in sorted(pair.items(), key=lambda kv: -kv[1]):
        if per.get(a, 0) < 6 and per.get(b, 0) < 6:
            edges.append([a, b, w]); per[a] = per.get(a, 0) + 1; per[b] = per.get(b, 0) + 1
        if len(edges) >= 8000: break
    return {"nodes": nodes, "co": edges, "total": len(d["ideas"]), "max": max([0.01] + [x["sc"] for x in nodes])}


def neighbours(root, db_path, slug):
    d = ideas_api.build_index(root, db_path); o = d["by"].get(slug)
    if o is None: return None
    ids = [p["id"] for p in o["papers"]][:60]; out = []
    db = pgdb.connect(f"file:{db_path}?mode=ro", uri=True)
    for p in o["papers"][:60]:
        r = db.execute("select id, title, year, citations from papers where arxiv_id=?", (p["id"],)).fetchone()
        e = {"id": p["id"], "title": (r[1] if r else None) or p["title"] or p["id"], "year": (r[2] if r else None) or _year(p["id"]), "c": (r[3] if r else 0) or 0, "n": p["n"], "models": [], "datasets": [], "benches": []}
        if r:
            e["models"] = [{"slug": s, "name": nm, "rel": rel} for s, nm, rel in db.execute("select m.slug, m.name, m.release_date from model_papers mp join models m on m.id=mp.model_id where mp.paper_id=? order by m.slug", (r[0],))]
            e["datasets"] = [{"id": i, "name": nm} for i, nm in db.execute("select d.id, d.name from dataset_papers dp join datasets d on d.id=dp.dataset_id where dp.paper_id=?", (r[0],))]
            e["benches"] = [nm for (nm,) in db.execute("select b.name from benchmark_info bi join benchmarks b on b.id=bi.benchmark_id where lower(bi.arxiv_id)=lower(?)", (p["id"],))]
        out.append(e)
    return {"slug": slug, "name": o["name"], "papers": out, "npapers": len(o["papers"])}
