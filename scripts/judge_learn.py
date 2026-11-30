#!/usr/bin/env python3
"""Sonnet checks generated learning cards against the paper text: is the 'why next' true, are the key ideas this paper's own contributions (not background),
are the questions answerable from the paper. Records obs.eval_record("learn-cards", "sonnet-judge", ...).
usage: .venv/bin/python -I scripts/judge_learn.py <arxiv id>... [--out FILE.json]"""
import sys, os, json
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "scripts", "pilot")); sys.path.insert(0, os.path.join(ZOO, "py"))
import llm_claude, learn_api, obs, pgdb
SYS = """You audit a reading-guide card generated for one ML paper. You get the paper's abstract and introduction, then the card. Judge each part against the paper and your own knowledge of it.
- why: why_ok is false ONLY if the 'why' text contains a statement about THIS paper that is false. Omissions, vagueness and claims about how later papers reuse it do NOT make it false.
- ideas: for each key idea, is it something THIS paper introduces or contributes (not background it merely uses), and is the description correct?
- questions: for each question, is it answerable from this paper and non-trivial?
Output ONLY JSON: {"why_ok":true|false,"why_note":"<10 words>","ideas":[{"i":<n>,"ok":true|false,"note":"<10 words>"}],"questions":[{"i":<n>,"ok":true|false,"note":"<10 words>"}],"missing_idea":"<a headline contribution of the paper that no key idea covers, or empty>"}"""
def main():
    out = sys.argv[sys.argv.index("--out") + 1] if "--out" in sys.argv else None
    A = [a for a in sys.argv[1:] if not a.startswith("--") and a != out]
    res = {}; tot = {"why": [0, 0], "ideas": [0, 0], "questions": [0, 0]}
    for ax in A:
        c = learn_api.card(ZOO, pgdb.DSN, None, ax); doc = learn_api._doc(ZOO, ax); ch = doc.get("chunks") or []
        txt = "ABSTRACT: " + (doc.get("abstract") or "") + "\nSECTIONS: " + "; ".join(str(x) for x in dict.fromkeys(y.get("section") for y in ch if y.get("section"))) + "\nTABLES AND FIGURES: " + " | ".join(y["text"][:140] for y in ch if y.get("kind") == "caption") + "\n" + "\n".join(x["text"] for x in ch if x.get("kind") == "para" and (x.get("section") or "").lower().startswith(("1", "intro")))[:7000]
        card = "WHY: %s\nKEY IDEAS:\n%s\nQUESTIONS:\n%s" % (c["why"], "\n".join("%d. %s: %s" % (k, i["name"], i.get("what")) for k, i in enumerate(c["ideas"])), "\n".join("%d. %s" % (k, q["q"]) for k, q in enumerate(c["questions"])))
        t, u = llm_claude.chat(SYS, "PAPER %s: %s\n%s\n\nCARD\n%s" % (ax, c["t"], txt, card), model="sonnet", timeout=600); obs.llm("claude-sonnet", u.get("prompt_tokens", 0), u.get("completion_tokens", 0))
        if "{" not in t: print(ax, "no JSON from judge, skipped"); continue
        v = json.JSONDecoder().raw_decode(t[t.index("{"):])[0]; res[ax] = v
        tot["why"][0] += bool(v.get("why_ok")); tot["why"][1] += 1
        for k, key in (("ideas", "ideas"), ("questions", "questions")):
            for x in v.get(key) or []: tot[k][0] += bool(x.get("ok")); tot[k][1] += 1
        print(ax, c["t"][:40], "why", v.get("why_ok"), "ideas", [x.get("ok") for x in v.get("ideas") or []], "q", [x.get("ok") for x in v.get("questions") or []], "| missing:", v.get("missing_idea"))
        for x in (v.get("ideas") or []) + (v.get("questions") or []):
            if not x.get("ok"): print("   bad:", x)
        if not v.get("why_ok"): print("   why:", v.get("why_note"))
    for k, (a, b) in tot.items():
        if not b: continue
        print(k, "%d/%d" % (a, b)); obs.eval_record("learn-cards", "sonnet-judge", "precision_" + k, a / b if b else None, detail={"n": b, "papers": A})
    if out: json.dump(res, open(out, "w"), indent=1)
main()
