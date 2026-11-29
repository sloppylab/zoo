"""Audit tables from tests/audit/verdicts_sonnet.jsonl: per-stage error rates (Wilson 95%), error types, and tests/audit/disputed.jsonl
(items marked unsure plus every wrong, up to 40, with the full packet). usage: python3 -I scripts/audit/report.py"""
import collections, json, math, os
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
A = os.path.join(ZOO, "tests/audit")
def wilson(k, n, z=1.96):
    if not n: return (0, 0)
    p = k / n; d = 1 + z * z / n; c = p + z * z / (2 * n); h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return ((c - h) / d, (c + h) / d)
V = [json.loads(l) for l in open(A + "/verdicts_sonnet.jsonl")]
for st in ("parse", "label", "link", "disagree", "gold"):
    xs = [v for v in V if v["stage"] == st]; n = len(xs); w = sum(v["verdict"] == "wrong" for v in xs); p = sum(v["verdict"] == "partly" for v in xs)
    lo, hi = wilson(w, n); lo2, hi2 = wilson(w + p, n)
    print(f"{st:9s} n={n:3d} wrong={w:2d} ({100*w/n:4.1f}% CI {100*lo:.0f}-{100*hi:.0f})  wrong+partly={w+p:2d} ({100*(w+p)/n:4.1f}% CI {100*lo2:.0f}-{100*hi2:.0f})")
    t = collections.Counter(v["error_type"] for v in xs if v["verdict"] != "ok")
    print("   ", dict(t.most_common()))
P = {}
for f in os.listdir(A + "/packets"):
    for l in open(A + "/packets/" + f):
        r = json.loads(l); P[r["id"]] = r
cand = [v for v in V if v.get("unsure")]
cand = cand[:40]
with open(A + "/disputed.jsonl", "w") as f:
    for v in cand: f.write(json.dumps({"verdict_sonnet": v, "packet": P.get(v["id"])}, ensure_ascii=False) + "\n")
print("disputed", len(cand))
