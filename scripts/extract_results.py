#!/usr/bin/env python3
"""Structured results ("what works, with numbers") per labelled paper -> library/arxiv/<yymm>/<id>/extract/results.v1.json.

Sources: (1) parsed tables (doc.json; roles eval / ablation / training / data): Claude Haiku (subscription CLI, API key stripped) only
points at cells (idea, A cell, B cell); numbers are read from the cells by code. (2) v3 claims with a numeric value AND a numeric baseline.
Every number must appear verbatim in the cited row (table) or quote/chunk (claim), else the result is rejected (counted in stats.rejected).
Cache: results.v1.json holds input_sha (tables + idea list + claim numbers); results.v1.raw.json caches each Haiku answer by prompt sha.
Usage: .venv/bin/python -I scripts/extract_results.py [--paper ID ...] [--all] [--workers 4] [--dry-run]"""
import sys, os, re, json, glob, hashlib, argparse, time, math
from concurrent.futures import ThreadPoolExecutor
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(HERE, "pilot"))
VERSION = "v1"
CODE = "c14"   # bump when parsing code changes: results are re-derived from the cached Haiku answers (free)
ROLES = ("eval", "ablation", "training", "data")
MAXROWS = 60
NUM = re.compile(r"^[\s~≈]*([+\-−]?\d[\d,]*\.?\d*)\s*(%|pp|pts)?\s*(?:[±(\[].*)?[*†‡§¶a-d]?\s*$")
LOWER = re.compile(r"perplex|\bppl\b|\bloss\b|error|latency|cost|\btime\b|flops|memory|\bwer\b|repetition|hallucinat|\bbpb\b|bits[- ]per|consum|token usage|perplexity|violation|toxic|miss rate|fail", re.I)
BADM = re.compile(r"gain|improv|increase|reduc|delta|differ|drop|gap|ratio|share|token|count|snapshot|parameter|size|speedup|saving|\\bup\\b", re.I)
SYSTEM = """You map rows/columns of a paper's results table to research ideas. Output ONLY a JSON object, no prose.
Given: the paper's candidate ideas (slug: name), a table with indexed rows (r0 = first data row) and columns (c0 = first column).
Find comparisons where variant A (uses/adds the idea or technique, the paper's own method, a data-choice) is set against a baseline B on numeric cells.
Two layouts:
 - "rows": A and B are two rows, compared over the numeric columns `cols` (each column = one benchmark/metric)
 - "cols": A and B are two columns, compared over the rows `rows` (each row = one benchmark/metric)
Output: {"comparisons":[{"idea":"<slug from the list>","mode":"rows","a":<row idx>,"b":<row idx>,"a_name":"<first-cell text of row a, copied>","b_name":"<same for b>","cols":[<col idx>...],"metric":"<what the numbers measure>","hb":true,"setting":"<short: model size, data, shots; or null>","scale":"<model size / tokens as stated in the table or caption, else null>"},
 {"idea":"...","mode":"cols","a":<col idx>,"b":<col idx>,"a_name":"<header text of column a, copied>","b_name":"<same for b>","rows":[<row idx>...],"metric":"...","hb":true,"setting":null,"scale":null}]}
Rules: hb = true when higher numbers are better, false for loss, perplexity, error, cost, latency. Use only slugs from the list; skip a comparison when no listed idea fits.
A plain leaderboard of different models is NOT a comparison unless the two rows differ by the idea (e.g. dense vs MoE of the same family, with vs without a technique, the paper's model vs its own earlier model).
Every row is printed with its cells as c0=..|c1=..: use those indexes. Copy a_name/b_name exactly; they are checked against the table. A and B must differ ONLY by the idea (a technique, a data choice, a training stage, or a size/scale step for scaling ideas) with everything else the same. Two different named systems, agent frameworks, model families or versions (SWE-agent vs OpenHands, V3 vs V2.5, Chat vs a differently trained Base) do not isolate an idea: skip them unless the idea IS the difference between exactly those two. Do NOT output: one model against a gold/reference/human value, before/after or subset splits of the same system (asked vs not asked, by date, by language), comparisons where B is the idea itself and A the plain system, counts or rates that are not quality/cost outcomes (number queried, ask rate, trajectories, steps). If A is the variant that uses the idea, it must be a, the baseline b. Never invent indexes. Max 12 comparisons. If nothing applies output {"comparisons":[]}."""


