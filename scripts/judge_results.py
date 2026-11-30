#!/usr/bin/env python3
"""Sonnet judges a seeded sample of extracted results against their source rows (precision). Records obs.eval_record("idea-results" if a.name == "results" else "idea-effects", "sonnet-judge" + ("-shown" if a.fit else ""), "precision", p).
usage: .venv/bin/python -I scripts/judge_results.py [--n 40] [--seed 7] [--out FILE.json]"""
import sys, os, re, json, glob, random, argparse
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "scripts", "pilot")); sys.path.insert(0, os.path.join(ZOO, "py"))
import llm_claude
SYS = """You audit numeric results extracted from papers. For each item you get the extracted record and the source text it must come from.
An item is CORRECT only if all hold: (1) value_a and value_b appear in the source and belong to the stated A and B (right row/column, not swapped, not another metric);
(2) benchmark/metric label matches the column or row of those numbers; (3) A vs B is a sensible comparison for the named idea (A uses/adds the idea or is the paper's variant, B its baseline; a mere leaderboard of unrelated models is NOT correct for an idea).
Also report facts_ok = only (1) and (2) hold (numbers and labels read correctly from the source), regardless of how apt the idea is.\nOutput ONLY JSON: {"verdicts":[{"i":<n>,"ok":true|false,"facts_ok":true|false,"why":"<10 words>"}]}"""
SYS_EFFECTS = """You audit rows of an effects ledger extracted from paper ablation tables. For each item you get the record and the source table row(s).
An item is CORRECT only if all hold: (1) value_a and value_b appear in the source row(s) and belong to the stated A and B (right row/column, not swapped, benchmark label matches the column or row header); (2) the named change is what differs between A and B, as far as the row labels, caption and section show (A = baseline plus the change or the full model, B = the baseline or the model without it).
Not reasons to mark it incorrect: the effect being zero, negative or tiny; the change being a data mixture, hyperparameter or protocol rather than an architecture idea; a generic-sounding change name; A and B being close.
Also report facts_ok = only (1) holds.\nOutput ONLY JSON: {"verdicts":[{"i":<n>,"ok":true|false,"facts_ok":true|false,"why":"<10 words>"}]}"""


def main():
    ap = argparse.ArgumentParser(); ap.add_argument("--n", type=int, default=40); ap.add_argument("--seed", type=int, default=7); ap.add_argument("--out"); ap.add_argument("--name", default="results", help="results | effects (extract/<name>.v1.json)"); ap.add_argument("--fit", action="store_true", help="sample only results judged fit (those shown in the UI)"); a = ap.parse_args()
    if a.name == "effects": globals()["SYS"] = SYS_EFFECTS
    R = []
    for f in sorted(glob.glob(os.path.join(ZOO, "library", "arxiv", "*", "*", "extract", a.name + ".v1.json"))): R += json.load(open(f))["results"]
    if a.name == "effects":   # judge what the loader keeps (scripts/load_effects.py OPAQUE filter)
        sys.path.insert(0, os.path.join(ZOO, "scripts")); import load_effects; R = [x for x in (load_effects.fix(r) for r in R if not (load_effects.OPAQUE.match(r.get("a_label") or "") and load_effects.OPAQUE.match(r.get("b_label") or ""))) if x]
    def hdr(r):
        if r["source"] != "table": return ""
        d = json.load(open(os.path.join(ZOO, "library", "arxiv", r["paper"].split(".")[0], r["paper"], "parsed", "doc.json")))
        c = next((c for c in d["chunks"] if c["anchor"] == r["anchor"]), None)
        return "TABLE HEADER (column order): " + " | ".join((c or {}).get("table", {}).get("columns") or []) + "\n" if c else ""
    if a.fit: R = [r for r in R if r.get("fit") == "fit"]
    random.seed(a.seed); S = random.sample(R, min(a.n, len(R))); items = []
    for k, r in enumerate(S):
        items.append("### item %d\nidea: %s (%s)\nsource kind: %s, anchor %s, section: %s\nA = %s   B = %s\nbenchmark: %s | metric: %s | setting: %s\nvalue_a = %s, value_b = %s (unit %s), direction: %s, higher_better=%s\ncaption/claim: %s\n%sSOURCE ROW(S)/QUOTE:\n%s\n" % (
            k, r["idea"], r["idea_name"], r["source"], r["anchor"], r.get("section"), r["a_label"], r["b_label"], r["benchmark"], r["metric"], r.get("setting"), r["value_a_text"], r["value_b_text"], r["unit"], r["direction"], r["higher_better"], r.get("caption"), hdr(r), r["quote"]))
    V = {}
    for b in range(0, len(items), 10):
        txt, _ = llm_claude.chat(SYS, "\n".join(items[b:b + 10]), model="sonnet", timeout=600)
        for v in json.JSONDecoder().raw_decode(txt[txt.index("{"):])[0]["verdicts"]: V[int(v["i"])] = v
    ok = sum(1 for v in V.values() if v.get("ok")); p = ok / len(S); fok = sum(1 for v in V.values() if v.get("facts_ok") or v.get("ok")); pf = fok / len(S)
    bad = [dict(S[k], verdict=v) for k, v in V.items() if not v.get("ok")]
    print("precision %.3f (%d/%d), facts-only %.3f (%d/%d)" % (p, ok, len(S), pf, fok, len(S)))
    for r in bad: print(" -", r["source"], r["paper"], r["anchor"], r["idea"], "|", r["a_label"], "vs", r["b_label"], "|", r["benchmark"], r["value_a_text"], r["value_b_text"], "|", r["verdict"].get("why"))
    if a.out: json.dump({"precision": p, "n": len(S), "bad": bad}, open(a.out, "w"), indent=1)
    import obs; obs.eval_record("idea-results" if a.name == "results" else "idea-effects", "sonnet-judge" + ("-shown" if a.fit else ""), "precision", p, detail={"n": len(S), "seed": a.seed, "ok": ok, "results_total": len(R)}); obs.eval_record("idea-results" if a.name == "results" else "idea-effects", "sonnet-judge" + ("-shown" if a.fit else ""), "precision_facts", pf, detail={"n": len(S), "seed": a.seed, "ok": fok})
main()
