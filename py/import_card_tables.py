#!/usr/bin/env python3
"""Generic benchmark tables in open models' own HF READMEs (stored in raw_imports as '<repo>#README.md') -> eval_results.
usage: python3 -I py/import_card_tables.py registry.db [slug-substring]
Source 'model_card_tables': tier C, self_reported (vendor numbers, vendor harness). Complements import_readme.py (which handles vendor tables
with a column named like the slug): this one takes open-weights models that have no model_card_readme rows and reads
  A) benchmark-per-row tables whose column header names the card's own model (competitor columns are NOT imported), and
  B) model-per-row tables (columns = benchmarks) whose row label names the own model.
Base/instruct/size must agree between header and the model; ambiguous matches are skipped. Value "54.3 (49.4)" -> 54.3 (the paren part is
kept in notes). Only 0-100 values. Idempotent: replaces only this source's rows."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, re, pgdb
SRC = "model_card_tables"
db = pgdb.connect(sys.argv[1], timeout=900); flt = sys.argv[2] if len(sys.argv) > 2 else ""
db.execute("INSERT OR IGNORE INTO sources(name,base_url,priority,license,default_trust_tier,cost,notes) VALUES (?,?,?,?,?,?,?)",
           (SRC, "https://huggingface.co", 61, None, "C", "free",
            "Generic benchmark tables parsed from open models' own README (own column/row only); vendor-reported, vendor harness"))
sid = db.execute("SELECT id FROM sources WHERE name=?", (SRC,)).fetchone()[0]
if not flt: db.execute("DELETE FROM eval_results WHERE source_id=?", (sid,))
sq = lambda s: re.sub(r"[^a-z0-9.]", "", re.sub(r"<[^>]+>|\[([^\]]*)\]\([^)]*\)", r"\1", s).lower())
def num(c):
    c = re.sub(r"[*†‡,%]|<[^>]+>", "", c).strip()
    m = re.match(r"^-?\d+(?:\.\d+)?", c)
    if not m: return None, None
    p = re.search(r"\((-?\d+(?:\.\d+)?)\)", c)
    return float(m.group(0)), (p.group(1) if p else None)
SKIP = re.compile(r"param|context|layer|hidden|head|vocab|size|token|download|licen|epoch|learning|batch|precision|architecture|date|link|"
                  r"price|cost|latency|memory|gpu|speed|throughput|rank|stage|step|seq|dim|expert|compute|flops|%|percent|count|num|\\blr\\b|decay|beta|epsilon|budget|warmup|clip|dropout|seed", re.I)
HDR0 = re.compile(r"^(model|benchmark|task|eval|evals|category|dataset|metric|name|domain|setting|tasks?\s*/.*|)$", re.I)
def strip_md(s): return re.sub(r"\*|`|<[^>]+>", "", re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", s)).strip()
def tags(s):
    s = s.lower()
    return (bool(re.search(r"base|pretrain", s)), bool(re.search(r"instruct|chat|\bit\b|-it|sft|think|rl|dpo", s)))
def match(label, own):
    """label names the own model? own = squashed repo basename"""
    l = sq(label)
    if len(l) < 4: return 0
    if tags(label)[0] != tags(own_raw)[0] and (tags(label)[0] or tags(own_raw)[0]): return 0
    if tags(label)[1] != tags(own_raw)[1] and (tags(label)[1] or tags(own_raw)[1]): return 0
    if l == own: return 3
    if l in own or own in l:
        # sizes must agree: every size token (e.g. 8b, 1.5b) in the label is in the own name
        sz = re.findall(r"\d+(?:\.\d+)?[bm]\b", strip_md(label).lower().replace(" ", ""))
        osz = re.findall(r"\d+(?:\.\d+)?[bm]\b", own)
        if osz and not sz: return 0                         # "DeepSeek R1" is not "DeepSeek-R1-Distill-Qwen-7B"
        return 2 if all(z in own for z in sz) else 0
    return 0
def bench(name, metric):
    r = db.execute("SELECT id FROM benchmarks WHERE lower(name)=lower(?) AND subset IS NULL ORDER BY version IS NULL DESC, id LIMIT 1", (name,)).fetchone() \
        or db.execute("SELECT b.id FROM benchmark_aliases a JOIN benchmarks b ON b.id=a.benchmark_id WHERE lower(a.alias)=lower(?) ORDER BY b.id LIMIT 1", (name,)).fetchone()
    if r: return r[0]
    db.execute("INSERT INTO benchmarks(name,default_metric) VALUES (?,?)", (name, metric)); return db.execute("SELECT last_insert_rowid()").fetchone()[0]
done = {m for (m,) in db.execute("SELECT DISTINCT model_id FROM eval_results e JOIN sources s ON s.id=e.source_id WHERE s.name='model_card_readme'")}
q = """SELECT e.model_id, m.slug, e.external_id, r.id, r.payload FROM raw_imports r JOIN external_ids e ON r.external_id=e.external_id||'#README.md'
       JOIN models m ON m.id=e.model_id WHERE m.access_type LIKE 'open%' AND m.slug LIKE ?"""
total = nm = 0
for mid, slug, repo, rid, payload in db.execute(q, (f"%{flt}%",)).fetchall():
    if mid in done: continue
    try: text = json.loads(payload)
    except Exception: text = payload
    own_raw = repo.split("/")[-1]; own = sq(own_raw)
    lines = text.split("\n"); out = {}; i = 0; section = ""
    def put(bn, metric, v, par, lab, form, frac=False):
        key = (sq(bn), metric)
        if key in out: out[key] = None; return            # same benchmark twice in one card: ambiguous, drop
        out[key] = (bn, metric, v, par, lab, form, section, frac)
    while i < len(lines):
        if lines[i].startswith("#"): section = lines[i].lstrip("# ").strip()
        if lines[i].startswith("|") and i + 1 < len(lines) and re.match(r"^\|\s*:?-{2,}", lines[i + 1]):
            hdr = [c.strip() for c in lines[i].strip().strip("|").split("|")]; j = i + 2; rows = []
            while j < len(lines) and lines[j].startswith("|"): rows.append([c.strip() for c in lines[j].strip().strip("|").split("|")]); j += 1
            i = j
            sc = [(match(h, own), k) for k, h in enumerate(hdr) if k]
            sc = [(s, k) for s, k in sc if s]
            if sc:                                              # form A
                best = max(s for s, _ in sc); ks = [k for s, k in sc if s == best]
                if len(ks) != 1: continue
                c = ks[0]
                bcol = max([k for k in range(c) if all(num(r[k])[0] is None for r in rows if len(r) > k)] or [0])
                vs = [num(r[c])[0] for r in rows if len(r) > c and num(r[c])[0] is not None]
                frac = bool(vs) and max(vs) <= 1.0 and any(0 < x < 1 for x in vs)
                for r in rows:
                    if len(r) <= c: continue
                    v, par = num(r[c]); lab = strip_md(r[bcol])
                    if v is None or not lab or SKIP.search(lab) or not 0 <= v <= 100 or len(lab) > 60: continue
                    m = re.search(r"\(([^()]*)\)\s*$", lab)
                    base = re.sub(r"\s*\([^()]*\)\s*$", "", lab).strip() if m else lab
                    put(base, m.group(1) if m else None, v, par, hdr[c], "A", frac)
                continue
            hits = [r for r in rows if r and match(r[0], own)]  # form B
            if HDR0.match(strip_md(hdr[0])) and len(hits) == 1 and len(hdr) > 2:
                r = hits[0]
                if max(match(x[0], own) for x in hits) and sum(1 for x in rows if x and match(x[0], own) == match(r[0], own)) > 1: continue
                for k in range(1, min(len(hdr), len(r))):
                    v, par = num(r[k]); lab = strip_md(hdr[k])
                    if v is None or not lab or SKIP.search(lab) or not 0 <= v <= 100 or len(lab) > 60: continue
                    m = re.search(r"\(([^()]*)\)\s*$", lab)
                    put(re.sub(r"\s*\([^()]*\)\s*$", "", lab).strip() if m else lab, m.group(1) if m else None, v, par, r[0], "B")
            continue
        i += 1
    n = 0
    for val in out.values():
        if not val: continue
        bn, metric, v, par, lab, form, section, frac = val
        db.execute("""INSERT INTO eval_results(model_id,benchmark_id,metric,value,value_pct,eval_date,source_kind,trust_tier,source_id,origin,url,raw_model_label,notes,raw_import_id)
                      VALUES (?,?,?,?,?,date('now'),'self_reported','C',?,?,?,?,?,?)""",
                   (mid, bench(bn, metric), metric, v, v * 100 if frac else v, sid, "HF README table", f"https://huggingface.co/{repo}", lab,
                    f"README section: {section}; table form {form}" + (f"; second figure in cell: {par}" if par else ""), rid)); n += 1
    total += n; nm += bool(n)
    if flt or n: print(f"{slug}: {n}")
db.commit(); print("total", total, "models", nm)