def sha(*parts): return hashlib.sha256("\x00".join(map(str, parts)).encode()).hexdigest()


def ws(s): return re.sub(r"\s+", " ", str(s or "").replace(" ", " ")).strip()


def parse_num(cell):
    m = NUM.match(ws(cell))
    if not m: return None
    s = m.group(1).replace("−", "-").replace(",", "")
    try: return float(s), m.group(1), (m.group(2) or "")
    except ValueError: return None


def lib():
    return os.environ.get("ZOO_LIBRARY") or os.path.join(ROOT, "library")


def paper_dir(ax): return os.path.join(lib(), "arxiv", ax.split(".")[0], ax)


def registry():
    f = os.environ.get("ZOO_IDEAS_REGISTRY") or os.path.join(ROOT, "scripts", "pilot", "ideas_registry.json")
    return {i["slug"]: i for i in json.load(open(f, encoding="utf-8"))}


def labels(ax):
    f = os.path.join(paper_dir(ax), "extract", "paragraphs.v3.json")
    return json.load(open(f, encoding="utf-8")) if os.path.isfile(f) else None


def paper_ideas(lab, reg):
    n = {}
    for ch in lab["chunks"]:
        L = ch.get("label") or {}
        for i in L.get("ideas") or []:
            if i.get("slug"): n[i["slug"]] = n.get(i["slug"], 0) + 1
        for k in L.get("claims") or []:
            for s in (k.get("about_slug"), k.get("vs_slug")):
                if s: n[s] = n.get(s, 0) + 1
    return [(s, (reg.get(s) or {}).get("name") or s) for s, _ in sorted(n.items(), key=lambda x: (-x[1], x[0]))[:70]]


def row_bench(row, col):
    """benchmark label of a row in a two-column comparison: the text cells directly left of the compared columns (up to the first numeric cell), left to right."""
    lead = []
    for c in range(min(col, len(row)) - 1, -1, -1):
        t = cell_text(row[c])
        if parse_num(t): break
        if t and t not in lead: lead.insert(0, t)
    return re.sub(r"\[[a-z]\]", "", " · ".join(lead[-3:])).strip()


BADT = re.compile(r"ask rate|# ?(traj|quer|step|turn|token)|volume|number of|\bcount\b|trajector|\bsteps\b|\bturns\b", re.I)


def hdr0(cols, c): return ws(cols[c]) if c < len(cols) else ""


def nz(s): return re.sub(r"[^a-z0-9]+", "", str(s or "").lower())


def sections(rows):
    """per row index: the label of the section row above it (a row with one text cell and nothing else), else ''."""
    out, cur = [], ""
    for r in rows:
        t = [cell_text(c) for c in r]; ne = [x for x in t if x]
        if len(ne) == 1 and not parse_num(ne[0]) and len(t) > 2: cur = re.sub(r"^\S*multicolumn\S*?(?=[A-Za-z])", "", ne[0]).strip(); cur = re.sub(r"^μlticolumn\d+c[Mm]?", "", cur); out.append(cur); continue
        out.append(cur)
    return out


def cell_text(c): return ws(c.get("text", "") if isinstance(c, dict) else c)


def row_text(row): return " | ".join(cell_text(c) for c in row)


