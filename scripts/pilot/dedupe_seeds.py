"""Merge registry seed ideas that are the same entry from seeds/ideas.csv and seeds/arch_concepts.csv (same normalised name or alias).
Keeps the ideas.csv slug, adds the other slug and names as aliases, rewrites slugs in every paragraphs.v2.json. Idempotent.
usage: python3 -I scripts/pilot/dedupe_seeds.py <zoo dir>"""
import json, os, re, sys, glob
ZOO = sys.argv[1]; REG = os.path.join(ZOO, "scripts/pilot/ideas_registry.json")
def key(n):
    n = re.sub(r"\([^)]*\)", " ", (n or "").lower()).replace("normalisation", "normalization")
    return " ".join(re.sub(r"[^a-z0-9]+", " ", n).split())
R = json.load(open(REG)); by = {}; redirect = {}
from collections import Counter
# an alias counts only when it belongs to ONE seed entry: generic aliases ("attention", "precision") must not chain merges
AC = Counter(k for x in R if x.get("status") == "seed" for k in {key(a) for a in x.get("aliases", [])})
for x in R:
    if x.get("status") != "seed": continue
    ks = {key(x["name"])} | {key(a) for a in x.get("aliases", []) if len(key(a)) > 3 and AC[key(a)] == 1}
    hit = next((by[k] for k in ks if k in by and (key(by[k]["name"]) in ks or key(x["name"]) == k)), None)
    if hit is not None and hit["slug"].startswith("arch-") and x["slug"].startswith("arch-"): hit = None
    if hit is None:
        for k in ks: by[k] = x
        continue
    keep, drop = (hit, x) if not hit["slug"].startswith("arch-") else (x, hit)
    if drop["slug"] == keep["slug"]: continue
    keep["aliases"] = sorted(set(keep.get("aliases", [])) | set(drop.get("aliases", [])) | {drop["name"], drop["slug"]})
    if len(drop.get("definition", "")) > len(keep.get("definition", "")): keep["definition"] = drop["definition"]
    keep["papers"] = sorted(set(keep.get("papers", [])) | set(drop.get("papers", [])))
    redirect[drop["slug"]] = keep["slug"]; drop["status"] = "merged"; drop["merged_into"] = keep["slug"]
    for k in ks: by[k] = keep
def final(s):
    while s in redirect: s = redirect[s]
    return s
for x in R:
    if x.get("parent"): x["parent"] = final(x["parent"])
R = [x for x in R if x.get("status") != "merged"]
json.dump(R, open(REG, "w"), indent=1)
n = 0
for f in glob.glob(os.path.join(ZOO, "library/arxiv/*/*/extract/paragraphs.v2.json")):
    d = json.load(open(f)); ch = 0
    for c in d["chunks"]:
        for i in (c.get("label") or {}).get("ideas", []):
            if i.get("slug") in redirect: i["slug"] = final(i["slug"]); ch += 1
    if ch: json.dump(d, open(f, "w"), indent=1); n += ch
print(f"merged {len(redirect)} duplicate seed ideas; rewrote {n} labels")
