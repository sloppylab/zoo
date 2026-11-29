#!/usr/bin/env python3
"""Parse benchmark tables in each model's own HF README (stored in raw_imports as '<repo>#README.md') -> eval_results.
usage: python3 -I py/import_readme.py registry.db [slug-substring]
Source 'model_card_readme': tier C, self_reported (vendor numbers, vendor harness). Only the column that belongs to the card's own model is taken
(competitor columns are NOT imported); '-Base' columns are skipped. Idempotent: replaces only this source's rows."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys, re, json
db = pgdb.connect(sys.argv[1], timeout=900); flt = sys.argv[2] if len(sys.argv) > 2 else ""
SRC = "model_card_readme"
db.execute("INSERT OR IGNORE INTO sources(name,base_url,priority,license,default_trust_tier,cost,notes) VALUES (?,?,?,?,?,?,?)",
           (SRC, "https://huggingface.co", 60, None, "C", "free", "Benchmark tables parsed from the model's own README; vendor-reported"))
sid = db.execute("SELECT id FROM sources WHERE name=?", (SRC,)).fetchone()[0]
if not flt: db.execute("DELETE FROM eval_results WHERE source_id=?", (sid,))
ALIAS = {"hle w/o tools": "Humanity's Last Exam", "hle": "Humanity's Last Exam", "agents’ last exam": "Agent's Last Exam", "automation-bench v1.0.6": "AutomationBench", "automation-bench": "AutomationBench", "gpqa": "GPQA diamond", "gpqa diamond": "GPQA diamond"}
squash = lambda s: re.sub(r"[^a-z0-9.]", "", s.lower())
num = lambda c: (lambda m: float(m.group(0)) if m else None)(re.search(r"-?\d+(?:\.\d+)?", re.sub(r"[*†‡,]", "", c)))
def bench(name, ver, metric):
    r = db.execute("SELECT id FROM benchmarks WHERE lower(name)=lower(?) AND version IS ? AND subset IS NULL", (name, ver)).fetchone() \
        or (db.execute("SELECT id FROM benchmarks WHERE lower(name)=lower(?) AND version IS NULL AND subset IS NULL", (f"{name} {ver}",)).fetchone() if ver else None)
    if r: return r[0]
    db.execute("INSERT INTO benchmarks(name,version,default_metric) VALUES (?,?,?)", (name, ver, metric)); return db.execute("SELECT last_insert_rowid()").fetchone()[0]
total = 0
q = """SELECT e.model_id, m.slug, r.id, r.payload FROM raw_imports r JOIN external_ids e ON r.external_id=e.external_id||'#README.md' JOIN models m ON m.id=e.model_id WHERE m.slug LIKE ?"""
for mid, slug, rid, payload in db.execute(q, (f"%{flt}%",)).fetchall():
    try: text = json.loads(payload)
    except Exception: text = payload
    key = squash(re.sub(r"^(deepseek|qwen|kimi|glm|minimax)-?", "", slug))          # 'v4.1-flash' -> 'v4.1flash'
    eff = "max" if re.search(r"max(imum)?\s+(reasoning\s+)?effort|reasoning_effort\s*=\s*100", text, re.I) else None
    lines = text.split("\n"); n = 0; i = 0; section = ""
    while i < len(lines):
        if lines[i].startswith("#"): section = lines[i].lstrip("# ").strip()
        if lines[i].startswith("|") and i + 1 < len(lines) and re.match(r"^\|\s*:?-{2,}", lines[i + 1]):
            hdr = [c.strip() for c in lines[i].strip().strip("|").split("|")]; j = i + 2; rows = []
            while j < len(lines) and lines[j].startswith("|"): rows.append([c.strip() for c in lines[j].strip().strip("|").split("|")]); j += 1
            cols = [k for k, h in enumerate(hdr) if k and key and key in squash(h) and "base" not in h.lower() and (slug.endswith("-1017") or not re.search(r"\d{4}$", squash(h)) or key in squash(h))]
            if rows and "enchmark" in hdr[0] and cols:
                c = cols[-1] if len(cols) == 1 or not any(squash(hdr[k]).endswith(key) for k in cols) else [k for k in cols if squash(hdr[k]).endswith(key)][-1]
                for row in rows:
                    if len(row) <= c or row[0].startswith("**") and not row[c].strip("*—- "): continue
                    v = num(row[c]) if row[c].strip("*—- ") else None
                    if v is None or row[0].startswith("# "): continue
                    label = re.sub(r"\*", "", row[0]); m = re.search(r"\(([^()]*)\)\s*$", label); metric = m.group(1) if m else None
                    if metric and re.search(r'w/\s*o?\s*tools', metric, re.I): label, metric = re.sub(r'\(([^()]*)\)\s*$', r'\1', label), None
                    base = re.sub(r"\s*\([^()]*\)\s*$", "", label).strip(); tools = int(bool(re.search(r"w/\s*tools", base, re.I))); base = re.sub(r"\s*w/\s*tools", "", base, flags=re.I).strip()
                    base = ALIAS.get(base.lower().replace("’", "'") if base.lower() not in ALIAS else base.lower(), base); vm = re.search(r"^(.*?)\s+v?(\d+(?:\.\d+)+)$", base); name, ver = (vm.group(1), vm.group(2)) if vm else (base, None)
                    name = name + " (w/ tools)" if tools else name
                    pct = v if 0 <= v <= 100 and not (metric and re.search(r"rating|elo", metric, re.I)) else None
                    bid = bench(name, ver, metric)
                    db.execute("""INSERT INTO eval_results(model_id,benchmark_id,metric,value,value_pct,reasoning_effort,tools,eval_date,source_kind,trust_tier,source_id,origin,url,raw_model_label,notes,raw_import_id)
                                  VALUES (?,?,?,?,?,?,?,date('now'),'self_reported','C',?,?,?,?,?,?)""",
                               (mid, bid, metric, v, pct, eff, tools, sid, "HF README", f"https://huggingface.co/{slug}", hdr[c], f"README section: {section}", rid)); n += 1
            i = j; continue
        i += 1
    total += n; print(f"{slug}: {n}") if n or flt else None
# FKs are only added after the build (pg_swap.sh), so ON DELETE CASCADE has not fired yet: delete the child rows ourselves
_gone = "SELECT id FROM benchmarks WHERE id NOT IN (SELECT benchmark_id FROM eval_results WHERE benchmark_id IS NOT NULL) AND id NOT IN (SELECT benchmark_id FROM benchmark_aliases WHERE benchmark_id IS NOT NULL) AND id>=420"
for t in ("benchmark_info", "benchmark_links", "benchmark_run_methods", "benchmark_specs", "benchmark_datasets", "benchmark_languages"):
    db.execute(f"DELETE FROM {t} WHERE benchmark_id IN ({_gone})")
db.execute(f"DELETE FROM benchmarks WHERE id IN ({_gone})")
db.commit(); print("total", total)
