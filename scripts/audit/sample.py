"""Pipeline audit sampler (seeded, reproducible, read-only on the library and the registry).
usage: ~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python scripts/audit/sample.py   (numpy needed for the linking neighbours)
Writes tests/audit/packets/{parse,label,link,disagree,gold}.jsonl. Seed 2026. Judging lives in verdicts_*.jsonl."""
import csv, glob, hashlib, importlib.util, io, json, os, random, re, sys, tarfile
import numpy as np

ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
OUT = os.path.join(ZOO, "tests/audit/packets"); os.makedirs(OUT, exist_ok=True)
RNG = random.Random(2026)
V3 = sorted(glob.glob(os.path.join(ZOO, "library/arxiv/*/*/extract/paragraphs.v3.json")))
PAPERS = {f.split(os.sep)[-3]: os.path.dirname(os.path.dirname(f)) for f in V3}
def clip(s, n): s = s or ""; return s if len(s) <= n else s[:n] + " ...[cut]"
def dump(name, rows):
    with open(os.path.join(OUT, name + ".jsonl"), "w") as f:
        for r in rows: f.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(name, len(rows))

# ---------------- a. parse ----------------
_tex = {}
def tex_of(pdir):
    if pdir in _tex: return _tex[pdir]
    tg = sorted(glob.glob(pdir + "/v*/source.tar.gz")); parts = []
    if tg:
        try:
            with tarfile.open(tg[-1]) as t:
                for m in sorted(t.getmembers(), key=lambda m: m.name):
                    if m.isfile() and m.name.endswith(".tex") and m.size < 3_000_000:
                        parts.append((m.name, t.extractfile(m).read().decode("utf-8", "replace")))
        except Exception as e: print("tar fail", pdir, e)
    _tex[pdir] = parts; return parts
WORD = re.compile(r"[A-Za-z]{4,}")
GAP = r"(?:[^A-Za-z]|\\[A-Za-z]+){1,30}"
def locate(parts, text, nwin=4):
    words = WORD.findall(text)
    for i in range(0, max(1, min(len(words) - nwin, 60))):
        w = words[i:i + nwin]
        if len(w) < nwin: break
        pat = re.compile(GAP.join(map(re.escape, w)))
        for fn, src in parts:
            m = pat.search(src)
            if m: return fn, src, m.start()
    return None
HEAD = re.compile(r"\\((?:sub)*section|chapter|paragraph)\*?\s*(?:\[[^\]]*\])?\s*\{([^{}]*(?:\{[^{}]*\}[^{}]*)*)\}")
def raw_span(pdir, ch):
    parts = tex_of(pdir)
    if not parts: return None
    cap = ch["text"].split("\n")[0] if ch["kind"] == "table" else ch["text"]
    r = locate(parts, cap)
    if not r: return None
    fn, src, pos = r
    heads = [m.group(0) for m in HEAD.finditer(src[:pos])][-3:]
    if ch["kind"] in ("table", "caption"):
        a = max(src.rfind("\\begin{table", 0, pos), src.rfind("\\begin{figure", 0, pos), pos - 200)
        e = min([x for x in (src.find("\\end{table", pos), src.find("\\end{figure", pos)) if x > 0] or [pos + 2500])
        span = src[a:min(e + 15, a + 3500)]
    else:
        span = src[max(0, pos - 150):pos + int(len(ch["text"]) * 1.5) + 200]
    return {"file": fn, "heads_before": heads, "raw": span}

doc = {}
for ax, pdir in PAPERS.items():
    p = pdir + "/parsed/doc.json"
    if os.path.exists(p): doc[ax] = json.load(open(p))
allc = [(ax, c) for ax, d in doc.items() if ax in PAPERS and tex_of(PAPERS[ax]) for c in d["chunks"] if len(c.get("text") or "") > 60]
tabs = [x for x in allc if x[1]["kind"] == "table"]; others = [x for x in allc if x[1]["kind"] != "table"]
pick = RNG.sample(others, 24) + RNG.sample(tabs, 6)   # 24 uniform non-table + 6 uniform tables (tables are the riskiest parse)
rows = []
for k, (ax, c) in enumerate(pick):
    r = {"id": f"parse-{k:02d}", "stage": "parse", "paper": ax, "anchor": c["anchor"], "kind": c["kind"], "section": c.get("section"),
         "role": c.get("role"), "parser": doc[ax].get("version"), "text": clip(c["text"], 1500)}
    if c["kind"] == "table": r["table"] = clip(json.dumps(c.get("table"), ensure_ascii=False), 2500)
    r["source"] = raw_span(PAPERS[ax], c) or "NOT_FOUND"
    if isinstance(r["source"], dict): r["source"]["raw"] = clip(r["source"]["raw"], 3200)
    rows.append(r)
