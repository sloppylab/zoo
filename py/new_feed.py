"""What's new: this week's arXiv papers ranked by a significance score that needs no citations (feeds #/new, GET /api/new, reports/new_digest_<week>.md).
No LLM calls. Needs numpy + pgdb (zoo/.venv). The window is the 7 days up to the newest `published` in the DB (the arXiv API lags ~2 days, so not "today").

score (0-100) = sum of four parts, each 0-1 times its weight; every part that fired becomes a "why it's here" chip:
  authors  30  track record: how many builder-cited papers (fetch_tier=linked, or tied to a model) the authors wrote before; log scale, saturates at 30
  hf       25  HF daily-papers upvotes (papers.hf_upvotes), log scale, saturates at 100
  links    20  the abstract points to code / HF repos (.4), says it releases something (.2), names a model or benchmark of the registry (.4); HF repos in library/ count too
  ideas    25  closeness (embedding cosine, current default search model) to the papers of the top-importance ideas, scaled within the week (median 0, 99th percentile 1)
Clusters: k-means over the vectors of the top 400 papers, named by their most distinctive title words. Papers without a vector yet go to "no vector yet".
Usage: .venv/bin/python -I py/new_feed.py [build|digest] [days]     build writes reports/new_feed.json, digest also reports/new_digest_<YYYY-Www>.md"""
import os, sys, re, json, math, glob, time, unicodedata, datetime
from collections import Counter, defaultdict
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
import pgdb, search_models as sm
import numpy as np

ROOT = os.path.dirname(HERE)
W = dict(authors=30, hf=25, links=20, ideas=25)
TOP_N = 400; KMEANS_K = 10; KEEP = 150
URL_RE = re.compile(r"github\.com/|huggingface\.co/|hf\.co/|gitlab\.com/|(?:code|models?|data(?:set)?s?)\s+(?:is|are|will be)\s+(?:publicly\s+)?(?:available|released)", re.I)
REL_RE = re.compile(r"\bwe\s+(?:publicly\s+)?(?:release|open[- ]?source|introduce\s+an?\s+(?:open|benchmark|dataset))|\b(?:open[- ]?source|open[- ]weights?)\b|\bnew\s+(?:benchmark|dataset)\b|\bwe\s+(?:present|introduce|propose)\s+\w+[-\w]*\s*,?\s*an?\s+(?:benchmark|dataset)", re.I)
STOP = set("a an the of for and in on with to via from by is are as at using use based towards toward new model models learning large language neural deep data via its their into over under".split())


def _lib(root): return os.environ.get("ZOO_LIBRARY") or os.path.join(root, "library")


def norm_name(s):
    s = unicodedata.normalize("NFKD", s or "").encode("ascii", "ignore").decode().lower()
    t = re.findall(r"[a-z]+", s)
    return " ".join(t) if len(t) >= 2 else None


AUTH_RE = re.compile(r"<author>\s*<name>([^<]+)</name>")


def atom_authors(entry):
    return [norm_name(a.replace("&amp;", "&")) for a in AUTH_RE.findall(entry)]


def recent_atom(root, since):
    """arxiv id (no version) -> author names, from the arXiv listing pages kept in library/_discovery/arxiv (dates >= since)."""
    out = {}
    for f in sorted(glob.glob(os.path.join(_lib(root), "_discovery", "arxiv", "*.xml"))):
        if os.path.basename(f)[:10] < since: continue
        try: txt = open(f, errors="replace").read()
        except OSError: continue
        for e in txt.split("<entry>")[1:]:
            m = re.search(r"<id>https?://arxiv\.org/abs/([^<]+?)(?:v\d+)?</id>", e)
            if m: out[m.group(1)] = [a for a in atom_authors(e) if a]
    return out


