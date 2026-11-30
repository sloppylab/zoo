#!/usr/bin/env python3
"""Reading questions (and, for papers without labels, key ideas) for the one-paper-at-a-time path (#/learn). One Haiku call per paper, cached in
seeds/learn_cards.jsonl (one JSON object per line: arxiv_id, prompt, model, made_at, questions[], ideas[]); scripts/load_learn.py loads it into live.learn_cards.
usage: .venv/bin/python -I scripts/learn_cards.py <arxiv id>... | --lineage   [--force]
Every question names the section to look in; every idea quote must occur verbatim in the paper (else the idea is dropped), and its slug is only kept if it
is one of the registry candidates shown to the model."""
import sys, os, re, json, time
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "scripts", "pilot")); sys.path.insert(0, os.path.join(ZOO, "py"))
import llm_claude, learn_api, ideas_api, obs
PV = "lc3"; OUT = os.path.join(ZOO, "seeds", "learn_cards.jsonl")
SYS = """You write a reading guide for ONE machine-learning paper for a learner who reads one paper at a time. Output ONLY JSON.
{"questions":[{"q":"<question>","where":"<section or table/figure to look at>"}], "ideas":[{"name":"<short name>","what":"<one sentence: what it is and what it buys>","quote":"<verbatim sentence from the paper that states it>","slug":"<registry slug or null>"}]}
questions: 3 to 5. Each must be answerable from the paper, concrete (a number, a design choice, a comparison, a failure), and make the reader look at the evidence, never yes/no or trivia. Prefer 'why' and 'what changed when' questions about the paper's own contributions.
When EVIDENCE FOUND IN THE PAPER is given, build most questions on those claims (they are real, with their section). Ask ONLY about things the text you were given proves exist: a comparison, ablation, table or figure named in the abstract, introduction, conclusion, section list or the TABLES AND FIGURES list. Never assume an ablation, number, before/after pair or table that is not listed. "where" must be a section or a table/figure from those lists.
ideas: ONLY if asked ("ideas wanted"): exactly 3 methods or mechanisms that THIS paper introduces (a headline empirical finding only if the paper has fewer than 3), most important first. Not: a problem statement or diagnosis; a dataset or corpus (unless how it is built is the novelty); a design choice or well-known technique the paper merely applies or analyses (fill-in-the-middle, a longer context window, GRPO reused from earlier work); anything taken from earlier work, even by the same authors. quote must be copied exactly from the text given. slug: pick from the CANDIDATES list only if it is the same concept, else null."""


def toks(s): return {w for w in re.findall(r"[a-z][a-z0-9\-]{3,}", s.lower())}


def context(ax, d, labelled):
    doc = learn_api._doc(ZOO, ax); ch = doc.get("chunks") or []; txt = []
    ab = doc.get("abstract") or (ch[0]["text"] if ch else "")
    txt.append("ABSTRACT: " + ab)
    n = 0
    for c in ch:
        if c.get("kind") in ("para",) and (c.get("section") or "").lower().startswith(("1", "intro")) and n < 4500:
            txt.append("[%s] %s" % (c.get("section"), c["text"])); n += len(c["text"])
    for c in ch:
        if c.get("kind") in ("para",) and re.search(r"conclusion|summary", (c.get("section") or "").lower()) and n < 6500:
            txt.append("[%s] %s" % (c.get("section"), c["text"])); n += len(c["text"])
    secs = list(dict.fromkeys(c.get("section") for c in ch if c.get("section")))[:40]
    txt.append("SECTIONS: " + "; ".join(str(s) for s in secs))
    caps = [c["text"][:160] for c in ch if c.get("kind") == "caption"][:30]
    txt.append("TABLES AND FIGURES: " + " | ".join(caps))
    return "\n".join(txt), "\n".join(c["text"] for c in ch if c.get("text"))


def claims(ax, k=16):
    f = learn_api._label_file(ZOO, ax); d = json.load(open(f, encoding="utf-8")); sec = {c.get("anchor"): c.get("section") for c in learn_api._doc(ZOO, ax).get("chunks") or []}
    cl = [(c, ch.get("anchor")) for ch in d.get("chunks") or [] for c in ((ch.get("label") or {}).get("claims") or []) if c.get("claim")]
    cl.sort(key=lambda t: (t[0].get("basis") != "measured", -len(t[0].get("numbers") or [])))
    return [(c["claim"][:220], sec.get(a) or a) for c, a in cl[:k]]


