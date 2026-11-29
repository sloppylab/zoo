"""Re-judge the disputed gold pairs (tests/audit/packets/gold.jsonl) with the live judge prompt of label_v3.py (JUDGE_SYS, via ast: that script runs on import)
and compare with the reference labels (agent label; the judge's own label where the audit sided with it; Opus changes applied).
usage: python3 scripts/audit/rejudge_gold.py [--old]   (--old: the j1 one-line prompt; cost about $0.01 each)"""
import ast, json, os, sys, time, urllib.request, uuid
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
J1 = ('For each pair of research ideas decide the relation. Return ONLY JSON {"r":[...]} with one word per pair in order: '
      "same (one idea, different wording) | child_of (A is a narrower case or variant of B) | parent_of (A is broader than B) | different.")
t = ast.parse(open(os.path.join(ZOO, "scripts/pilot/label_v3.py")).read())
J2 = ast.literal_eval(next(n.value for n in t.body if isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") == "JUDGE_SYS"))
SYS = J1 if "--old" in sys.argv else J2
rows = [json.loads(l) for l in open(os.path.join(ZOO, "tests/audit/packets/gold.jsonl"))]
V = {}
for f in ("sonnet", "opus"):
    for l in open(os.path.join(ZOO, f"tests/audit/verdicts_{f}.jsonl")):
        x = json.loads(l)
        if x["stage"] == "gold": V.setdefault(x["id"], {})[f] = x
def ref(r):
    v = V[r["id"]]
    if r["id"] in ("gold-22", "gold-23"): return r["judge"]            # Opus: the judge's parent_of is defensible
    if r["id"] == "gold-12": return "same"                             # Opus: judge child_of -> same
    return r["judge"] if v["sonnet"]["verdict"] == "ok" else r["agent_label"]
HIER = {"child_of": "hier", "parent_of": "hier"}
env = dict(l.strip().split("=", 1) for l in open(os.path.join(ZOO, "secrets/env")) if "=" in l and not l.startswith("#"))
key, sess = env["OPENCODE_GO_API_KEY"], str(uuid.uuid4()); tin = tout = 0; got = {}
txt_of = lambda x: x["name"] + (": " + x["definition"] if x.get("definition") else "")
items = [(r, i % 2 == 1) for i, r in enumerate(rows)]   # odd rows shown swapped (B first), as in eval_linking.py
for s in range(0, len(items), 12):
    ch = items[s:s + 12]
    txt = "\n".join(f"{n}. A = {txt_of(r['b'] if sw else r['a'])}\n   B = {txt_of(r['a'] if sw else r['b'])}" for n, (r, sw) in enumerate(ch))
    for _ in range(5):
        req = {"model": "deepseek-v4.1-flash", "messages": [{"role": "system", "content": SYS}, {"role": "user", "content": txt}], "max_tokens": 8000, "temperature": 0.1, "reasoning_effort": "low"}
        try:
            j = json.load(urllib.request.urlopen(urllib.request.Request("https://opencode.ai/zen/go/v1/chat/completions", json.dumps(req).encode(),
                {"content-type": "application/json", "authorization": "Bearer " + key, "x-opencode-session": sess, "user-agent": "zoo-paper-extract/0.2"}), timeout=600))
            u = j.get("usage", {}); tin += u.get("prompt_tokens", 0); tout += u.get("completion_tokens", 0)
            m = j["choices"][0]["message"]["content"]; rr = json.loads(m[m.find("{"): m.rfind("}") + 1])["r"]
            if len(rr) == len(ch): break
        except Exception as e: print("retry", str(e)[:120], "| reply head:", repr(locals().get("m", ""))[:200]); time.sleep(3)
    else: continue
    for (r, sw), rel in zip(ch, rr): got[r["id"]] = {"child_of": "parent_of", "parent_of": "child_of"}.get(rel, rel) if sw else rel
FEW = {"gold-03", "gold-05", "gold-08", "gold-15", "gold-24", "gold-26", "gold-35"}   # used as examples in J2 (so the held-out count excludes them)
def agree(ids, key_fn): return sum(1 for r in rows if r["id"] in ids and HIER.get(got.get(r["id"]), got.get(r["id"])) == HIER.get(key_fn(r), key_fn(r)))
allids = {r["id"] for r in rows}; held = allids - FEW
print("prompt", "j1" if "--old" in sys.argv else "j2", "| tokens", tin, tout, "usd~%.4f" % (tin * 0.14e-6 + tout * 0.55e-6))
print("agree with reference (hier = child_of/parent_of count as equal): all %d/%d, held-out (no few-shot rows) %d/%d" % (agree(allids, ref), len(allids), agree(held, ref), len(held)))
print("agree with the agent label: all %d/%d, held-out %d/%d" % (agree(allids, lambda r: r["agent_label"]), len(allids), agree(held, lambda r: r["agent_label"]), len(held)))
print("exact (direction too) vs agent label: %d/36" % sum(1 for r in rows if got.get(r["id"]) == r["agent_label"]))
print("true-same pairs (ref = same) judged same: %d/%d" % (sum(1 for r in rows if ref(r) == "same" and got.get(r["id"]) == "same"), sum(1 for r in rows if ref(r) == "same")))
print("ref = different judged different: %d/%d" % (sum(1 for r in rows if ref(r) == "different" and got.get(r["id"]) == "different"), sum(1 for r in rows if ref(r) == "different")))
json.dump(got, open(sys.argv[sys.argv.index("--out") + 1], "w")) if "--out" in sys.argv else None
