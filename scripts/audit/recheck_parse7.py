"""Re-check the 40 parse-audit-latex6 chunks (seed 2028) against the re-parsed docs (latex-7 / pdf-2).
usage: python3 scripts/audit/recheck_parse7.py  -> table on stdout; matches by text (anchors shift when code chunks appear)."""
import difflib, glob, json, os, re
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
LEAK = re.compile(r"\\(looseness|needspace|vspace|enlargethispage|vskip)|(^|\s)=-?\d|\. \. \. \.|\u00ad")
out = []
for l in open(ZOO + "/tests/audit/packets_p6/parse.jsonl"):
    r = json.loads(l)
    f = glob.glob(f"{ZOO}/library/arxiv/*/{r['paper']}/parsed/doc.json")
    d = json.load(open(f[0]))
    old = r["text"].replace(" ...[cut]", "")
    best, sc = None, 0
    for c in d["chunks"]:
        s = difflib.SequenceMatcher(None, old[:300], c["text"][:300], autojunk=False).ratio()
        if s > sc: best, sc = c, s
    flags = []
    if best:
        if LEAK.search(best["text"]): flags.append("LEAK")
        if best["kind"] != r["kind"]: flags.append(f"kind {r['kind']}->{best['kind']}")
        if best.get("role") != r["role"]: flags.append(f"role {r['role']}->{best.get('role')}")
    out.append({"id": r["id"], "paper": r["paper"], "parser": d["version"], "old_parser": r["parser"], "match": round(sc, 2), "flags": flags,
                "old": old[:160], "new": (best["text"][:160] if best else None)})
    print(r["id"], d["version"], round(sc, 2), flags)
json.dump(out, open(ZOO + "/tests/audit/recheck_parse7.json", "w"), ensure_ascii=False, indent=1)