def candidates(d, text, k=40):
    T = toks(text); sc = []
    for o in d["ideas"]:
        nt = toks(o["name"])
        if len(nt) < 1: continue
        s = len(nt & T) / len(nt)
        if s >= 0.67 and len(o["papers"]) <= 60: sc.append((s, len(nt), o["slug"], o["name"]))
    sc.sort(key=lambda t: (-t[0], -t[1], t[2])); return [(s, n) for _, _, s, n in sc[:k]]


def make(ax, d, force=False):
    labelled = learn_api._label_file(ZOO, ax) is not None
    ki = learn_api.key_ideas(ZOO, d, ax) if labelled else None
    ctx, full = context(ax, d, labelled); title = learn_api._doc(ZOO, ax).get("title") or ax
    user = "PAPER: %s (arXiv %s)\n%s\n" % (title, ax, ctx)
    if labelled:
        user += "EVIDENCE FOUND IN THE PAPER (claim | section):\n" + "\n".join("- %s | %s" % (c, sec) for c, sec in claims(ax)) + "\n"
    if ki:
        user += "KEY IDEAS ALREADY FOUND IN THIS PAPER (ask about these): " + "; ".join("%s (%s)" % (i["name"], i["quote"][:140]) for i in ki) + "\n"
    want = not ki
    if want:
        cand = candidates(d, ctx)
        user += "ideas wanted\nCANDIDATES:\n" + "\n".join("%s | %s" % c for c in cand) + "\n"
    obs.check_budget(0.05)
    txt, u = llm_claude.chat(SYS, user, model="haiku", timeout=300)
    obs.llm("claude-haiku", u.get("prompt_tokens", 0), u.get("completion_tokens", 0))
    j = json.JSONDecoder().raw_decode(txt[txt.index("{"):])[0]
    norm = lambda s: " ".join(re.sub(r"[\$\\{}]", "", s or "").lower().split())
    nf = norm(full); ids = []
    ok = {s for s, _ in cand} if want else set()
    if want:
        for i in (j.get("ideas") or [])[:3]:
            q = i.get("quote") or ""
            if norm(q) not in nf: continue          # verbatim or dropped
            ids.append({"name": i.get("name"), "what": i.get("what"), "quote": q, "slug": i.get("slug") if i.get("slug") in ok else None})
    qs = [{"q": x["q"].strip(), "where": (x.get("where") or "").strip()} for x in (j.get("questions") or []) if x.get("q")][:5]
    return {"arxiv_id": ax, "prompt": PV, "model": "haiku", "made_at": time.strftime("%Y-%m-%d"), "questions": qs, "ideas": ids, "labelled": labelled}


def main(argv):
    force = "--force" in argv; A = [a for a in argv if not a.startswith("--")]
    if "--lineage" in argv: A += [r["arxiv_id"] for r in learn_api.lineage(ZOO)]
    have = {}
    if os.path.isfile(OUT):
        for l in open(OUT, encoding="utf-8"):
            if l.strip(): o = json.loads(l); have[o["arxiv_id"]] = o
    d = ideas_api.build_index(ZOO, None)
    for ax in dict.fromkeys(A):
        if ax in have and have[ax].get("prompt") == PV and not force: print("cached", ax); continue
        o = make(ax, d); print(ax, len(o["questions"]), "questions", len(o["ideas"]), "ideas")
        have = {}                                   # re-read: another run may have written meanwhile
        if os.path.isfile(OUT):
            for l in open(OUT, encoding="utf-8"):
                if l.strip(): x = json.loads(l); have[x["arxiv_id"]] = x
        have[ax] = o
        with open(OUT, "w", encoding="utf-8") as fh:
            for k in sorted(have): fh.write(json.dumps(have[k], ensure_ascii=False) + "\n")


if __name__ == "__main__": main(sys.argv[1:])
