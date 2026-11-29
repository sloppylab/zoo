"""Owner review of the linking gold set.
  gold_owner.py pick [N=25]   write tests/ideas/owner_review.csv: the N most uncertain gold pairs with two different slugs (the #/ideas
                              queue shows them first, py/ideas_api.py reads that file). Uncertainty = how many of {my gold label, judge v3,
                              judge v4, registry final merge} disagree, +1 when e5 sim is in the unusable 0.8-0.9 band.
  gold_owner.py import        fold seeds/idea_decisions.csv (the owner's clicks on #/ideas) into tests/ideas/gold_pairs.csv as source=owner.
No LLM, stdlib only (reads tests/ideas/judge_cache.json written by eval_linking.py --rejudge)."""
import csv, json, os, sys
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
GOLD, REVIEW = os.path.join(ZOO, "tests/ideas/gold_pairs.csv"), os.path.join(ZOO, "tests/ideas/owner_review.csv")
DEC = os.path.join(ZOO, "seeds/idea_decisions.csv"); JC = os.path.join(ZOO, "tests/ideas/judge_cache.json")
def rows(): return list(csv.DictReader(open(GOLD, newline="")))
def norm_rel(r): return {"parent_of": "child_of"}.get(r, r) if r in ("same", "different") else "child_of"
if sys.argv[1] == "pick":
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 25
    J = json.load(open(JC)); reg = {x["slug"]: x for x in json.load(open(os.path.join(ZOO, "scripts/pilot/ideas_registry.json")))}
    done = {frozenset((r["a"], r["b"])) for r in csv.DictReader(open(DEC))} if os.path.exists(DEC) else set()
    sc = []
    for r in rows():
        if r["a_slug"] == r["b_slug"] or r["source"] == "owner" or frozenset((r["a_slug"], r["b_slug"])) in done: continue
        k = r["a_name"] + " || " + r["b_name"]; v3, v4 = J["v3"].get(k), J.get("v4", {}).get(k)
        votes = [r["relation"], norm_rel(v3) if v3 else "?", norm_rel(v4) if v4 else "?"]
        s = len(set(votes)) - 1 + (1 if "?" in votes else 0) * 0.5
        if "[kf" in r["note"] or "known-failure" == r["source"]: s += 0.5
        sc.append((s, r))
    sc.sort(key=lambda t: (-t[0], t[1]["a_slug"])); out = sc[:n]
    with open(REVIEW, "w", newline="") as fh:
        w = csv.writer(fh, lineterminator="\n"); w.writerow(["a_slug", "b_slug", "a_name", "b_name", "my_label", "uncertainty", "note"])
        for s, r in out: w.writerow([r["a_slug"], r["b_slug"], r["a_name"], r["b_name"], r["relation"], s, r["note"]])
    print(f"wrote {len(out)} pairs to {REVIEW}")
elif sys.argv[1] == "import":
    R = rows(); idx = {frozenset((r["a_slug"], r["b_slug"])): r for r in R}; upd = add = 0
    names = {x["slug"]: x["name"] for x in json.load(open(os.path.join(ZOO, "scripts/pilot/ideas_registry.json")))}
    for d in csv.DictReader(open(DEC)):
        key = frozenset((d["a"], d["b"])); rel = d["decision"]       # decision child_of: b's parent is a, i.e. b is child_of a
        if key in idx:
            r = idx[key]
            r["relation"] = rel if rel != "child_of" or r["a_slug"] == d["b"] else "child_of"
            if rel == "child_of" and r["a_slug"] == d["a"]: r["a_slug"], r["b_slug"], r["a_name"], r["b_name"] = r["b_slug"], r["a_slug"], r["b_name"], r["a_name"]
            r["source"] = "owner"; upd += 1
        elif d["a"] in names and d["b"] in names:
            a, b = (d["b"], d["a"]) if rel == "child_of" else (d["a"], d["b"])
            R.append({"a_slug": a, "b_slug": b, "a_name": names[a], "b_name": names[b], "relation": rel, "source": "owner", "note": "owner click on #/ideas"}); add += 1
    with open(GOLD, "w", newline="") as fh:
        w = csv.DictWriter(fh, fieldnames=list(R[0]), lineterminator="\n"); w.writeheader(); w.writerows(R)
    print(f"owner decisions folded in: {upd} updated, {add} added")
