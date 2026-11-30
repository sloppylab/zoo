#!/usr/bin/env python3
"""Sonnet spot check of contamination evidence: N random items (stratified by kind) are re-read against their full paragraph. Result -> data/overlap/contam_check.json (keyed by uid), loaded by scripts/load_overlap.py.
usage: .venv/bin/python -I scripts/check_contam.py [N=30]"""
import json, os, random, re, sys, glob
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py")); sys.path.insert(0, os.path.join(ZOO, "scripts", "pilot"))
import pgdb, obs, llm_claude
SYS = """You audit an extracted contamination-evidence record against the paper paragraph it came from. Reply ONLY with JSON {"verdict": "correct"|"partly"|"wrong", "note": "<=25 words"}.
correct: the record's kind, benchmark, subject (corpus/model) and number are supported by the paragraph. partly: supported but benchmark/subject too vague, or kind slightly off. wrong: unsupported or reversed (e.g. says contaminated when the paragraph says clean).
Kinds: decontaminated (authors removed eval data), overlap_found (measured overlap rate), clean_dirty_gap (score gap clean vs contaminated), known_contaminated (stated as having seen the benchmark), no_contamination (checked, none found)."""
def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 30; random.seed(7)
    db = pgdb.connect(); rows = [dict(r) for r in db.execute("select uid, paper, anchor, benchmark_label, subject_label, kind, value, unit, method, quote from contam_evidence")]
    by = {}
    for r in rows: by.setdefault(r["kind"], []).append(r)
    pick = []
    for k, v in sorted(by.items()): random.shuffle(v); pick += v[:max(1, round(n * len(v) / len(rows)) if len(v) > n / 5 else 6)]
    random.shuffle(pick); pick = pick[:n]; out = {}
    with obs.run("eval", item="f7-contam-check") as run:
        for r in pick:
            ax = r["paper"]; f = glob.glob(os.path.join(ZOO, "library", "arxiv", "*", ax, "parsed", "doc.json"))[0]
            txt = next((c["text"] for c in json.load(open(f))["chunks"] if c["anchor"] == r["anchor"]), "")
            u = "PARAGRAPH:\n%s\n\nRECORD: kind=%s benchmark=%s subject=%s value=%s%s method=%s\nQUOTE: %s" % (txt[:2500], r["kind"], r["benchmark_label"], r["subject_label"], r["value"], r["unit"] or "", r["method"], r["quote"])
            t, us = llm_claude.chat(SYS, u, "sonnet"); obs.llm("sonnet", us["prompt_tokens"], us["completion_tokens"])
            m = re.search(r"\{.*\}", t, re.S); j = json.loads(m.group(0)) if m else {"verdict": "wrong", "note": "unparsable"}
            out[r["uid"]] = dict(j, kind=r["kind"], paper=ax)
        ok = sum(v["verdict"] == "correct" for v in out.values()); part = sum(v["verdict"] == "partly" for v in out.values())
        run.metric("checked", len(out)); run.metric("correct", ok); run.metric("partly", part)
    json.dump(out, open(os.path.join(ZOO, "data", "overlap", "contam_check.json"), "w"), indent=1)
    print("checked", len(out), "correct", ok, "partly", part, "wrong", len(out) - ok - part)
if __name__ == "__main__": main()