def table_parts(ch):
    """[(part label, header lines, [(orig row idx, row)])] split by MAXROWS rows."""
    t = ch["table"]; rows = t["rows"]; out = []
    for k in range(0, max(1, len(rows)), MAXROWS):
        out.append(("" if len(rows) <= MAXROWS else "p%d" % (k // MAXROWS), [(i, rows[i]) for i in range(k, min(len(rows), k + MAXROWS))]))
    return out


def prompt_for(ch, part, idx_rows, ideas):
    t = ch["table"]; cols = t.get("columns") or []
    s = "Candidate ideas:\n" + "\n".join("%s: %s" % x for x in ideas) + "\n\n"
    s += "Table %s (section: %s)\nCaption: %s\nColumns: %s\nRows:\n" % (ch["anchor"], ch.get("section"), ws(ch.get("caption") or ch["text"].split("\n")[0])[:500],
                                                                           " ; ".join("c%d=%s" % (i, ws(c)[:60]) for i, c in enumerate(cols)))
    sec = sections(t["rows"])
    s += "\n".join("r%d: %s%s" % (i, ("[%s] " % sec[i]) if sec[i] else "", " | ".join("c%d=%s" % (k, cell_text(c)) for k, c in enumerate(r))[:400]) for i, r in idx_rows)
    return s


def haiku(prompt, cache, lock_cache=None):
    import llm_claude
    k = sha(SYSTEM, prompt)
    if k in cache: return cache[k], False
    last = None
    for _ in range(2):
        try:
            txt, _u = llm_claude.chat(SYSTEM, prompt, model="haiku", timeout=300)
            m = re.search(r"\{.*\}", txt, re.S)
            j = json.loads(m.group(0)) if m else {"comparisons": []}
            cache[k] = j; return j, True
        except Exception as e: last = e
    raise RuntimeError("haiku failed: %s" % last)


def scale_of(text):
    """(params in billions, tokens in billions) from a free-text scale like '7B params, 2T tokens'."""
    p = t = None
    m = re.search(r"(\d+(?:\.\d+)?)\s*([KMBT])\b(?!\s*tokens)", text or "")
    if m and not re.search(r"%s\s*%s\s*tokens" % (m.group(1), m.group(2)), text or ""): p = float(m.group(1)) * {"K": 1e-6, "M": 1e-3, "B": 1, "T": 1e3}[m.group(2)]
    m = re.search(r"(\d+(?:\.\d+)?)\s*([KMBT])\s*tokens", text or "", re.I)
    if m: t = float(m.group(1)) * {"K": 1e-6, "M": 1e-3, "B": 1, "T": 1e3}[m.group(2).upper()]
    return p, t


def finish(r, hb):
    """delta, rel, direction from values; hb = higher is better."""
    a, b = r["value_a"], r["value_b"]; d = a - b
    rel = d / abs(b) if b else None
    r["delta"] = round(d, 6); r["delta_rel"] = None if rel is None else round(rel, 6); r["higher_better"] = bool(hb)
    same = d == 0 or (rel is not None and abs(rel) < 0.005) or (rel is None and abs(d) < 1e-9)
    r["direction"] = "same" if same else ("better" if (d > 0) == bool(hb) else "worse")
    return r


def table_results(ax, ch, part, idx_rows, answer, ideas, stats):
    names = dict(ideas); t = ch["table"]; cols = t.get("columns") or []; out = []
    byi = dict(idx_rows); sec = sections(t["rows"]); ncol = len(cols) or (len(idx_rows[0][1]) if idx_rows else 0)
    ctext = ws(ch["text"])
    for cmp_ in (answer.get("comparisons") or [])[:12]:
        try:
            slug = cmp_.get("idea")
            if slug not in names: stats["rejected_idea"] += 1; continue
            mode = cmp_.get("mode"); a = int(cmp_["a"]); b = int(cmp_["b"])
            pairs = []   # (a cell, b cell, a row, b row, bench label)
            if mode == "rows":
                if a not in byi or b not in byi: stats["rejected_index"] += 1; continue
                for c in cmp_.get("cols") or []:
                    c = int(c)
                    if c < 0 or c >= len(byi[a]) or c >= len(byi[b]): continue
                    pairs.append((a, c, b, c, ws(cols[c]) if c < len(cols) else "c%d" % c, a, b, c, c))
            elif mode == "cols":
                for r in cmp_.get("rows") or []:
                    r = int(r)
                    if r not in byi or a < 0 or b < 0 or a >= len(byi[r]) or b >= len(byi[r]): continue
                    pairs.append((r, a, r, b, row_bench(byi[r], min(a, b)) or "r%d" % r, r, r, a, b))
            else: continue
            for (ra, ca, rb, cb, bench, *_rest) in pairs:
                A = parse_num(cell_text(byi[ra][ca])); B = parse_num(cell_text(byi[rb][cb]))
                if not A or not B: stats["skipped_nonnumeric"] += 1; continue
                if A[2] != B[2]: stats["rejected_unit"] += 1; continue
                an, bn = nz(cmp_.get("a_name")), nz(cmp_.get("b_name"))
                if mode == "rows": la, lb = nz(cell_text(byi[ra][0])), nz(cell_text(byi[rb][0]))
                else: la, lb = nz(cols[ca] if ca < len(cols) else ""), nz(cols[cb] if cb < len(cols) else "")
                if not (an and bn and (an in la or la in an) and (bn in lb or lb in bn)): stats["rejected_label"] = stats.get("rejected_label", 0) + 1; continue   # Haiku mis-indexed the table
                rowa, rowb = row_text(byi[ra]), row_text(byi[rb])
                # verification: the exact numeric strings sit in the cited row(s), and the row is part of the parsed table chunk
                if A[1] not in rowa or B[1] not in rowb: stats["rejected_verbatim"] += 1; continue
                if mode == "rows": albl, blbl = (sec[ra] + ": " if sec[ra] else "") + cell_text(byi[ra][0]), (sec[rb] + ": " if sec[rb] else "") + cell_text(byi[rb][0])
                else: albl, blbl = ws(cols[ca]) if ca < len(cols) else "c%d" % ca, ws(cols[cb]) if cb < len(cols) else "c%d" % cb
                if re.fullmatch(r"r\d+", bench) or BADT.search(hdr0(cols, ca) + " " + bench): stats["rejected_metric"] = stats.get("rejected_metric", 0) + 1; continue
                if A[0] == 0 and B[0] == 0: stats["rejected_zero"] = stats.get("rejected_zero", 0) + 1; continue
                if albl == blbl: stats["rejected_same"] = stats.get("rejected_same", 0) + 1; continue
                hdr = ws(cols[ca]) if ca < len(cols) else ""
                clean = lambda x: re.sub(r"aux-?loss\S*|loss-(free|based|less)|bpb-excluded", "", x, flags=re.I)
                ctx_low = LOWER.search(clean(str(cmp_.get("metric") or "") + " " + ws(ch.get("caption") or ""))) or re.search(r"lower (is|are|values are) better", ctext, re.I)
                hb = not (LOWER.search(clean(hdr + " " + bench)) or (cmp_.get("hb") is False and ctx_low))   # Haiku's hb only counts when the caption/metric text agrees
                scale = ws(cmp_.get("scale") or "")
                if scale and ws(scale).lower() not in (ctext + " " + ws(ch.get("section"))).lower():
                    scale = ""   # scale text must come from the table, caption or section
                setting = ws(cmp_.get("setting") or "")[:200]
                p, tk = scale_of(scale)
                r = {"paper": ax, "idea": slug, "idea_name": names[slug], "source": "table", "anchor": ch["anchor"],
                     "comparison": "%s vs %s" % (albl, blbl), "a_label": albl, "b_label": blbl, "metric": ws(cmp_.get("metric") or hdr)[:120],
                     "benchmark": bench[:120], "value_a": A[0], "value_b": B[0], "unit": A[2], "value_a_text": A[1], "value_b_text": B[1],
                     "scale": scale or None, "params_b": p, "tokens_b": tk, "setting": setting or None,
                     "quote": (lambda x, y: x if x == y else x + "\n" + y)(("[%s] " % sec[ra] if sec[ra] else "") + rowa, ("[%s] " % sec[rb] if sec[rb] else "") + rowb), "section": ch.get("section"), "caption": ws(ch.get("caption") or "")[:300]}
                out.append(finish(r, hb))
        except (KeyError, TypeError, ValueError, IndexError):
            stats["rejected_index"] += 1
    return out


def lastnum(s):
    """number with unit from a claim number string: prefers the one followed by %, else the last plain number."""
    s = ws(s)
    if re.search(r"[<>≤≥~]|\bup to\b|\bover\b|\bunder\b|\babout\b|\baround\b", s): return None
    m = re.findall(r"([+\-−]?\d[\d,]*\.?\d*)\s*(%|pp|points?|x|×)?", s)
    if not m: return None
    pct = [x for x in m if x[1] == "%"]
    use = pct[-1] if pct else (m[0] if len(m) == 1 else None)
    if not use: return None
    try: return float(use[0].replace("−", "-").replace(",", "")), use[0], "%" if use[1] == "%" else ""
    except ValueError: return None


def claim_results(ax, lab, doc, reg, stats):
    chunk_text = {c["anchor"]: ws(c["text"]) for c in doc["chunks"]}; out = []
    for ch in lab["chunks"]:
        for k in (ch.get("label") or {}).get("claims") or []:
            slug = k.get("about_slug")
            if not slug or re.search(r"analysis|comparison|evaluation|benchmark", slug) or k.get("direction") not in ("positive", "negative", "neutral") or k.get("basis") != "measured": continue
            for nn in k.get("numbers") or []:
                if not isinstance(nn, dict) or not nn.get("value") or not nn.get("baseline"): continue
                A, B = lastnum(nn["value"]), lastnum(nn["baseline"])
                if not A or not B or A[2] != B[2] or A[2] == "x": stats["claim_skipped"] += 1; continue
                if A[0] == B[0] or re.match(r"[\d%]", (k.get("vs") or ws(nn["baseline"])).strip()): stats["claim_skipped"] += 1; continue
                if len(re.findall(r"\d[\d,]*\.?\d*", ws(nn["value"]))) > 1: stats["claim_skipped"] += 1; continue
                bl = (k.get("vs") or re.sub(r"[\d.,%\s()+\-−]+", " ", ws(nn["baseline"]))).strip()
                if len(re.findall(r"[A-Za-z]{3,}", bl)) < 1: stats["claim_skipped"] += 1; continue   # the baseline must be named
                if BADM.search(ws(nn.get("metric")) + " " + ws(k.get("outcome"))): stats["claim_skipped"] += 1; continue
                if (ch.get("anchor") or "")[:1] in ("T", "U") and re.match(r"[TU]\d", ch.get("anchor") or ""): stats["claim_skipped"] += 1; continue   # table rows come from the table pass
                q = ws(k.get("quote")); ctx = chunk_text.get(ch.get("anchor"), "")
                if A[1] not in q or B[1] not in q: stats["rejected_verbatim"] += 1; continue   # both numbers must sit in the verbatim quote
                if q not in ctx: stats["rejected_quote"] += 1; continue
                p, tk = scale_of(k.get("conditions") or "")
                d = A[0] - B[0]
                r = {"paper": ax, "idea": slug, "idea_name": (reg.get(slug) or {}).get("name") or slug, "source": "claim", "anchor": ch.get("anchor"),
                     "comparison": "%s vs %s" % ((k.get("about") or slug)[:60], (k.get("vs") or ws(nn["baseline"]))[:60]), "a_label": (k.get("about") or slug)[:80],
                     "b_label": (k.get("vs") or ws(nn["baseline"]))[:80], "metric": ws(nn.get("metric"))[:120], "benchmark": ws(k.get("outcome"))[:120],
                     "value_a": A[0], "value_b": B[0], "unit": A[2], "value_a_text": A[1], "value_b_text": B[1], "scale": ws(k.get("conditions"))[:120] or None,
                     "params_b": p, "tokens_b": tk, "setting": ws(k.get("conditions"))[:200] or None, "quote": q, "section": ch.get("section"), "caption": ws(k.get("claim"))[:300],
                     "vs_slug": k.get("vs_slug")}
                hb = (d > 0) != (k["direction"] == "negative")   # the authors' verdict decides which way is better
                if LOWER.search(r["metric"] + " " + r["benchmark"]): hb = d < 0 if k["direction"] == "positive" else d > 0
                finish(r, hb)
                if k["direction"] == "neutral" and r["direction"] != "same": r["direction"] = "same" if abs(r.get("delta_rel") or 1) < 0.02 else r["direction"]
                out.append(r)
    return out


FSYS = """You judge whether a comparison extracted from a paper is evidence for a named research idea. Each item: idea (name, definition), A, B, the table caption/section, an example benchmark.
fit = A and B differ by that idea (A uses/adds the idea, is its variant, or is a size/scale step for a scaling idea; B is the matching baseline, everything else the same), so A vs B directly tests it.
partial = related (the idea is part of the difference, or A and B are adjacent stages/versions that include the idea among other changes).
nofit = two different named systems, frameworks, model families or versions; a leaderboard; the idea is B or unrelated; subsets of one system; counts that are not outcomes.
Be conservative: fit ONLY when the match is unambiguous; any doubt = partial. A scale step (70B vs 7B) is fit only for ideas about scaling or allocation. Chat vs Base, stage-to-stage (Dev2 vs Dev3), A different from the idea's own definition = partial or nofit. A claim whose numbers are a range bound, a count, or whose baseline is not a clean counterpart = nofit. A tie or an irrelevant sub-domain row does not matter: judge the comparison, not the numbers.\nOutput ONLY JSON: {"v":[{"i":<n>,"fit":"fit|partial|nofit","why":"<one line, max 15 words>"}]}"""


def judge_fit(res, cache, stats, reg, workers=8):
    """Sonnet fit judgment per (idea, anchor, A, B) group, cached; sets r["fit"], r["fit_reason"] on every result (nothing is dropped)."""
    import llm_claude
    groups = {}
    for r in res: groups.setdefault((r["idea"], r["anchor"], r["a_label"], r["b_label"]), []).append(r)
    verdict, todo = {}, []
    for k, rs in groups.items():
        r0 = rs[0]
        item = "idea: %s - %s\nA: %s\nB: %s\ncontext: %s | %s | benchmark e.g. %s (%s vs %s)\nsource text: %s" % (r0["idea_name"], ((reg.get(k[0]) or {}).get("definition") or "")[:200], k[2], k[3], r0.get("caption"), r0.get("section"), r0["benchmark"], r0["value_a_text"], r0["value_b_text"], (r0["quote"] if r0["source"] == "claim" else r0["quote"].split(chr(10))[0])[:300])
        ck = "fit:" + sha(FSYS, item)
        if ck in cache: verdict[k] = cache[ck]
        else: todo.append((k, item, ck))
    def call(part):
        try:
            txt, _u = llm_claude.chat(FSYS, "\n".join("### item %d\n%s" % (i, it) for i, (_k, it, _c) in enumerate(part)), model="sonnet", timeout=600)
            out = {}
            for v in json.JSONDecoder().raw_decode(txt[txt.index("{"):])[0]["v"]:
                k, _it, ck = part[int(v["i"])]; out[ck] = (k, {"fit": v["fit"] if v["fit"] in ("fit", "partial", "nofit") else "partial", "why": ws(v.get("why"))[:160]})
            return out
        except Exception: stats["fit_errors"] = stats.get("fit_errors", 0) + 1; return {}
    parts = [todo[b:b + 8] for b in range(0, len(todo), 8)]
    with ThreadPoolExecutor(workers) as ex:
        for out in ex.map(call, parts):
            for ck, (k, v) in out.items(): verdict[k] = cache[ck] = v
    for k, rs in groups.items():
        v = verdict.get(k) or {"fit": "partial", "why": "not judged"}
        for r in rs: r["fit"] = v["fit"]; r["fit_reason"] = v["why"]
    stats["fit"] = {x: sum(1 for r in res if r["fit"] == x) for x in ("fit", "partial", "nofit")}
    return res


def dedupe(rs):
    seen = {}; 
    for r in rs:
        k = (r["paper"], r["idea"], r["a_label"], r["b_label"], r["benchmark"], r["value_a_text"], r["value_b_text"])
        if k not in seen: seen[k] = r
    out = list(seen.values())
    for r in out:
        r["uid"] = sha(r["paper"], r["source"], r["idea"], r["anchor"], r["a_label"], r["b_label"], r["benchmark"], r["value_a_text"], r["value_b_text"])[:20]
    return out


def run_paper(ax, workers=1, dry=False):
    d = paper_dir(ax); lab = labels(ax)
    if not lab or not os.path.isfile(os.path.join(d, "parsed", "doc.json")): return None
    doc = json.load(open(os.path.join(d, "parsed", "doc.json"), encoding="utf-8")); reg = registry(); ideas = paper_ideas(lab, reg)
    tabs = [c for c in doc["chunks"] if c["kind"] == "table" and c.get("table", {}).get("rows") and c["role"].replace("appendix-", "") in ROLES]
    jobs = [(c, part, idx, prompt_for(c, part, idx, ideas)) for c in tabs for part, idx in table_parts(c)]
    cn = [(ch.get("anchor"), k.get("about_slug"), k.get("numbers"), k.get("quote")) for ch in lab["chunks"] for k in (ch.get("label") or {}).get("claims") or [] if k.get("numbers")]
    insha = sha(VERSION, CODE, SYSTEM, json.dumps(ideas), *[j[3] for j in jobs], json.dumps(cn, sort_keys=True))
    out_f = os.path.join(d, "extract", "results.%s.json" % VERSION); raw_f = os.path.join(d, "extract", "results.%s.raw.json" % VERSION)
    if os.path.isfile(out_f):
        o = json.load(open(out_f))
        if o.get("input_sha") == insha and o.get("complete"): return o
    if dry: return {"tables": len(jobs), "ideas": len(ideas)}
    cache = json.load(open(raw_f)) if os.path.isfile(raw_f) else {}
    stats = {"tables": len(jobs), "calls": 0, "rejected_idea": 0, "rejected_index": 0, "rejected_unit": 0, "rejected_verbatim": 0, "rejected_quote": 0,
             "skipped_nonnumeric": 0, "claim_skipped": 0}
    errors = []

    def one(j):
        try: return j, haiku(j[3], cache)
        except Exception as e: errors.append(str(e)[:200]); return j, None
    res = []
    with ThreadPoolExecutor(workers) as ex:
        for j, ans in ex.map(one, jobs):
            if ans is None: continue
            if ans[1]: stats["calls"] += 1
            res += table_results(ax, j[0], j[1], j[2], ans[0], ideas, stats)
    os.makedirs(os.path.dirname(raw_f), exist_ok=True); json.dump(cache, open(raw_f, "w"))
    res += claim_results(ax, lab, doc, reg, stats)
    res = judge_fit(dedupe(res), cache, stats, reg); json.dump(cache, open(raw_f, "w"))
    res = dedupe(res); stats["results"] = len(res)
    o = {"paper": ax, "version": VERSION, "input_sha": insha, "complete": not errors, "errors": errors, "stats": stats, "run_at_unix": int(time.time()), "results": res}
    json.dump(o, open(out_f, "w"), ensure_ascii=False)
    return o


def main():
    ap = argparse.ArgumentParser(); ap.add_argument("--paper", nargs="*"); ap.add_argument("--all", action="store_true")
    ap.add_argument("--workers", type=int, default=4); ap.add_argument("--dry-run", action="store_true"); a = ap.parse_args()
    ids = a.paper or sorted(f.split(os.sep)[-3] for f in glob.glob(os.path.join(lib(), "arxiv", "*", "*", "extract", "paragraphs.v3.json")))
    if not a.paper and not a.all: ap.error("--paper ID... or --all")
    for ax in ids:
        o = run_paper(ax, a.workers, a.dry_run)
        print(ax, json.dumps((o or {}).get("stats", o)), flush=True)


if __name__ == "__main__": main()
