#!/usr/bin/env python3
"""Import Open LLM Leaderboard results (HF, lm-eval-harness, single harness) for registry models.

usage: python3 -I py/import_openllm.py registry.db [--sources v2,v1]

  v2  HF dataset open-llm-leaderboard/contents (via datasets-server /rows, no token). Raw scores (0-1) are stored
      as the main rows; the leaderboard's normalized (baseline-subtracted, 0-100) scores go in subset 'normalized'.
  v1  HF dataset open-llm-leaderboard-old/results (per-model results_*.json, 2023-24 leaderboard: ARC 25, HellaSwag 10,
      MMLU 5 (mean of 57 subjects), TruthfulQA mc2 0, Winogrande 5, GSM8K 5). Several files per model are merged,
      newest file wins per task.
Models: HF repo id (external_ids/hf_config, case-insensitive) first; fallback Registry.resolve on the repo basename only
for orgs already in the registry and only when no variant/date token had to be stripped. Never creates models.
Idempotent: deletes this source's eval_results and reinserts. Neither dataset card declares a license -> sources.license NULL.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, json, os, re, pgdb, sys, time, urllib.parse, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from import_benchmarks import Registry, get, UA

ROWS = "https://datasets-server.huggingface.co/rows?dataset=open-llm-leaderboard/contents&config=default&split=train"
V2_URL = "https://huggingface.co/spaces/open-llm-leaderboard/open_llm_leaderboard"
OLD = "open-llm-leaderboard-old/results"
V2 = "open_llm_leaderboard_v2"; V1 = "open_llm_leaderboard_v1"
# (column prefix, canonical name, metric, n_shot, cot, category)
V2B = [("IFEval", "IFEval", "inst/prompt-level strict acc (avg)", 0, 0, "instruction_following"),
       ("BBH", "BBH", "acc_norm", 3, 0, "reasoning"),
       ("MATH Lvl 5", "MATH Level 5", "exact_match", 4, 1, "math"),
       ("GPQA", "GPQA", "acc_norm", 0, 0, "knowledge"),
       ("MUSR", "MuSR", "acc_norm", 0, 0, "reasoning"),
       ("MMLU-PRO", "MMLU-Pro", "acc", 5, 0, "knowledge")]


def ensure_sources(db):
    for name, url, prio, note in ((V2, "https://huggingface.co/datasets/open-llm-leaderboard/contents", 32,
              "Open LLM Leaderboard v2 (lm-eval-harness, one harness for all models; raw score + normalized under subset 'normalized'). Dataset card declares no license"),
             (V1, "https://huggingface.co/datasets/open-llm-leaderboard-old/results", 33,
              "Open LLM Leaderboard v1 archive (lm-eval-harness; 2023-24). Dataset card declares no license")):
        db.execute("INSERT OR IGNORE INTO sources(name,base_url,priority,license,default_trust_tier,cost,notes) VALUES (?,?,?,NULL,'B','free',?)",
                   (name, url, prio, note))


class Matcher:
    def __init__(self, R):
        self.R, self.hf = R, {}
        for mid, ext in R.db.execute("SELECT model_id, external_id FROM external_ids WHERE source_id=?", (R.src["hf_config"],)):
            self.hf[ext.lower()] = mid
        self.orgs = {e.split("/")[0] for e in self.hf if "/" in e}
        self.cache = {}

    def __call__(self, src, repo):
        key = repo.lower()
        if key in self.hf:
            return self.hf[key]
        if key not in self.cache:
            mid = None
            if "/" in repo and key.split("/")[0] in self.orgs:
                hit = self.R.resolve(src, repo.split("/")[-1])
                if hit and hit[1] is None and hit[3] is None:
                    mid = hit[0]
                elif hit:                                     # variant/date stripped -> not the same model; drop the alias
                    self.R.db.execute("DELETE FROM model_aliases WHERE source_id=? AND alias=?", (self.R.src[src], repo.split("/")[-1]))
            self.cache[key] = mid
        return self.cache[key]


def rank_table(rows, col):
    vals = sorted((r[col] for r in rows if r.get(col) is not None), reverse=True)
    return vals


def import_v2(R, match):
    sid = R.src[V2]; rows, off = [], 0
    while True:
        d = get(f"{ROWS}&offset={off}&length=100", tries=8); time.sleep(0.5)   # datasets-server rate limit
        rows += [x["row"] for x in d["rows"]]
        off += 100
        if off >= d["num_rows_total"]:
            break
    sets = {b[0]: rank_table(rows, b[0] + " Raw") for b in V2B}
    models, n = set(), 0
    for r in rows:
        mid = match(V2, r["fullname"])
        if not mid:
            continue
        models.add(mid)
        raw_id = R.raw(V2, r["eval_name"], r)
        url = f"https://huggingface.co/datasets/open-llm-leaderboard/{r['fullname'].replace('/', '__')}-details"
        for col, name, metric, shot, cot, cat in V2B:
            raw, nrm = r.get(col + " Raw"), r.get(col)
            if raw is None:
                continue
            bid = R.bench(V2, col, name, None, None, default_metric=metric, category=cat)
            R.db.execute("INSERT OR IGNORE INTO benchmark_aliases VALUES (?,?,?)", (sid, col + " Raw", bid))
            for sub, m, v, pct in ((None, metric, raw, raw * 100), ("normalized", "normalized_score", nrm, nrm)):
                if v is None:
                    continue
                R.add(model_id=mid, benchmark_id=bid, subset=sub, metric=m, value=v, value_pct=pct,
                      rank=sets[col].index(raw) + 1 if sub is None else None, rank_of=len(sets[col]) if sub is None else None,
                      checkpoint=r.get("Model sha"), harness="lm-eval-harness (Open LLM Leaderboard v2)", n_shot=shot, cot=cot,
                      prompt_format="chat_template" if r.get("Chat Template") else "plain", quantization=r.get("Precision"),
                      eval_date=r.get("Submission Date"), source_kind="leaderboard", trust_tier="B", source_id=sid,
                      origin="Open LLM Leaderboard v2 (contents)", url=url, raw_model_label=r["fullname"],
                      notes=None if sub is None else "leaderboard normalized score: (raw - random baseline)/(1 - baseline), 0-100",
                      raw_import_id=raw_id)
                n += 1
    return len(rows), models, n


def tree(path):
    """list a dataset tree dir (follows Link pagination); [] if missing"""
    out, url = [], f"https://huggingface.co/api/datasets/{OLD}/tree/main/{urllib.parse.quote(path)}"
    while url:
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
                out += json.loads(r.read())
                m = re.search(r'<([^>]+)>;\s*rel="next"', r.headers.get("Link") or "")
                url = m.group(1) if m else None
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return out
            raise
    return out


V1B = {"arc:challenge": ("ARC-Challenge", "acc_norm", 25, "reasoning"), "hellaswag": ("HellaSwag", "acc_norm", 10, "reasoning"),
       "truthfulqa:mc": ("TruthfulQA", "mc2", 0, "knowledge"), "winogrande": ("Winogrande", "acc", 5, "reasoning"),
       "gsm8k": ("GSM8K", "acc", 5, "math")}
V1KEYS = {"arc:challenge": "acc_norm", "hellaswag": "acc_norm", "truthfulqa:mc": "mc2", "winogrande": "acc", "gsm8k": "acc"}


def import_v1(R, match):
    sid = R.src[V1]; n, models, orgs, tried = 0, set(), {}, 0
    for repo in sorted({r for (r,) in R.db.execute("SELECT external_id FROM external_ids WHERE source_id=? AND external_id LIKE '%/%'", (R.src["hf_config"],))}):
        tried += 1
        org, name = repo.split("/", 1)
        files = [f for f in tree(repo) if f["type"] == "file" and f["path"].endswith(".json")]
        if not files:                                         # case differs on the leaderboard -> look in the org listing
            if org not in orgs:
                orgs[org] = [d["path"] for d in tree(org) if d["type"] == "directory"]
            alt = next((p for p in orgs[org] if p.lower() == repo.lower()), None)
            files = [f for f in tree(alt) if f["type"] == "file" and f["path"].endswith(".json")] if alt else []
        mid = match(V1, repo)
        if not files or not mid:
            continue
        best = {}                                             # task -> (file ts, value, raw_id, cfg)
        mm = {}
        for f in sorted(files, key=lambda f: f["path"]):
            mt = re.search(r"results_(.+)\.json", f["path"])
            if not mt: continue
            ts = mt.group(1)
            txt = get("https://huggingface.co/datasets/%s/resolve/main/%s" % (OLD, urllib.parse.quote(f["path"])), binary=True).decode()
            d = json.loads(txt); raw_id = None
            for k, v in d["results"].items():
                m = re.match(r"harness\|([^|]+)\|(\d+)$", k)
                if not m:
                    continue
                t = m.group(1)
                if t in V1KEYS and V1KEYS[t] in v:
                    raw_id = raw_id or R.raw(V1, f["path"], txt); best[t] = (ts, v[V1KEYS[t]], raw_id, d["config_general"])
                elif t.startswith("hendrycksTest-") and "acc" in v:
                    raw_id = raw_id or R.raw(V1, f["path"], txt); mm[t] = (ts, v["acc"], raw_id, d["config_general"])
        if len(mm) == 57:
            best["mmlu"] = (max(x[0] for x in mm.values()), sum(x[1] for x in mm.values()) / 57, max(mm.values())[2], next(iter(mm.values()))[3])
        for t, (ts, v, raw_id, cfg) in best.items():
            name_, metric, shot, cat = V1B.get(t, ("MMLU", "acc (mean of 57 subjects)", 5, "knowledge"))
            bid = R.bench(V1, t, name_, None, None, default_metric=metric, category=cat)
            R.add(model_id=mid, benchmark_id=bid, metric=metric, value=v, value_pct=v * 100, checkpoint=cfg.get("model_sha"),
                  harness="lm-eval-harness (Open LLM Leaderboard v1)", n_shot=shot, cot=0, prompt_format="plain",
                  quantization=(cfg.get("model_dtype") or "").replace("torch.", "") or None, eval_date=ts[:10],
                  source_kind="leaderboard", trust_tier="B", source_id=sid, origin="Open LLM Leaderboard v1 (old results)",
                  url=f"https://huggingface.co/datasets/{OLD}/tree/main/{repo}", raw_model_label=cfg.get("model_name") or repo,
                  raw_import_id=raw_id)
            n += 1; models.add(mid)
    return tried, models, n


def main():
    ap = argparse.ArgumentParser(); ap.add_argument("db"); ap.add_argument("--sources", default="v2,v1")
    a = ap.parse_args()
    db = pgdb.connect(a.db, timeout=900); ensure_sources(db)
    R = Registry(db); match = Matcher(R)
    for key, name, fn in (("v2", V2, import_v2), ("v1", V1, import_v1)):
        if key in a.sources.split(","):
            db.execute("DELETE FROM eval_results WHERE source_id=?", (R.src[name],))
            total, models, n = fn(R, match)
            print(f"{name}: scanned {total}, matched models {len(models)}, rows {n}")
    db.commit()


if __name__ == "__main__":
    main()
