#!/usr/bin/env python3
"""Import free, independent software-engineering leaderboards into registry.db.

usage: python3 -I py/import_swe.py registry.db [--sources swebench,rebench,pro,aider,lcb] [--save DIR]

Sources (one `sources` row each, trust tier B):
  swebench-leaderboard   swebench.com data (SWE-bench/swe-bench.github.io leaderboards.json): Verified + Multilingual.
                         Rows by the bash-only mini-SWE-agent are run by the SWE-bench team -> source_kind independent_run;
                         other agent submissions -> leaderboard (verified = site's 'checked' flag). Agent goes to harness.
  swe-rebench            swe-rebench.com: continuously refreshed, decontaminated GitHub tasks, all models re-run by the board
                         (independent_run). Each model is scored on tasks created after its release (its own window, in notes);
                         rank/rank_of only among models sharing the same window. Subset = language (NULL = all languages).
  scale-swebench-pro     labs.scale.com SWE-Bench Pro public leaderboard (Scale AI).
  aider-polyglot         Aider-AI/aider polyglot_leaderboard.yml (pass_rate_2, edit format in harness).
  livecodebench-leaderboard  livecodebench.github.io performances_generation.json; value = mean pass@1 over all problems.
Only rows whose model label resolves to an existing registry model are stored (no models added); unreachable sources are
skipped. Reuses existing benchmark rows. Idempotent: only these sources' eval_results / raw_imports are deleted and re-inserted.
Conventions copied from import_benchmarks.py / import_tbench.py.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, hashlib, json, os, re, pgdb, statistics, urllib.request
from datetime import datetime, timezone

UA = {"User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36"}
EFFORTS = {"none", "minimal", "low", "medium", "high", "xhigh", "max", "unknown", "default"}
VARIANTS = {"base", "instruct", "thinking", "non-thinking", "chat", "fp8", "bf16"}
LABEL_FIX = {"inkling-small-2": "inkling-2-small", "inkling-mini-2": "inkling-2-mini"}

SOURCES = {
    "swebench": ("swebench-leaderboard", "https://www.swebench.com", 29, "B",
                 "SWE-bench team leaderboards (Verified, Multilingual). mini-SWE-agent (bash-only) rows are run by the board = independent_run; other agents are submissions (leaderboard)"),
    "rebench": ("swe-rebench", "https://swe-rebench.com", 29, "B",
                "Decontaminated, continuously refreshed GitHub tasks; board re-runs every model itself (independent_run). Per-model task window = tasks after release"),
    "pro": ("scale-swebench-pro", "https://labs.scale.com/leaderboard/swe_bench_pro_public", 29, "B",
            "Scale AI SWE-Bench Pro public-set leaderboard"),
    "aider": ("aider-polyglot", "https://aider.chat/docs/leaderboards/", 29, "B",
              "Aider polyglot leaderboard (yaml in Aider-AI/aider); pass_rate_2 = solved after one retry with test feedback"),
    "lcb": ("livecodebench-leaderboard", "https://livecodebench.github.io/leaderboard.html", 29, "B",
            "LiveCodeBench code-generation performances; value = mean pass@1 over all problems (all dates)"),
}


def fetch(url, tries=3):
    import time
    for i in range(tries):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
                return r.read().decode("utf-8")
        except Exception:
            if i == tries - 1:
                raise
            time.sleep(2 ** i * 2)


def norm(label):
    s = re.sub(r"[()\[\],*]", " ", label.lower().strip())
    s = re.sub(r"[\s_/]+", "-", s)
    return re.sub(r"-+", "-", s).strip("-")


class Registry:
    def __init__(self, db, sid):
        self.db, self.sid = db, sid
        self.slugs = {sl: mid for mid, sl in db.execute("SELECT id, slug FROM models")}
        self.release = {i: d for i, d in db.execute("SELECT id, release_date FROM models WHERE release_date IS NOT NULL")}
        self.matched, self.unmatched = set(), set()

    def resolve(self, label, effort=None):
        n = norm(label)
        n = LABEL_FIX.get(n, n)
        if not any(n.startswith(sl) for sl in self.slugs):
            n = re.sub(r"^([a-z]+)-(\d)", r"\1\2", n)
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
        mid = None
        if ck and f"{core}-{ck}" in self.slugs:
            mid, ck = self.slugs[f"{core}-{ck}"], None
        elif core in self.slugs:
            mid = self.slugs[core]
            rel = self.release.get(mid)
            if ck and rel and ck == rel[5:7] + rel[8:10]:
                ck = None
        if mid is None:
            self.unmatched.add(label)
            return None
        self.matched.add(mid)
        alias = f"{label}_{effort}" if effort else label
        self.db.execute("INSERT OR REPLACE INTO model_aliases VALUES (?,?,?,?,?,?)", (self.sid, alias, mid, ck, eff, var))
        return mid, ck, eff, var

    def bench(self, alias, name, version=None, subset=None, **meta):
        row = self.db.execute("SELECT id FROM benchmarks WHERE name=? AND version IS ? AND subset IS ?", (name, version, subset)).fetchone()
        if not row:
            cols = ["name", "version", "subset"] + list(meta)
            self.db.execute(f"INSERT INTO benchmarks({','.join(cols)}) VALUES ({','.join('?'*len(cols))})",
                            [name, version, subset] + list(meta.values()))
            row = self.db.execute("SELECT last_insert_rowid()").fetchone()
        self.db.execute("INSERT OR REPLACE INTO benchmark_aliases VALUES (?,?,?)", (self.sid, alias, row[0]))
        return row[0]

    def raw(self, ext_id, payload):
        body = payload if isinstance(payload, str) else json.dumps(payload, sort_keys=True)
        h = hashlib.sha256(body.encode()).hexdigest()
        self.db.execute("INSERT OR IGNORE INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES (?,?,?,?)",
                        (self.sid, ext_id, body, h))
        return self.db.execute("SELECT id FROM raw_imports WHERE payload_sha256=? AND source_id=?", (h, self.sid)).fetchone()[0]

    def add(self, **r):
        r["source_id"] = self.sid
        cols = list(r)
        self.db.execute(f"INSERT INTO eval_results({','.join(cols)}) VALUES ({','.join('?'*len(cols))})", list(r.values()))


def rank_all(vals):
    s = sorted((v for v in vals if v is not None), reverse=True)
    return [s.index(v) + 1 if v is not None else None for v in vals], len(s)


def fm(x, d=1):
    return f"{x:.{d}f}" if x is not None else "?"


def day(ms):
    return datetime.fromtimestamp(ms / 1000, timezone.utc).strftime("%Y-%m-%d")


# ───────────── swebench.com
def run_swebench(R, save):
    url = "https://raw.githubusercontent.com/SWE-bench/swe-bench.github.io/master/data/leaderboards.json"
    txt = fetch(url); save("swebench_leaderboards.json", txt)
    boards = {b["name"]: b["results"] for b in json.loads(txt)["leaderboards"]}
    n = 0
    for bname, canon, alias in (("Verified", "SWE-bench/SWE-bench_Verified", "swebench.com/Verified"),
                                ("Multilingual", "SWE-bench/SWE-bench_Multilingual", "swebench.com/Multilingual")):
        rows = boards.get(bname, [])
        slim = [{k: v for k, v in r.items() if k not in ("per_instance_details", "logo")} for r in rows]
        raw_id = R.raw(f"leaderboards.json#{bname}", slim)
        bid = R.bench(alias, canon, None, None, default_metric="% resolved", category="coding", scale=100,
                      url="https://www.swebench.com")
        ranks, of = rank_all([r["resolved"] for r in rows])
        for r, k in zip(rows, ranks):
            hit = R.resolve(r["model_display"], r.get("reasoning_effort"))
            if not hit:
                continue
            mid, ck, eff, var = hit
            bash = (r.get("agent") or "").lower().startswith("mini-swe-agent")
            R.add(model_id=mid, benchmark_id=bid, metric="% resolved", value=r["resolved"], value_pct=r["resolved"], rank=k, rank_of=of,
                  checkpoint=ck, variant=var, reasoning_effort=eff, harness=r.get("agent"), mean_cost_usd=r.get("instance_cost"),
                  eval_date=r.get("date"), source_kind="independent_run" if bash else "leaderboard", trust_tier="B",
                  verified=int(bool(r.get("checked"))), origin=f"SWE-bench {bname} leaderboard" + (" (bash-only)" if bash else ""),
                  url="https://www.swebench.com", log_url=r.get("logs"), raw_model_label=r["model_display"],
                  notes=f"entry={r['name']}; agent_org={r.get('agent_org')}; folder={r['folder']}", raw_import_id=raw_id)
            n += 1
    return n


# ───────────── SWE-rebench
def run_rebench(R, save):
    html = fetch("https://swe-rebench.com/"); save("swe_rebench.html", html)
    chunks = re.findall(r'self\.__next_f\.push\(\[1,"((?:[^"\\]|\\.)*)"\]\)', html)
    f = "".join(json.loads('"' + c + '"') for c in chunks)
    dec = json.JSONDecoder()
    ents = [dec.raw_decode(f[m.start():])[0] for m in re.finditer(r'\{"modelId":', f)]
    ents = [e for e in ents if "rangeStats" in e]
    keyof = lambda e: f"{e['taskRangeTimestamp']['from']}:{e['taskRangeTimestamp']['to']}"
    resolved = lambda e, lang="all": e["rangeStats"].get(lang, {}).get(keyof(e), {}).get("resolvedRate")
    # per window group rank among models sharing that window
    groups = {}
    for e in ents:
        if resolved(e) is not None:
            groups.setdefault(keyof(e), []).append(e)
    rk = {}
    for k, g in groups.items():
        for e, r in zip(g, rank_all([resolved(x) for x in g])[0]):
            rk[e["modelId"]] = (r, len(g))
    bid = R.bench("swe-rebench/leaderboard", "SWE-rebench", None, None, default_metric="% resolved", category="coding", scale=100,
                  url="https://swe-rebench.com")
    slim = [{**{k: v for k, v in e.items() if k != "rangeStats"},
             "stats": {lang: s.get(keyof(e)) for lang, s in e["rangeStats"].items()}} for e in ents]
    raw_id = R.raw("swe-rebench.com#leaderboard", slim)
    n = 0
    for e in ents:
        hit = R.resolve(e["modelName"])
        if not hit:
            continue
        mid, ck, eff, var = hit
        win = f"tasks {day(e['taskRangeTimestamp']['from'])}..{day(e['taskRangeTimestamp']['to'])}"
        for lang, s in e["rangeStats"].items():
            st = s.get(keyof(e))
            if not st or not st.get("resolvedRate"):
                continue
            is_all = lang == "all"
            R.add(model_id=mid, benchmark_id=bid, subset=None if is_all else lang, metric="% resolved", value=st["resolvedRate"],
                  value_pct=st["resolvedRate"], stderr=st.get("sem"), ci95=1.96 * st["sem"] if st.get("sem") is not None else None,
                  rank=rk[e["modelId"]][0] if is_all and e["modelId"] in rk else None,
                  rank_of=rk[e["modelId"]][1] if is_all and e["modelId"] in rk else None,
                  checkpoint=ck, variant=var, reasoning_effort=eff, harness=f"swe-rebench-{e.get('agentVersion')}",
                  mean_cost_usd=st.get("instanceCosts"), eval_date=day(e["taskRangeTimestamp"]["to"]),
                  source_kind="independent_run", trust_tier="B", verified=None, origin="SWE-rebench leaderboard",
                  url="https://swe-rebench.com", raw_model_label=e["modelName"],
                  notes=f"{win}; pass@N={fm(st.get('passN'))}%; tokens/instance={fm(st.get('totalTokenUsage'), 0)}; cached={fm(st.get('cachedTokenPercentage'), 0)}%; release={e['release']['date']}",
                  raw_import_id=raw_id)
            n += 1
    return n


# ───────────── Scale SWE-Bench Pro
def run_pro(R, save):
    html = fetch("https://labs.scale.com/leaderboard/swe_bench_pro_public"); save("scale_swe_bench_pro.html", html)
    chunks = re.findall(r'self\.__next_f\.push\(\[1,"((?:[^"\\]|\\.)*)"\]\)', html)
    f = "".join(json.loads('"' + c + '"') for c in chunks)
    i = f.index('"variants":[')
    variants, _ = json.JSONDecoder().raw_decode(f[i + len('"variants":'):])
    pub = next(v for v in variants if v["key"] == "public")
    raw_id = R.raw("labs.scale.com/leaderboard/swe_bench_pro#public", pub)
    bid = R.bench("scale/swe_bench_pro_public", "SWE-bench Pro", None, None, default_metric="% resolved", category="coding", scale=100,
                  url="https://labs.scale.com/leaderboard/swe_bench_pro_public")
    n = 0; of = len(pub["entries"])
    for e in pub["entries"]:
        hit = R.resolve(e["model"])
        if not hit:
            continue
        mid, ck, eff, var = hit
        R.add(model_id=mid, benchmark_id=bid, metric="% resolved", value=e["score"], value_pct=e["score"], ci95=e.get("confidenceInterval_upper"),
              rank=e["rank"], rank_of=of, checkpoint=ck, variant=var, reasoning_effort=eff, eval_date=(e.get("createdAt") or "")[:10] or None,
              source_kind="leaderboard", trust_tier="B", verified=None, origin="Scale AI SWE-Bench Pro (public set)",
              url="https://labs.scale.com/leaderboard/swe_bench_pro_public", raw_model_label=e["model"],
              notes=f"company={e.get('company')}; contamination={e.get('contaminationMessage') or None}", raw_import_id=raw_id)
        n += 1
    return n


# ───────────── Aider polyglot
def parse_yaml_list(txt):
    out, cur = [], None
    for line in txt.splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        m = re.match(r"^- (\w+):\s*(.*)$", line)
        if m:
            cur = {}; out.append(cur)
        else:
            m = re.match(r"^\s+(\w+):\s*(.*)$", line)
        if m and cur is not None:
            v = m.group(2).strip().strip("'\"")
            try:
                v = float(v) if re.fullmatch(r"-?\d+\.\d*|-?\.\d+", v) else int(v) if re.fullmatch(r"-?\d+", v) else v
            except ValueError:
                pass
            cur[m.group(1)] = v
    return out


def run_aider(R, save):
    txt = fetch("https://raw.githubusercontent.com/Aider-AI/aider/main/aider/website/_data/polyglot_leaderboard.yml")
    save("aider_polyglot_leaderboard.yml", txt)
    rows = parse_yaml_list(txt)
    raw_id = R.raw("polyglot_leaderboard.yml", rows)
    bid = R.bench("aider/polyglot_leaderboard.yml", "Aider polyglot", None, None, default_metric="pass_rate_2 (%)", category="coding",
                  scale=100, url="https://aider.chat/docs/leaderboards/")
    ranks, of = rank_all([r.get("pass_rate_2") for r in rows])
    n = 0
    for r, k in zip(rows, ranks):
        hit = R.resolve(str(r["model"]))
        if not hit:
            continue
        mid, ck, eff, var = hit
        harness = "aider:" + str(r.get("edit_format")) + (f"+editor={r['editor_model']}" if r.get("editor_model") else "")
        tc = r.get("test_cases")
        R.add(model_id=mid, benchmark_id=bid, metric="pass_rate_2 (%)", value=r["pass_rate_2"], value_pct=r["pass_rate_2"], n_runs=tc,
              rank=k, rank_of=of, checkpoint=ck, variant=var, reasoning_effort=eff, harness=harness,
              mean_cost_usd=(r["total_cost"] / tc) if r.get("total_cost") and tc else None, eval_date=str(r.get("date")) if r.get("date") else None,
              source_kind="leaderboard", trust_tier="B", verified=None, origin="Aider polyglot leaderboard",
              url="https://aider.chat/docs/leaderboards/", raw_model_label=str(r["model"]),
              notes=f"n_cases={tc}; pass_rate_1={r.get('pass_rate_1')}; well_formed={r.get('percent_cases_well_formed')}%; aider {r.get('versions')}; {r.get('command')}",
              raw_import_id=raw_id)
        n += 1
    return n


# ───────────── LiveCodeBench
def run_lcb(R, save):
    txt = fetch("https://livecodebench.github.io/performances_generation.json"); save("lcb_performances_generation.json", txt)
    j = json.loads(txt)
    by = {}
    for p in j["performances"]:
        if p.get("pass@1") is not None:
            by.setdefault(p["model"], []).append(p)
    agg = {m: {"pass@1": statistics.mean(x["pass@1"] for x in ps), "n": len(ps), "last": max(x["date"] for x in ps),
               "first": min(x["date"] for x in ps)} for m, ps in by.items()}
    raw_id = R.raw("performances_generation.json#aggregate", agg)
    bid = R.bench("livecodebench/code_generation", "LiveCodeBench", None, None, default_metric="pass@1 (%)", category="coding",
                  scale=100, url="https://livecodebench.github.io/leaderboard.html")
    names = list(agg); ranks, of = rank_all([agg[m]["pass@1"] for m in names])
    n = 0
    for m, k in zip(names, ranks):
        hit = R.resolve(m)
        if not hit:
            continue
        mid, ck, eff, var = hit; a = agg[m]
        R.add(model_id=mid, benchmark_id=bid, metric="pass@1 (%)", value=a["pass@1"], value_pct=a["pass@1"], n_runs=None, rank=k, rank_of=of,
              checkpoint=ck, variant=var, reasoning_effort=eff, eval_date=day(a["last"]), source_kind="leaderboard", trust_tier="B",
              verified=None, origin="LiveCodeBench leaderboard (code generation)", url="https://livecodebench.github.io/leaderboard.html",
              raw_model_label=m, notes=f"mean over {a['n']} problems dated {day(a['first'])}..{day(a['last'])} (unweighted by platform/difficulty)",
              raw_import_id=raw_id)
        n += 1
    return n


RUN = {"swebench": run_swebench, "rebench": run_rebench, "pro": run_pro, "aider": run_aider, "lcb": run_lcb}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("db"); ap.add_argument("--sources", default=",".join(RUN)); ap.add_argument("--save", help="dir to save raw pages")
    a = ap.parse_args()
    if a.save:
        os.makedirs(a.save, exist_ok=True)
    save = lambda name, txt: a.save and open(os.path.join(a.save, name), "w", encoding="utf-8").write(txt)
    db = pgdb.connect(a.db, timeout=900)
    for key in a.sources.split(","):
        name, base, prio, tier, notes = SOURCES[key]
        try:
            db.execute("INSERT OR IGNORE INTO sources(name, base_url, priority, license, default_trust_tier, cost, notes) VALUES (?,?,?,?,?,?,?)",
                       (name, base, prio, None, tier, "free", notes))
            sid = db.execute("SELECT id FROM sources WHERE name=?", (name,)).fetchone()[0]
            R = Registry(db, sid)
            db.execute("SAVEPOINT s")
            db.execute("DELETE FROM eval_results WHERE source_id=?", (sid,))
            db.execute("DELETE FROM raw_imports WHERE source_id=?", (sid,))
            n = RUN[key](R, save)
            db.execute("RELEASE s"); db.commit()
            print(f"{name}: {n} results, {len(R.matched)} models; unmatched labels: {len(R.unmatched)}")
        except Exception as e:                       # unreachable / format change: keep previous rows
            db.execute("ROLLBACK TO s") if db.in_transaction else None
            db.commit()
            print(f"{name}: SKIPPED ({type(e).__name__}: {e})")


if __name__ == "__main__":
    main()