def track_record(db, root):
    """normalized author name -> number of builder-cited papers they wrote (library meta/arxiv.xml of linked papers + paper_authors)."""
    cited = {r[0]: r[1] for r in db.execute("select id, arxiv_id from papers where fetch_tier='linked' or id in (select paper_id from model_papers)")}
    ax = {v for v in cited.values() if v}; C = Counter(); n = 0
    for f in glob.glob(os.path.join(_lib(root), "arxiv", "*", "*", "meta", "arxiv.xml")):
        if os.path.basename(os.path.dirname(os.path.dirname(f))) not in ax: continue
        try: e = open(f, errors="replace").read()
        except OSError: continue
        for a in set(x for x in atom_authors(e) if x): C[a] += 1
        n += 1
    seen = set(); ids = ",".join(str(i) for i in cited) or "0"
    for pid, name in db.execute(f"select pa.paper_id, a.name from paper_authors pa join authors a on a.id=pa.author_id where pa.paper_id in ({ids})"):
        k = norm_name(name)
        if k and (pid, k) not in seen: seen.add((pid, k)); C[k] += 1
    return C, len(cited)


def _vecs(db, T, sql, args=()):
    ids, rows = [], []
    for pid, emb in db.execute(sql, args):
        ids.append(pid); rows.append(np.fromstring(emb.strip("[]"), sep=",", dtype=np.float32))
    if not ids: return [], np.zeros((0, 1), np.float32)
    M = np.vstack(rows); M /= np.linalg.norm(M, axis=1, keepdims=True) + 1e-9
    return ids, M


def name_regex(db):
    names = set()
    for (n,) in list(db.execute("select name from benchmarks where merged_into is null")) + list(db.execute("select name from models")):
        n = (n or "").strip()
        if len(n) >= 4 and (any(c.isdigit() for c in n) or re.search(r"[A-Z].*[A-Z]|-", n)) and n.upper() != n.lower(): names.add(n)
    names = sorted(names, key=len, reverse=True)
    return re.compile(r"(?<![\w-])(" + "|".join(re.escape(n) for n in names[:3000]) + r")(?![\w-])") if names else None


def kmeans(X, k, iters=25, seed=0):
    rng = np.random.default_rng(seed); k = min(k, len(X))
    C = [X[rng.integers(len(X))]]
    for _ in range(k - 1):   # farthest-first start
        d = np.min(1 - X @ np.vstack(C).T, axis=1); C.append(X[int(np.argmax(d))])
    C = np.vstack(C)
    for _ in range(iters):
        lab = np.argmax(X @ C.T, axis=1)
        for j in range(k):
            m = X[lab == j]
            if len(m): c = m.mean(0); C[j] = c / (np.linalg.norm(c) + 1e-9)
    return np.argmax(X @ C.T, axis=1)


def words(t): return [w for w in re.findall(r"[a-z][a-z0-9]{2,}", (t or "").lower()) if w not in STOP]


