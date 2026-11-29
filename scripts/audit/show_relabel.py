"""Side by side: audited label chunks, old labels (packets) vs new (relabel_audited.py output), with the audit verdict.
usage: python3 scripts/audit/show_relabel.py <relabel.json> [--all]"""
import json, os, sys
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
new = json.load(open(sys.argv[1])); V = {}
for f in ("sonnet", "opus"):
    for l in open(os.path.join(ZOO, f"tests/audit/verdicts_{f}.jsonl")):
        x = json.loads(l)
        if x["stage"] == "label": V.setdefault(x["id"], {})[f] = x
def vd(i):
    v = V[i]; return (v.get("opus") or {}).get("verdict") if v.get("opus") and v["opus"].get("verdict") else v["sonnet"]["verdict"]
def cl(cs): return [f'{c.get("about")}|vs {c.get("vs")}|{c.get("direction")}|{c.get("basis")}|{(c.get("quote") or "")[:70]}' for c in (cs or [])]
for l in open(os.path.join(ZOO, "tests/audit/packets/label.jsonl")):
    p = json.loads(l); i = p["id"]; n = (new.get(i) or {}).get("label") or {}
    oc, nc = cl(p["claims"]), cl(n.get("claims")); oi = [c["name"] for c in p["concepts"]]; ni = [c.get("name") for c in n.get("concepts") or []]
    if "--all" not in sys.argv and oc == nc and oi == ni: print(i, vd(i), "UNCHANGED"); continue
    v = V[i]; print(f'\n== {i} audit={vd(i)} {v["sonnet"].get("error_type")} | {v["sonnet"].get("note","")[:140]}\n  TEXT {p["text"][:260]!r}')
    print("  OLD concepts", oi, "\n  OLD claims", oc, "\n  NEW concepts", ni, "\n  NEW claims", nc)
