"""Independent re-audit sample for prompt v3.1: seed 2027, 40 label chunks from papers NOT in tests/audit/packets/label.jsonl.
usage: python3 scripts/audit/sample_v31.py   -> tests/audit/packets_v31/label.jsonl (same row shape as packets/label.jsonl, old labels = v3 labels on disk)"""
import glob, json, os, random
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
used = {json.loads(l)["paper"] for l in open(os.path.join(ZOO, "tests/audit/packets/label.jsonl"))}
RNG = random.Random(2027); pool, empty = [], []
def lab(c): return c.get("label") or {}
for f in sorted(glob.glob(os.path.join(ZOO, "library/arxiv/*/*/extract/paragraphs.v3.json"))):
    ax = f.split(os.sep)[-3]
    if ax in used: continue
    for c in json.load(open(f))["chunks"]:
        if lab(c).get("ideas") or lab(c).get("claims"): pool.append((ax, c))
        elif not lab(c).get("claims") and len(c["text"]) > 500 and c.get("role") in ("eval", "ablation", "data", "training", "appendix-eval", "appendix-ablation"): empty.append((ax, c))
print("papers not used", len(used), "pool", len(pool), "empty", len(empty))
pick = RNG.sample(pool, 35) + RNG.sample(empty, 5)
out = os.path.join(ZOO, "tests/audit/packets_v31"); os.makedirs(out, exist_ok=True)
with open(out + "/label.jsonl", "w") as fh:
    for k, (ax, c) in enumerate(pick):
        l = lab(c); t = c["text"]
        fh.write(json.dumps({"id": f"v31-{k:02d}", "stage": "label", "paper": ax, "anchor": c["anchor"], "section": c.get("section"), "role": c.get("role"),
            "text": t if len(t) <= 2200 else t[:2200] + " ...[cut]", "type": l.get("type"),
            "concepts": [{"name": i.get("name"), "slug": i.get("slug"), "variant": i.get("variant"), "rel": i.get("rel"), "quote": i.get("quote")} for i in l.get("ideas") or []],
            "claims": [{k2: x.get(k2) for k2 in ("claim", "about", "about_slug", "vs", "direction", "outcome", "conditions", "basis", "numbers", "quote")} for x in l.get("claims") or []]}, ensure_ascii=False) + "\n")
print("wrote", len(pick), "papers", len({a for a, _ in pick}))