def build(root=ROOT, db=None, days=7, log=print):
    db = db or pgdb.connect(); T = sm.MODELS[sm.DEFAULT]["table"]
    mx = db.execute("select max(published) from papers").fetchone()[0]
    end = datetime.date.fromisoformat(mx[:10]); since = (end - datetime.timedelta(days=days - 1)).isoformat()
    rows = db.execute("select id, arxiv_id, title, abstract, hf_summary, hf_upvotes, published, primary_category from papers where published>=? and arxiv_id is not null "
                      "and (primary_category like 'cs.%' or primary_category='stat.ML')", (since,)).fetchall()
    log("window %s .. %s: %d papers" % (since, end, len(rows)))
    track, ncited = track_record(db, root); atom = recent_atom(root, since); rx = name_regex(db)
    pa = defaultdict(list)
    for pid, name in db.execute("select pa.paper_id, a.name from paper_authors pa join authors a on a.id=pa.author_id join papers p on p.id=pa.paper_id where p.published>=?", (since,)):
        k = norm_name(name)
        if k: pa[pid].append(k)
    plinks = Counter(r[0] for r in db.execute("select paper_id from paper_links pl join papers p on p.id=pl.paper_id where p.published>=?", (since,)))
    # idea anchors: papers of the top-importance ideas
    anchors = {}   # arxiv id -> (idea name, idea score)
    try:
        import ideas_api
        for o in sorted(ideas_api.build_index(root, None)["ideas"], key=lambda o: -o["imp"]["score"])[:30]:
            for p in o["papers"]: anchors.setdefault(p["id"], (o["name"], o["imp"]["score"], o["slug"]))
    except Exception as e: log("ideas unavailable: %s" % e)
    aid = {r[0]: r[1] for r in db.execute("select arxiv_id, id from papers where arxiv_id in (%s)" % (",".join("'%s'" % a.replace("'", "") for a in anchors) or "''"))}
    a_ids, A = _vecs(db, T, f"select paper_id, emb::text from {T} where paper_id in (%s)" % (",".join(str(i) for i in aid.values()) or "0")) if aid else ([], None)
    a_info = {pid: anchors[ax] for ax, pid in aid.items()}
    v_ids, V = _vecs(db, T, f"select v.paper_id, v.emb::text from {T} v join papers p on p.id=v.paper_id where p.published>=?", (since,))
    vi = {p: i for i, p in enumerate(v_ids)}
    sim = {}   # paper id -> (cos, idea)
    if len(a_ids) and len(v_ids):
        S = V @ A.T; j = S.argmax(1)
        for pid, i in vi.items(): sim[pid] = (float(S[i, j[i]]), a_info[a_ids[j[i]]])
    cs = np.array([c for c, _ in sim.values()]) if sim else None
    lo, hi = (np.percentile(cs, 50), np.percentile(cs, 99)) if cs is not None and len(cs) > 20 else (0, 1)
    out = []
    for pid, ax, title, ab, hs, up, pub, cat in rows:
        chips = []; comp = {}
        au = pa.get(pid) or atom.get(ax) or []
        hits = sorted(((track[a], a) for a in set(au) if track.get(a)), reverse=True)
        hits = [(min(n, 10), a) for n, a in hits[:3]]; tot = sum(n for n, _ in hits)   # common names collide: cap each at 10, top 3 only
        if tot:
            comp["authors"] = min(1.0, math.log1p(tot) / math.log1p(30))
            chips.append(dict(k="authors", t="authors of %d builder-cited paper%s (name match): %s" % (tot, "" if tot == 1 else "s", ", ".join("%s (%d)" % (a.title(), n) for n, a in hits[:2]))))
        if up:
            comp["hf"] = min(1.0, math.log1p(up) / math.log1p(100)); chips.append(dict(k="hf", t="%d HF daily-papers upvote%s" % (up, "" if up == 1 else "s")))
        text = (title or "") + " " + (ab or "") + " " + (hs or ""); l = 0.0; why = []
        if URL_RE.search(text): l += .4; why.append("code or repo")
        if REL_RE.search(text): l += .2; why.append("release")
        names = sorted(set(rx.findall(text)))[:3] if rx else []
        if names: l += .4; why.append("names " + ", ".join(names))
        if plinks.get(pid): l += .4; why.append("%d registry links" % plinks[pid])
        if l: comp["links"] = min(1.0, l); chips.append(dict(k="links", t=" · ".join(why)))
        s = sim.get(pid)
        if s and hi > lo:
            x = max(0.0, min(1.0, (s[0] - lo) / (hi - lo)))
            if x > 0.15: comp["ideas"] = x; chips.append(dict(k="ideas", t="close to idea %s (cos %.2f)" % (s[1][0], s[0]), idea=s[1][2]))
        score = sum(W[k] * v for k, v in comp.items())
        out.append(dict(id=ax, pid=pid, title=re.sub(r"\s+", " ", title or ""), published=(pub or "")[:10], cat=cat, up=up or 0, score=round(score, 1),
                        comp={k: round(W[k] * v, 1) for k, v in comp.items()}, chips=chips, has_vec=pid in vi, authors=len(au)))
    out.sort(key=lambda p: (-p["score"], -p["up"], p["id"]))
    top = out[:TOP_N]
    # clusters over the top papers that have a vector
    vt = [p for p in top if p["has_vec"]]; clusters = []
    if len(vt) >= 20:
        lab = kmeans(V[[vi[p["pid"]] for p in vt]], KMEANS_K); df = Counter(w for p in vt for w in set(words(p["title"])))
        for j in range(int(lab.max()) + 1):
            m = [p for p, l in zip(vt, lab) if l == j]
            if not m: continue
            tf = Counter(w for p in m for w in set(words(p["title"])))
            kw = sorted(tf, key=lambda w: -(tf[w] * math.log(len(vt) / df[w]) if tf[w] > 1 else 0))[:3]
            cc = Counter(p["cat"] for p in m).most_common(1)[0][0]
            clusters.append(dict(name=(" / ".join(kw) if kw and tf[kw[0]] > 1 else cc), cat=cc, papers=m))
    rest = [p for p in top if not p["has_vec"]]
    if rest: clusters.append(dict(name="no vector yet", cat="", papers=rest))
    for c in clusters: c["papers"] = c["papers"][:25]; c["n"] = len(c["papers"]); c["sum"] = round(sum(p["score"] for p in c["papers"]), 1)
    clusters.sort(key=lambda c: -c["sum"])
    for i, c in enumerate(clusters):
        c["id"] = i
        for p in c["papers"]: p["cluster"] = i
    for p in out: p.pop("pid", None)
    return dict(built=int(time.time()), since=since, until=end.isoformat(), n=len(rows), with_vec=len(v_ids), model=sm.DEFAULT, weights=W, authors_known=len(track), builder_cited=ncited,
                anchors=len(a_ids), top=out[:KEEP], clusters=[dict(c, papers=[p["id"] for p in c["papers"]]) for c in clusters], notes=[
                    "authors need names: only papers listed through the arXiv API (library/_discovery) or with paper_authors rows have them; others score 0 on authors",
                    "org track record is not scored: arXiv listings carry no affiliations"])