dump("parse", rows)

# ---------------- b. label ----------------
V = {ax: json.load(open(f)) for ax, f in zip(PAPERS, V3)}
def lab(c): return c.get("label") or {}
pool = [(ax, c) for ax, d in V.items() for c in d["chunks"] if lab(c).get("ideas") or lab(c).get("claims")]
empty = [(ax, c) for ax, d in V.items() for c in d["chunks"] if not lab(c).get("claims") and len(c["text"]) > 500
         and (c.get("role") in ("eval", "ablation", "data", "training", "appendix-eval", "appendix-ablation"))]
pick = RNG.sample(pool, 42) + RNG.sample(empty, 8)    # 42 with labels + 8 long result-ish chunks without claims (missed-claim check)
rows = []
for k, (ax, c) in enumerate(pick):
    l = lab(c)
    rows.append({"id": f"label-{k:02d}", "stage": "label", "paper": ax, "anchor": c["anchor"], "section": c.get("section"), "role": c.get("role"),
                 "text": clip(c["text"], 2200), "type": l.get("type"),
                 "concepts": [{"name": i.get("name"), "slug": i.get("slug"), "variant": i.get("variant"), "rel": i.get("rel"), "quote": i.get("quote")} for i in l.get("ideas") or []],
                 "claims": [{k2: x.get(k2) for k2 in ("claim", "about", "about_slug", "vs", "direction", "outcome", "conditions", "basis", "numbers", "quote")} for x in l.get("claims") or []]})
dump("label", rows)

# ---------------- c. link ----------------
REG = {x["slug"]: x for x in json.load(open(os.path.join(ZOO, "scripts/pilot/ideas_registry.json")))}
names = {}     # slug -> {ORIGINAL name (before resolution, from the .raw.json): [(paper, anchor, quote, definition)]}
for ax, d in V.items():
    raw = json.load(open(V3[list(PAPERS).index(ax)] + ".raw.json"))
    for c in d["chunks"]:
        orig = {(x.get("quote") or ""): x for x in (raw.get(c["anchor"]) or {}).get("concepts") or []}
        for i in lab(c).get("ideas") or []:
            s = i.get("slug")
            if not s: continue
            o = orig.get(i.get("quote") or "") or {}
            names.setdefault(s, {}).setdefault(o.get("name") or i.get("name") or "", []).append((ax, c["anchor"], i.get("quote") or "", o.get("definition")))
def norm(s): return " ".join(re.sub(r"[^a-z0-9]+", " ", (s or "").lower()).split())
def tkey(n): return frozenset(w.rstrip("s") for w in norm(n).split() if w not in ("the", "a", "an", "of", "for", "and", "in", "with", "model", "models", "method"))
merged = []
for s, nm in names.items():
    ks = {}
    for n in nm: ks.setdefault(norm(n), n)
    ks = list(ks.values())
    for i in range(len(ks)):
        for j in range(i + 1, len(ks)):
            if tkey(ks[i]) != tkey(ks[j]): merged.append((s, ks[i], ks[j]))   # trivial variants (case, plural, order) excluded
print("merged candidate pairs", len(merged))
def side(slug, name):
    q = names.get(slug, {}).get(name, [])[:2]
    return {"name": name, "slug": slug, "canon": REG.get(slug, {}).get("name"), "definition": next((d for *_, d in q if d), None) or REG.get(slug, {}).get("definition"),
            "quotes": [{"paper": a, "anchor": b, "quote": clip(c, 300)} for a, b, c, _ in q]}
rows = []
for k, (s, a, b) in enumerate(RNG.sample(merged, 20)):
    rows.append({"id": f"link-m{k:02d}", "stage": "link", "kind": "merged", "a": side(s, a), "b": side(s, b)})
