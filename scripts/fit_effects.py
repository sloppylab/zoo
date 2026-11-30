#!/usr/bin/env python3
"""Fit judgment for the effects ledger: does A vs B isolate the named change? (fit | partial | nofit) per (change, table, A, B) group, judged by Claude Haiku
(extract_results.judge_fit with the model forced to haiku), written into effects.v1.json (r.fit, r.fit_reason) and cached in effects.v1.raw.json. Idempotent.
Usage: .venv/bin/python -I scripts/fit_effects.py [--workers 4]"""
import sys, os, json, glob, argparse, threading
from concurrent.futures import ThreadPoolExecutor
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE); sys.path.insert(0, os.path.join(HERE, "pilot")); sys.path.insert(0, os.path.join(ROOT, "py"))
import extract_results as X, llm_claude, obs
_chat = llm_claude.chat; _lock = threading.Lock(); RUN = None


def haiku_chat(system, user, model=None, timeout=600):
    txt, u = _chat(system, user, model="haiku", timeout=timeout)
    with _lock:
        if RUN: RUN.llm("claude-haiku", u.get("prompt_tokens", 0), u.get("completion_tokens", 0), usd=0)
    return txt, u


def main():
    global RUN
    ap = argparse.ArgumentParser(); ap.add_argument("--workers", type=int, default=4); a = ap.parse_args()
    llm_claude.chat = haiku_chat; reg = X.registry()
    RUN = obs.Run("effects-fit", item="haiku fit judgment", version="haiku", heartbeat=True); RUN.finish_at_exit()
    files = sorted(glob.glob(os.path.join(X.lib(), "arxiv", "*", "*", "extract", "effects.v1.json"))); tot = {"fit": 0, "partial": 0, "nofit": 0}
    def one(f):
        o = json.load(open(f, encoding="utf-8"))
        if not o["results"] or all(r.get("fit") for r in o["results"]): return o["results"]
        raw_f = f.replace("effects.v1.json", "effects.v1.raw.json"); cache = json.load(open(raw_f)) if os.path.isfile(raw_f) else {}
        stats = {}; X.judge_fit(o["results"], cache, stats, reg, workers=1)
        json.dump(cache, open(raw_f, "w")); json.dump(o, open(f, "w"), ensure_ascii=False); return o["results"]
    with ThreadPoolExecutor(a.workers) as ex:
        for rs in ex.map(one, files):
            for r in rs: tot[r.get("fit") or "partial"] = tot.get(r.get("fit") or "partial", 0) + 1
    print(tot); RUN.metrics({"fit": tot["fit"], "partial": tot["partial"], "nofit": tot["nofit"]}); RUN.end("ok")


if __name__ == "__main__": main()
