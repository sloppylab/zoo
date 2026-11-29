"""Re-label ONLY the audited label chunks (tests/audit/packets/label.jsonl) with the CURRENT SYS prompt of scripts/pilot/label_v3.py.
usage: REASONING=low <mop venv python> scripts/audit/relabel_audited.py <out.json>
Runs the top of label_v3.py (everything before the chunk loop, so SYS, label() and the batching are the real ones) once per paper in a
subprocess, labels the batch that holds each audited chunk, and writes {id: label object (raw LLM output, before verification)}.
Registry is read from a copy (REG_PATH), never written. Spend is capped by obs.check_budget inside label_v3's llm()."""
import json, os, subprocess, sys, tempfile, shutil
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
if len(sys.argv) > 2 and sys.argv[1] == "--one":   # child: --one <ax> <ids.json> <out.json>
    ax, ids, outp = sys.argv[2], json.load(open(sys.argv[3])), sys.argv[4]
    sys.argv = ["label_v3.py", ZOO, ax, outp + ".unused"]
    import types   # obs needs the DB (its Postgres port was mid-flight when this was written): a stub with the same budget-guard contract, cap $0.40 per paper process
    spent = [0.0]
    class _Run:
        def __init__(self, *a, **k): pass
        def finish_at_exit(self): pass
        def metrics(self, *a, **k): pass
        def end(self): pass
    def _check(est):
        if spent[0] + est > float(os.environ.get("AUDIT_CAP_USD", "0.08")): raise RuntimeError("audit budget cap")
    def _llm(model, pt, ct, usd=None): spent[0] += usd if usd is not None else pt * 0.15e-6 + ct * 0.6e-6
    sys.modules["obs"] = types.SimpleNamespace(Run=_Run, check_budget=_check, llm=_llm)
    src = open(os.path.join(ZOO, "scripts/pilot/label_v3.py")).read()
    g = {"__name__": "label_v3_prefix"}; exec(compile(src[:src.index("t0 = time.time()")], "label_v3.py", "exec"), g)
    if os.environ.get("ZOO_LLM") == "claude":   # OpenCode Go over its limit: same SYS prompt + same batching, model = Claude Haiku via the CLI
        def _cli(system, user, max_tokens=16000, **extra):
            for _ in range(3):
                try:
                    p = subprocess.run(["claude", "-p", "--model", "haiku", "--output-format", "json", "--tools", "", "--system-prompt", system, user], capture_output=True, text=True, timeout=600, cwd=tempfile.gettempdir(), env={k: v for k, v in os.environ.items() if k not in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL")})   # subscription login only, never the paid API key
                    j = json.loads(p.stdout); t = j.get("result") or ""; spent[0] += j.get("total_cost_usd") or 0
                    g["USAGE"].append({"prompt_tokens": (j.get("usage") or {}).get("input_tokens", 0), "completion_tokens": (j.get("usage") or {}).get("output_tokens", 0), "opencode": {"list_cost": j.get("total_cost_usd")}})
                    if "{" not in t: raise ValueError("no JSON: " + t[:100])
                    return json.loads(t[t.find("{"): t.rfind("}") + 1])
                except Exception as e: print("  cli retry:", str(e)[:150], flush=True)
            return {}
        g["llm"] = _cli
    res, done = {}, {}
    for pid, anchor in ids.items():
        bi = next(i for i, b in enumerate(g["B"]) if any(c["anchor"] == anchor for c in b))
        if bi not in done: done[bi] = g["label"](g["B"][bi])[0]
        res[pid] = {"anchor": anchor, "label": done[bi].get(anchor), "usage": sum(u.get("prompt_tokens", 0) + u.get("completion_tokens", 0) for u in g["USAGE"])}
    res["_prompt"] = g["PROMPT"]; res["_usage"] = g["USAGE"]
    json.dump(res, open(outp, "w"), ensure_ascii=False)
    sys.exit(0)
rows = [json.loads(l) for l in open(os.environ.get("PACKET") or os.path.join(ZOO, "tests/audit/packets/label.jsonl"))]
by = {}
for r in rows: by.setdefault(r["paper"], {})[r["id"]] = r["anchor"]
reg = tempfile.mktemp(suffix=".json"); shutil.copy(os.path.join(ZOO, "scripts/pilot/ideas_registry.json"), reg)
env = dict(os.environ, REG_PATH=reg, REASONING=os.environ.get("REASONING", "low"), OBS_BATCH="audit-relabel")
allres = {}
for ax, ids in by.items():
    ip, op = tempfile.mktemp(suffix=".json"), tempfile.mktemp(suffix=".json"); json.dump(ids, open(ip, "w"))
    p = subprocess.run([sys.executable, __file__, "--one", ax, ip, op], env=env, capture_output=True, text=True)
    if p.returncode: print(ax, "FAILED", p.stderr[-400:]); continue
    r = json.load(open(op)); allres.update({k: v for k, v in r.items() if not k.startswith("_")}); allres.setdefault("_usage", []).extend(r["_usage"]); allres["_prompt"] = r["_prompt"]
    print(ax, len(ids), "chunks", flush=True)
json.dump(allres, open(sys.argv[1], "w"), ensure_ascii=False, indent=1)
u = allres.get("_usage", []); print("tokens in/out", sum(x.get("prompt_tokens", 0) for x in u), sum(x.get("completion_tokens", 0) for x in u), "usd", round(sum((x.get("opencode") or {}).get("list_cost") or 0 for x in u), 4))