# near-not-merged: used slugs, e5 neighbours (sim >= .88) or name-word Jaccard >= .5, different slugs
used = sorted(names)
z = np.load(os.path.join(ZOO, "scripts/pilot/emb_cache.npz")); EC = dict(zip(z["k"].tolist(), z["v"]))
z2 = os.path.join(ZOO, "scripts/pilot/eval_emb_cache.npz")
if os.path.exists(z2): zz = np.load(z2); EC.update(dict(zip(zz["k"].tolist(), zz["v"])))
def rtext(x): return x["name"] + (": " + x["definition"] if x.get("definition") else "")
def emb(x): return EC.get(hashlib.sha1(("query: " + rtext(x)).encode()).hexdigest())
have = [(s, emb(REG[s])) for s in used if s in REG]; have = [(s, v) for s, v in have if v is not None]
print("slugs with embeddings", len(have), "of", len(used))
M = np.stack([v for _, v in have]); S = M @ M.T
STOP = set("the of for and in to with via by on based a an model models method methods".split())
tk = {s: {w.rstrip("s") for w in norm(REG[s]["name"]).split() if w not in STOP} for s in used if s in REG}
cand = set()
for i, (s, _) in enumerate(have):
    for j in np.argsort(-S[i])[1:5]:
        if S[i, j] >= 0.88 and have[j][0] != s: cand.add(tuple(sorted((s, have[j][0]))))
sl = [s for s, _ in have]
for i, a in enumerate(sl):
    for b in sl[i + 1:]:
        u = tk[a] | tk[b]
        if u and len(tk[a] & tk[b]) / len(u) >= 0.5: cand.add((a, b))
cand = sorted(cand); print("near-not-merged candidates", len(cand))
for k, (a, b) in enumerate(RNG.sample(cand, 20)):
    na = next(iter(names[a])); nb = next(iter(names[b]))
    rows.append({"id": f"link-n{k:02d}", "stage": "link", "kind": "near", "a": side(a, na), "b": side(b, nb)})
dump("link", rows)

# ---------------- d. disagree ----------------
sp = importlib.util.spec_from_file_location("ideas_api", os.path.join(ZOO, "py/ideas_api.py")); ia = importlib.util.module_from_spec(sp); sp.loader.exec_module(ia)
B = ia.build(ZOO, None); ideas = B["ideas"]
def cl(x): return {k: x.get(k) for k in ("paper", "anchor", "claim", "direction", "outcome", "conditions", "basis", "numbers", "quote", "vs", "vs_name", "side")}
rows = []
flag = [o for o in ideas if o["contested"]]
for o in flag:
    ct = o["contested"][0]
    cls = [cl(x) for x in o["claims"] if x["paper"] in ct["positive"] + ct["negative"] and x["direction"] in ("positive", "negative")
           and (x["vs"] or None) == ct["vs"]][:6]
    rows.append({"id": f"dis-flag-{len(rows):02d}", "stage": "disagree", "kind": "flagged", "concept": o["name"], "slug": o["slug"], "contested": o["contested"], "claims": cls})
allpairs = []
for o in ideas:
    cs = [x for x in o["claims"] if x["direction"] in ("positive", "negative", "mixed")]
    for i in range(len(cs)):
        for j in range(i + 1, len(cs)):
            if cs[i]["paper"] != cs[j]["paper"] and (cs[i]["vs"] or None) == (cs[j]["vs"] or None): allpairs.append((o, cs[i], cs[j]))
print("flagged", len(flag), "claim pairs", len(allpairs))
for k, (o, x, y) in enumerate(RNG.sample(allpairs, 10)):
    rows.append({"id": f"dis-rand-{k:02d}", "stage": "disagree", "kind": "random-pair", "concept": o["name"], "slug": o["slug"],
                 "claims": [cl(x), cl(y)], "pipeline_flags_disagree": bool(o["contested"])})
dump("disagree", rows)

# ---------------- e. gold disagreements ----------------
gold = list(csv.DictReader(open(os.path.join(ZOO, "tests/ideas/gold_pairs.csv"))))
jc = json.load(open(os.path.join(ZOO, "tests/ideas/judge_cache.json")))
jl = os.path.join(ZOO, "scripts/pilot/judge_log.jsonl"); jlog = [json.loads(l) for l in open(jl)] if os.path.exists(jl) else []
rows = []
for g in gold:
    key = g["a_name"] + " || " + g["b_name"]
    for v, m in jc.items():
        j = m.get(key)
        if v == "v3" and j and j != g["relation"] and g["a_slug"] != g["b_slug"]:   # v3 = the prompt the pipeline uses
            rows.append({"id": f"gold-{len(rows):02d}", "stage": "gold", "judge_variant": v, "judge": j, "agent_label": g["relation"], "source": g["source"], "note": g["note"],
                         "a": {"name": g["a_name"], "slug": g["a_slug"], "definition": REG.get(g["a_slug"], {}).get("definition")},
                         "b": {"name": g["b_name"], "slug": g["b_slug"], "definition": REG.get(g["b_slug"], {}).get("definition")}})
dump("gold", rows)
