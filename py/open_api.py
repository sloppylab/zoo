"""Big-picture views over ideas, papers and benchmarks. GET /api/open (#/open, open questions) and GET /api/learn (#/learn, reading path);
POST /api/paper-read writes seeds/paper_read.csv. Read-only on the DB; the Rust serve must port it."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, json, math, re, time, threading, pgdb, ideas_api, papers_api, export_catalog

ADOPT_MIN = 5      # models whose tech report cites the idea's papers: "adopted"
_C = {}; _L = threading.Lock()


def _db(path): return pgdb.connect(f"file:{path}?mode=ro", uri=True)


def adoption(db, ideas):
    """{idea slug: set(model slug)}: models whose tech report (model_papers.role='tech_report') cites a paper of the idea. A proxy, shown as such."""
    ax = sorted({p["id"] for o in ideas for p in o["papers"] if re.match(r"^\d{4}\.\d{4,5}$", p["id"] or "")}); by = {}
    for k in range(0, len(ax), 500):
        ch = ax[k:k + 500]
        for a, s in db.execute("select distinct p.arxiv_id, m.slug from citations c join papers p on p.id=c.cited_id join model_papers mp on mp.paper_id=c.citing_id and mp.role='tech_report' "
                               "join models m on m.id=mp.model_id where p.arxiv_id in (%s)" % ",".join("?" * len(ch)), ch): by.setdefault(a, set()).add(s)
    return {o["slug"]: set().union(*[by.get(p["id"], set()) for p in o["papers"]]) if o["papers"] else set() for o in ideas}


def open_questions(root, path):
    d = ideas_api.build_index(root, path); A = d["ideas"]; db = _db(path)
    ad = adoption(db, A); names = {o["slug"]: o["name"] for o in A}
    def card(o):
        m = o["imp"]; return {"slug": o["slug"], "name": o["name"], "models": len(ad[o["slug"]]), "ex": sorted(ad[o["slug"]])[:6], "meas": m["measured"], "asrt": m["asserted"], "cited": m["cited"],
                              "pf": m["papers_for"], "pa": m["papers_against"], "np": len(o["papers"]), "dir": o["dir"], "def": (o["definition"] or "")[:160]}
    pts = [card(o) for o in A if ad[o["slug"]] or o["claims"]]
    for p in pts: p["ev"] = p["meas"] + 0.4 * p["asrt"]
    mixed, noproof, unused = [], [], []
    for o, p in zip([o for o in A if ad[o["slug"]] or o["claims"]], pts):
        if o["contested"]:
            c = o["contested"][0]; p["why"] = "papers disagree" + (" vs " + names.get(c.get("vs"), c.get("vs") or "") if isinstance(c, dict) and c.get("vs") else ""); mixed.append(p)
        elif p["pf"] >= 2 and p["pa"] >= 2: p["why"] = "%d papers for, %d against" % (p["pf"], p["pa"]); mixed.append(p)
        if p["models"] >= ADOPT_MIN and p["meas"] <= 1: p["why"] = "%d models cite it, %d measured claim%s" % (p["models"], p["meas"], "" if p["meas"] == 1 else "s"); noproof.append(p)
        if p["models"] <= 1 and p["meas"] >= 3 and p["pf"] > p["pa"]: p["why"] = "%d measured claims for it, %d model%s" % (p["meas"], p["models"], "" if p["models"] == 1 else "s"); unused.append(p)
    noproof.sort(key=lambda p: (p["meas"], -p["models"])); unused.sort(key=lambda p: (-p["meas"], p["models"])); mixed.sort(key=lambda p: -(p["pf"] + p["pa"] + p["meas"]))
    # popular pairs never compared: both adopted by >= 4 of the same models, no claim of one names the other
    pop = sorted([p for p in pts if p["models"] >= ADOPT_MIN], key=lambda p: -p["models"])[:60]; by = {o["slug"]: o for o in A}; pairs = []
    for i, a in enumerate(pop):
        for b in pop[i + 1:]:
            if by[a["slug"]]["parent"] in (b["slug"],) or by[b["slug"]]["parent"] in (a["slug"],): continue
            both = ad[a["slug"]] & ad[b["slug"]]
            if len(both) < 4: continue
            if any(c.get("vs") == b["slug"] for c in by[a["slug"]]["claims"]) or any(c.get("vs") == a["slug"] for c in by[b["slug"]]["claims"]): continue
            pairs.append({"a": a["slug"], "an": a["name"], "b": b["slug"], "bn": b["name"], "both": len(both), "ex": sorted(both)[:5], "why": "%d models cite both; no claim compares them" % len(both)})
    pairs.sort(key=lambda x: -x["both"])
    dv = export_catalog.build_div(path); bench = [dict(b, why="%d models, %.0f points between sources (median)" % (b["n"], b["med"])) for b in sorted([b for b in dv["bench"] if b["n"] >= 3], key=lambda b: -b["med"])[:15]]
    return {"points": pts, "adopt_min": ADOPT_MIN, "mixed": mixed[:15], "noproof": noproof[:15], "unused": unused[:15], "pairs": pairs[:15], "bench": bench,
            "counts": {"ideas": len(A), "plotted": len(pts), "mixed": len(mixed), "noproof": len(noproof), "unused": len(unused), "pairs": len(pairs), "bench": len(dv["bench"])}}


def open_cached(root, path, key):
    k = (key, ideas_api._key(root, path))
    with _L:
        if _C.get("ok") == k: return _C["v"]
    v = json.dumps(open_questions(root, path), separators=(",", ":"))
    with _L: _C.update(ok=k, v=v)
    return v


# ---- learning path ----
def read_file(root): return os.path.join(root, "seeds", "paper_read.csv")


def read_set(root):
    try:
        with open(read_file(root), newline="", encoding="utf-8") as fh: return {r["arxiv_id"]: r.get("read_at", "") for r in csv.DictReader(fh)}
    except OSError: return {}


def set_read(root, ax, read=True):
    if not ax or not papers_api.ARXIV.match(ax): return False, "bad arxiv id"
    cur = read_set(root)
    if read: cur[ax] = time.strftime("%Y-%m-%d")
    else: cur.pop(ax, None)
    with open(read_file(root), "w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh); w.writerow(["arxiv_id", "read_at"])
        for a in sorted(cur): w.writerow([a, cur[a]])
    return True, None


def _sentences(t, k=2):
    t = " ".join((t or "").split()); s = re.split(r"(?<=[.!?])\s+", t); return " ".join(s[:k])


def learn(root, path, key, n=25):
    papers_api.list_page(path, root, key); rows = papers_api._LC["rows"]; H = papers_api._have(root); CY = time.localtime().tm_year
    c24 = lambda p: ((p["by"].get(CY) or p["by"].get(str(CY)) or 0) + (p["by"].get(CY - 1) or p["by"].get(str(CY - 1)) or 0))
    cand = {p["id"]: p for p in rows if p["ax"] and p["k"] != "benchmark" and ((H.get(p["ax"]) or {}).get("l") or p["b"] >= 5 or c24(p) >= 800)}
    done = read_set(root); db = _db(path); ids = sorted(cand)
    refs = {i: [] for i in ids}
    for k in range(0, len(ids), 500):
        ch = ids[k:k + 500]
        for a, b in db.execute("select distinct citing_id, cited_id from citations where citing_id in (%s) and cited_id in (%s)" % (",".join(map(str, ch)), ",".join(map(str, ids)))): refs[a].append(b)
    unread = {i for i in ids if cand[i]["ax"] not in done}
    lab = lambda i: bool((H.get(cand[i]["ax"]) or {}).get("l"))
    sig = lambda i: cand[i]["b"] * 1000 + c24(cand[i])
    order, seen = [], set()
    def visit(i, depth=0):
        if i in seen: return
        seen.add(i)
        for r in sorted(refs[i], key=lambda r: -sig(r)):
            if r in unread and depth < 6: visit(r, depth + 1)
        order.append(i)
    for i in sorted(unread, key=lambda i: (not lab(i), -sig(i))):
        visit(i)
        if len(order) >= n * 3: break
    out = []
    for i in order[:n]:
        p = cand[i]; ax = p["ax"]; pi = ideas_api.paper_ideas(root, path, ax); r = db.execute("select abstract, hf_summary from papers where id=?", (i,)).fetchone() or ("", "")
        ideas = [{"slug": x["slug"], "name": x["name"], "claims": len(x["claims"])} for x in pi["ideas"][:6]]
        why = ""
        for x in pi["ideas"]:
            for c in x["claims"]:
                if c.get("claim") and c.get("basis") == "measured": why = c["claim"]; break
            if why: break
        out.append({"id": i, "ax": ax, "t": p["t"], "y": p["y"], "c": p["c"], "c24": round(c24(p)), "b": p["b"], "k": p["k"], "labelled": pi["labelled"] or lab(i), "ideas": ideas, "why": why,
                    "abs": _sentences(r[1] or r[0], 2), "need": [{"ax": cand[j]["ax"], "t": cand[j]["t"]} for j in refs[i] if j in unread][:4]})
    return {"path": out, "read": len(done), "candidates": len(cand), "unread": len(unread), "labelled_unread": sum(1 for i in unread if lab(i)), "read_list": sorted(done)[:200]}