def digest(feed):
    wk = datetime.date.fromisoformat(feed["until"]).isocalendar(); by = {p["id"]: p for p in feed["top"]}
    L = ["# What's new in AI, %d-W%02d (%s .. %s)" % (wk[0], wk[1], feed["since"], feed["until"]), "",
         "%d CS/stat.ML papers; ranked by a significance score without citations (authors' track record, HF upvotes, links to code and registry entries, closeness to important ideas)." % feed["n"], ""]
    def item(p): return "- **%.0f** [%s](https://arxiv.org/abs/%s) %s%s" % (p["score"], p["title"], p["id"], p["id"] and "", "  \n  " + "; ".join(c["t"] for c in p["chips"]) if p["chips"] else "")
    L += ["## Top 15", ""] + [item(p) for p in feed["top"][:15]] + [""]
    for c in feed["clusters"]:
        ps = [by[i] for i in c["papers"] if i in by][:5]
        if ps: L += ["## %s (%d papers)" % (c["name"], c["n"]), ""] + [item(p) for p in ps] + [""]
    return "\n".join(L)


def paths(root=ROOT):
    return os.path.join(root, "reports", "new_feed.json")


def refresh(root=ROOT, db=None, days=7, log=print):
    feed = build(root, db, days, log); os.makedirs(os.path.join(root, "reports"), exist_ok=True)
    f = paths(root); open(f + ".tmp", "w").write(json.dumps(feed, separators=(",", ":"))); os.replace(f + ".tmp", f)
    wk = datetime.date.fromisoformat(feed["until"]).isocalendar()
    open(os.path.join(root, "reports", "new_digest_%d-W%02d.md" % (wk[0], wk[1])), "w").write(digest(feed) + "\n")
    return feed


def load(root=ROOT, db=None):
    """The feed file; built on first use (a few seconds) when absent."""
    f = paths(root)
    if not os.path.isfile(f): return refresh(root, db)
    return json.load(open(f))


if __name__ == "__main__":
    days = int(sys.argv[2]) if len(sys.argv) > 2 else 7
    feed = refresh(ROOT, None, days)
    print("feed: %d papers, %d with vectors, %d in top, %d clusters; reports/new_feed.json" % (feed["n"], feed["with_vec"], len(feed["top"]), len(feed["clusters"])))
    for p in feed["top"][:8]: print("%5.1f %s %s | %s" % (p["score"], p["id"], p["title"][:70], "; ".join(c["t"] for c in p["chips"])[:100]))
