#!/usr/bin/env python3
"""Import benchmark scores from llm-stats.com (aggregator; mostly vendor self-reported -> trust tier C).

usage: python3 -I py/import_llmstats.py registry.db

Source: server-rendered Next.js pages https://llm-stats.com/models/<id> (flight data holds modelData.benchmarks[]).
Model ids come from /sitemap/models.xml; only ids resolving to a registry model are fetched.
Per row: self_reported=true -> source_kind self_reported / tier C; self_reported=false with evaluated_by
(third-party, e.g. Ramp) -> source_kind leaderboard / tier B. Conditions (reasoning effort, harness, tools) are parsed
from analysis_method. Idempotent: deletes and reinserts only this source's eval_results / raw_imports.
No model is added; unmatched ids are skipped. Per-benchmark ranks are not stored (site lists only ~10 neighbours).
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, hashlib, json, re, pgdb, sys, time, urllib.error, urllib.request

BASE = "https://llm-stats.com"
UA = {"User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36"}
SRC = "llm-stats"
EFFORTS = {"none", "minimal", "low", "medium", "high", "xhigh", "max", "unknown", "default"}
VARIANTS = {"base", "instruct", "thinking", "non-thinking", "chat", "fp8", "bf16", "it"}
# llm-stats id -> registry slug where the spellings differ
ID_ALIAS = {
    "nemotron-3-super-120b-a12b": "nvidia-nemotron-3-super-120b-a12b-bf16",
    "nemotron-3-ultra-550b-a55b": "nvidia-nemotron-3-ultra-550b-a55b-bf16",
    "aion-1.0-instruct": "aion-1.0-instruct-2.3b",
}
# llm-stats benchmark_id -> (existing/canonical benchmark name, version)
CANON = {
    "gpqa": ("GPQA diamond", None),
    "swe-bench-pro": ("SWE-bench Pro", None),
    "swe-bench-verified": ("swe bench verified", None),
    "swe-bench-multilingual": ("SWE-bench/SWE-bench_Multilingual", None),
    "swe-bench-multimodal": ("SWE-bench/SWE-bench_Multimodal", None),
    "terminal-bench-2.0": ("Terminal-Bench", "2.0"),
    "terminal-bench-2.1": ("Terminal-Bench", "2.1"),
    "terminal-bench-3.0": ("Terminal-Bench", "3.0"),
    "terminal-bench-4.0": ("Terminal-Bench", "4.0"),
    "deepswe": ("DeepSWE", None),
    "deepswe-1.1": ("DeepSWE", "1.1"),
    "mmlu-pro": ("TIGER-Lab/MMLU-Pro", None),
    "mmmu-pro": ("MMMU/MMMU_Pro", None),
    "claw-eval": ("claw-eval/Claw-Eval", None),
    "yc-bench": ("collinear-ai/yc-bench", None),
    "ifbench": ("allenai/IFBench_test", None),
    "toolathlon": ("hkust-nlp/Toolathlon", None),
    "agents-last-exam": ("agents-last-exam/agents-last-exam", None),
    "screenspot-pro": ("likaixin/ScreenSpot-Pro", None),
    "arc-agi-v2": ("ARC-AGI-2", None),
    "apex-agents": ("APEX-Agents", None),
    "simpleqa-verified": ("SimpleQA Verified", None),
    "hmmt-feb-26": ("MathArena/hmmt_feb_2026", None),
    "aime-2026": ("AIME 2026", None),
    "humanity's-last-exam": ("Humanity's Last Exam", None),
    "humanity's-last-exam-(no-tools,-text-only)": ("Humanity's Last Exam", None),
    "humanity's-last-exam-(with-tools)": ("Humanity's Last Exam", None),
    "humanity's-last-exam-(with-tools,-text-only)": ("Humanity's Last Exam", None),
}


def get(url, tries=4):
    for i in range(tries):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
                return r.read().decode("utf-8", "replace")
        except (urllib.error.HTTPError, urllib.error.URLError, OSError) as e:
            code = getattr(e, "code", None)
            if code == 404:
                return None
            if i == tries - 1 or (code is not None and code < 500 and code != 429):
                raise
            time.sleep(2 ** i * 2)


def norm(label):
    s = label.lower().strip()
    s = re.sub(r"[()\[\],]", " ", s)
    s = re.sub(r"[\s_/]+", "-", s)
    return re.sub(r"-+", "-", s).strip("-")


def flat(s):
    return re.sub(r"[^a-z0-9]", "", s.lower())


def flight(html):
    parts = re.findall(r'self\.__next_f\.push\(\[1,"((?:[^"\\]|\\.)*)"\]\)', html)
    return "".join(json.loads('"' + p + '"') for p in parts)


def model_data(html):
    t = flight(html)
    i = t.find('"modelData":')
    return json.JSONDecoder().raw_decode(t[i + 12:])[0] if i >= 0 else None


class Registry:
    def __init__(self, db):
        self.db = db
        self.slugs = {sl: mid for mid, sl in db.execute("SELECT id, slug FROM models")}
        self.src = {n: i for i, n in db.execute("SELECT id, name FROM sources")}
        self.release = {i: d for i, d in db.execute("SELECT id, release_date FROM models WHERE release_date IS NOT NULL")}
        self.bnames = {}
        for i, n, v, s in db.execute("SELECT id, name, version, subset FROM benchmarks"):
            if v is None and s is None:
                self.bnames.setdefault(flat(n), n)

    def resolve(self, label, effort=None):
        n = ID_ALIAS.get(norm(label), norm(label))
        if n in self.slugs:
            return self.slugs[n], None, effort, None
        core, ck, eff, var = [], None, effort, None
        for tok in n.split("-"):
            if tok.isdigit() and len(tok) in (4, 8):
                ck = tok[-4:]
            elif tok in EFFORTS:
                eff = eff or tok
            elif tok in VARIANTS:
                var = tok
            else:
                core.append(tok)
        core = "-".join(core)
        core = ID_ALIAS.get(core, core)
        mid = None
        if ck and f"{core}-{ck}" in self.slugs:
            mid, ck = self.slugs[f"{core}-{ck}"], None
        elif core in self.slugs:
            mid = self.slugs[core]
            rel = self.release.get(mid)
            if ck and rel and ck == rel[5:7] + rel[8:10]:
                ck = None
        return (mid, ck, eff, var) if mid else None

    def bench(self, bid, name, meta):
        cname, ver = CANON.get(bid, (None, None))
        if cname is None:
            cname = self.bnames.get(flat(name), name)       # case/punctuation-insensitive match to existing rows
        row = self.db.execute("SELECT id FROM benchmarks WHERE name=? AND version IS ? AND subset IS NULL", (cname, ver)).fetchone()
        if not row:
            self.db.execute("INSERT INTO benchmarks(name, version, default_metric, category, url) VALUES (?,?,?,?,?)",
                            (cname, ver, "score", meta, f"{BASE}/benchmarks/{bid}"))
            row = self.db.execute("SELECT last_insert_rowid()").fetchone()
        self.db.execute("INSERT OR REPLACE INTO benchmark_aliases VALUES (?,?,?)", (self.src[SRC], bid, row[0]))
        return row[0]

    def raw(self, ext_id, payload):
        body = json.dumps(payload, sort_keys=True)
        h = hashlib.sha256(body.encode()).hexdigest()
        self.db.execute("INSERT OR IGNORE INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES (?,?,?,?)",
                        (self.src[SRC], ext_id, body, h))
        return self.db.execute("SELECT id FROM raw_imports WHERE payload_sha256=? AND source_id=?", (h, self.src[SRC])).fetchone()[0]


def conditions(am, bname):
    t = (am or "")
    eff = None
    m = (re.search(r"\b(none|minimal|low|medium|high|xhigh|max)\s+(?:reasoning|effort|thinking)", t, re.I)
         or re.search(r"(?:reasoning|effort|thinking)[-_ ](?:effort[ =:]*)?(none|minimal|low|medium|high|xhigh|max)\b", t, re.I)
         or re.search(r"run as [\w.]+(?:-[\w.]+)*-(none|minimal|low|medium|high|xhigh|max)\b", t, re.I))
    if m:
        eff = m.group(1).lower()
    harness = None
    m = re.search(r"\b(mini[- ]swe[- ]agent|openhands|stirrup|terminus[- ]?\d*|claude[- ]code|kimi[- ]?code|codex|openclaw|swe[- ]agent|"
                  r"pi v[\d.]+ harness|in pi\b)", t, re.I)
    if m:
        harness = re.sub(r"[\s-]+", "_", m.group(1).strip().lower())
        harness = "pi" if harness.startswith(("pi_", "in_pi")) else harness.replace("kimicode", "kimi_code").rstrip("_")
    else:
        m = re.search(r"harness[=:]\s*([\w.-]+)", t, re.I) or re.search(r"\b([A-Za-z][\w.-]+) harness", t)
        if m and m.group(1).lower() not in {"the", "a", "an", "no", "same", "official", "own", "bash-only", "same-harness", "vendor", "deepseek", "swe-bench", "swe_bench", "custom", "agent", "scaffold"}:
            harness = re.sub(r"[\s-]+", "_", m.group(1).strip().lower())
    tools = None
    nm = bname.lower()
    if re.search(r"\b(no|without) tools?\b", t + " " + nm, re.I):
        tools = 0
    elif re.search(r"\b(with|w/) tools?\b|tool[- ]augmented", t + " " + nm, re.I):
        tools = 1
    judge = None
    m = re.search(r"judged by ([\w.-]+)", t, re.I)
    if m:
        judge = m.group(1)
    metric = "score"
    m = re.search(r"\b(pass@\d+|avg@\d+|mean@\d+|accuracy|elo)\b", t, re.I)
    if m:
        metric = m.group(1).lower()
    return eff, harness, tools, judge, metric


def pct(b):
    s, mx, ns = b.get("score"), b.get("max_score"), b.get("normalized_score")
    if s is None:
        return None
    if mx == 1:
        return s * 100 if 0 <= s <= 1 else None
    if mx == 100:
        if s > 1:
            return s
        return ns * 100 if ns is not None and 0 <= ns <= 1 else None    # site stores some 0-100 scores as fractions
    return None


def main():
    ap = argparse.ArgumentParser(); ap.add_argument("db"); a = ap.parse_args()
    db = pgdb.connect(a.db, timeout=900)
    R = Registry(db)
    sm = get(f"{BASE}/sitemap/models.xml")
    ids = sorted(set(re.findall(rf"<loc>{BASE}/models/([^<]+)</loc>", sm)))
    # priority: inkling*, deepseek-v4*, then the rest
    ids.sort(key=lambda i: (0 if i.startswith(("inkling", "deepseek-v4")) else 1, i))
    pages = {}; unmatched = []
    for lid in ids:                               # network phase first: no DB write lock held while fetching
        if not R.resolve(lid):
            unmatched.append(lid); continue
        html = get(f"{BASE}/models/{lid}")
        md = html and model_data(html)
        if md:
            pages[lid] = md
        else:
            print(f"  no data: {lid}")
        time.sleep(0.3)
    db.execute("INSERT OR IGNORE INTO sources(name, base_url, priority, license, default_trust_tier, cost, notes) VALUES (?,?,?,?,?,?,?)",
               (SRC, BASE, 36, None, "C", "free",
                "Aggregator; mostly vendor self-reported (tier C). Rows with self_reported=false and evaluated_by => third party (tier B)"))
    sid = db.execute("SELECT id FROM sources WHERE name=?", (SRC,)).fetchone()[0]
    R.src[SRC] = sid
    for t in ("eval_results", "raw_imports", "model_aliases", "benchmark_aliases"):
        db.execute(f"DELETE FROM {t} WHERE source_id=?", (sid,))
    n = 0; matched = {}
    for lid, md in pages.items():
        hit = R.resolve(lid)
        mid, ck, eff0, var = hit
        db.execute("INSERT OR REPLACE INTO model_aliases VALUES (?,?,?,?,?,?)", (sid, lid, mid, ck, eff0, var))
        payload = {k: md.get(k) for k in ("model_id", "name", "organization", "release_date", "sources", "benchmarks")}
        raw_id = R.raw(f"models/{lid}", payload)
        k = 0
        for b in md.get("benchmarks") or []:
            if b.get("score") is None:
                continue
            bid = R.bench(b["benchmark_id"], b["name"], (b.get("categories") or [None])[0])
            eff, harness, tools, judge, metric = conditions(b.get("analysis_method"), b["name"])
            ts = "text-only" if "text-only" in b["name"].lower() else None
            self_rep = bool(b.get("self_reported"))
            third = b.get("evaluated_by")
            notes = b.get("analysis_method") or ""
            if b.get("max_score") not in (1, None):
                notes += f" [max_score={b['max_score']}]"
            if b.get("verification_notes"):
                notes += f" [{b['verification_notes']}]"
            db.execute("""INSERT INTO eval_results(model_id,benchmark_id,subset,metric,value,value_pct,checkpoint,variant,reasoning_effort,
                          harness,tools,judge,eval_date,source_kind,trust_tier,verified,source_id,origin,url,raw_model_label,notes,raw_import_id)
                          VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
                       (mid, bid, ts, metric, b["score"], pct(b), ck, var, eff or eff0, harness, tools, judge,
                        (b.get("verification_date") or "")[:10] or None,
                        "self_reported" if self_rep else "leaderboard", "C" if self_rep else "B",
                        int(bool(b.get("verified"))), sid,
                        (b.get("self_reported_source") and ("vendor: " + b["self_reported_source"]) if self_rep else third) or "llm-stats",
                        f"{BASE}/models/{lid}", lid, notes.strip() or None, raw_id))
            k += 1
        matched[lid] = k; n += k
    db.commit()
    print(f"llm-stats: {n} results, {len(matched)} models matched")
    for l, k in matched.items(): print(f"  {l}: {k}")
    print(f"unmatched ids: {len(unmatched)}")


if __name__ == "__main__":
    main()
