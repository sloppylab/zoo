#!/usr/bin/env python3 -I
"""Record `zoo paper extract` runs in obs: one run per line of library/_extract_runs.jsonl (step "extract", key extract:<at>), metrics
= per-concurrency-level throughput (w<N>_req_per_min, w<N>_requests), tokens, cost at list price, rate-limit pauses. Haiku runs on the
subscription, so llm_calls usd is 0 and the OpenCode Go caps are untouched. Idempotent. Usage (zoo/.venv): python -I scripts/extract_obs.py"""
import os, sys, json
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, "py")); import obs
f = os.path.join(ROOT, "library", "_extract_runs.jsonl"); n = 0
c = obs.connect()
for ln in open(f) if os.path.exists(f) else []:
    j = json.loads(ln); key = "extract:%s" % j["at"]
    if c.execute("select 1 from runs where key=?", (key,)).fetchone(): continue
    r = obs.Run("extract", item=",".join(j["passes"]), version="haiku", key=key, heartbeat=False, params={"papers": j["papers"], "passes": j["passes"]})
    m = {"papers": j["papers"], "written": j["written"], "failed": j["failed"], "tokens_in": j["tokens_in"], "tokens_out": j["tokens_out"],
         "list_usd": j["cost_usd_list"], "rate_limit_hits": j["rate_limit_hits"]}
    for lv in j["levels"]: m["w%d_req_per_min" % lv["workers"]] = lv["req_per_min"]; m["w%d_requests" % lv["workers"]] = lv["requests"]
    r.metrics(m); r.llm("claude-haiku", j["tokens_in"], j["tokens_out"], usd=0)
    r.end("ok" if not j["failed"] else "error", None if not j["failed"] else "%d failed" % j["failed"]); n += 1
print("recorded", n, "extract runs")
