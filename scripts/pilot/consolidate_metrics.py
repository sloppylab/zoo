"""Idea-graph metrics before/after a consolidation: concepts per paper, cross-paper share, max chain depth, within-paper duplicate share,
SWE-CoWork <-> TheAgentCompany shared concept, merge P/R on the gold pairs. usage: .venv/bin/python -I scripts/pilot/consolidate_metrics.py"""
import os, sys, json, statistics, collections
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
sys.path.insert(0, os.path.join(ZOO, "py")); import stage_metrics as sm
ctx = {"root": ZOO}
for k in ("r_per_paper", "r_cross", "r_cross_rolled", "r_depth", "r_neardup", "r_known"):
    o = getattr(sm, k)(ctx); print(f"{k:12} value={o.get('value')} n={o.get('n')} {o.get('text') or ''}")
L = sm.library(ZOO); P = {a: p for a, p in L.items() if p.get("label") and p["label"]["ideas"]}
pil = ["2611.20218", "2412.14161", "2406.17557"]
print("pilot concepts:", {a: len(P[a]["label"]["ideas"]) for a in pil if a in P}, "all-papers n:", len(P))
A, B = (set(P[a]["label"]["ideas"]) for a in pil[:2]); print("shared 2611.20218 & 2412.14161:", sorted(A & B))
R = {i["slug"]: i for i in sm._registry(ZOO)}
def anc(s):
    o = []
    while R.get(s) and R[s].get("parent") and R[s]["parent"] not in o: s = R[s]["parent"]; o.append(s)
    return set(o)
aa = set().union(*[anc(s) | {s} for s in A]) & set().union(*[anc(s) | {s} for s in B]); print("shared incl. ancestors:", sorted(aa)[:10])
