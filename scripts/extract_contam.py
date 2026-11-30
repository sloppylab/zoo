#!/usr/bin/env python3
"""Contamination / decontamination evidence from parsed papers -> library/arxiv/*/*/extract/contam.v1.json (loaded by scripts/load_overlap.py).
Rules pick candidate paragraphs (regex), Haiku structures them (claude -p, 2 wide), rules verify (quote is verbatim in the chunk, number occurs in the quote).
usage: .venv/bin/python -I scripts/extract_contam.py [--limit N] [--paper ID]"""
import glob, json, os, re, sys, hashlib, argparse, concurrent.futures as cf
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py")); sys.path.insert(0, os.path.join(ZOO, "scripts", "pilot"))
import pgdb, obs, llm_claude
LIB = os.environ.get("ZOO_LIBRARY") or os.path.join(ZOO, "library")
VER = "v1"; MODEL = "haiku"; WIDE = 2
CAND = re.compile(r"contaminat|decontaminat|n-?gram (overlap|match|filter)|\d+-?gram.{0,60}(overlap|match|filter|remov)|(overlap|match).{0,50}(test|benchmark|evaluation|eval) (set|data|questions|sets)|leak(ed|age)|canary|held-out.{0,40}(overlap|leak)|seen (during|in) training|appear(s|ed)? in (the )?(training|pre-?training)", re.I)
BENCH = re.compile(r"MMLU|GSM8K|MATH|HumanEval|MBPP|ARC|HellaSwag|TriviaQA|PIQA|WinoGrande|BoolQ|GPQA|BBH|DROP|NaturalQuestions|SQuAD|LiveCodeBench|test (set|data)|benchmark|evaluation (set|data)|eval", re.I)
SYS = """You extract published data-contamination evidence from a research paper's paragraphs. Output ONLY a JSON array (possibly empty), no prose.
Each item: {"i": paragraph number, "benchmark": benchmark/eval set name as written or null, "subject": the training corpus or model the statement is about, as written ("our pretraining data" -> use the linked name given if one fits),
"subject_kind": "dataset"|"model", "kind": one of
 "decontaminated" (the authors removed eval data from the corpus; method stated),
 "overlap_found" (a measured overlap/contamination rate between a corpus/model and a benchmark; value = the rate),
 "clean_dirty_gap" (score on clean vs contaminated subset or before/after decontamination; value = score difference in points, signed contaminated minus clean),
 "known_contaminated" (the paper states a corpus/model has seen the benchmark, or benchmark leaked into training data),
 "no_contamination" (checked and found none / negligible),
 "value": number or null, "unit": "%"|"points"|"examples"|null, "method": short text (e.g. "13-gram overlap", "8-gram, 50% threshold") or null,
 "quote": one or two sentences copied VERBATIM from the paragraph that carry the claim (<=350 chars)}.
Rules: only statements about contamination of a corpus/model w.r.t. a benchmark, with a quote. Skip generic remarks, related-work mentions of other papers' benchmarks being contamination-resistant, and hypotheticals. Numbers must come from the quote. One item per (benchmark, subject, kind); use benchmark null when the paragraph covers all evals generally."""

def norm(s): return re.sub(r"\s+", " ", s or "").strip()
def chunks_of(doc):
    out = []
    for c in doc["chunks"]:
        if c.get("kind") in ("para", "caption", "footnote") and CAND.search(c["text"]): out.append(c)
    out.sort(key=lambda c: -(len(re.findall(r"\d", c["text"]) ) > 0) * 2 - bool(BENCH.search(c["text"])))
    return out[:10]
def ask(title, links, cs):
    u = "Paper: %s\nLinked corpora/models (names in our registry): %s\n\n" % (title, "; ".join(links) or "none") + "\n\n".join("[%d] %s" % (i, norm(c["text"])[:1000]) for i, c in enumerate(cs))
    txt, us = llm_claude.chat(SYS, u, MODEL)
    obs.llm("haiku", us["prompt_tokens"], us["completion_tokens"])
    m = re.search(r"\[.*\]", txt, re.S)
    return json.loads(m.group(0)) if m else []
def verify(items, cs):
    ok = []
    for it in items:
        try: c = cs[int(it["i"])]
        except Exception: continue
        q = norm(it.get("quote")); t = norm(c["text"])
        if not q or q.lower() not in t.lower(): continue
        if it.get("kind") not in ("decontaminated", "overlap_found", "clean_dirty_gap", "known_contaminated", "no_contamination"): continue
        v = it.get("value")
        if v is not None:
            try: v = float(v)
            except Exception: v = None
        if v is not None and not re.search(r"(?<![\d.])" + re.escape(("%g" % abs(v))) + r"(?!\d)", q.replace(",", "")): v = None   # number must appear in the quote
        ok.append({"anchor": c["anchor"], "benchmark": it.get("benchmark"), "subject": it.get("subject"), "subject_kind": it.get("subject_kind"), "kind": it["kind"], "value": v, "unit": it.get("unit") if v is not None else None,
                   "method": it.get("method"), "quote": q})
    return ok
def main():
    ap = argparse.ArgumentParser(); ap.add_argument("--limit", type=int, default=0); ap.add_argument("--paper"); a = ap.parse_args()
    db = pgdb.connect(); links = {}
    for r in db.execute("select p.arxiv_id, d.name from dataset_papers dp join papers p on p.id=dp.paper_id join datasets d on d.id=dp.dataset_id union all select p.arxiv_id, m.name from model_papers mp join papers p on p.id=mp.paper_id join models m on m.id=mp.model_id"): links.setdefault(r[0], []).append(r[1])
    todo = []
    for f in sorted(glob.glob(os.path.join(LIB, "arxiv", "*", "*", "parsed", "doc.json"))):
        d = os.path.dirname(os.path.dirname(f)); ax = os.path.basename(d)
        if a.paper and ax != a.paper: continue
        out = os.path.join(d, "extract", "contam.%s.json" % VER)
        doc = json.load(open(f, encoding="utf-8")); cs = chunks_of(doc)
        if not cs: continue
        if os.path.exists(out) and json.load(open(out)).get("input_sha") == doc["input_sha"]: continue
        todo.append((ax, out, doc, cs))
    todo.sort(key=lambda t: (-(t[0] in links), -sum(bool(re.search(r'contaminat', c['text'], re.I)) and bool(re.search(r'\d', c['text'])) for c in t[3])))   # papers linked to a corpus/model first
    todo = todo[:a.limit or 130]
    print("papers to do:", len(todo), flush=True)
    def one(t):
        ax, out, doc, cs = t
        try: its = verify(ask(doc["title"], links.get(ax, [])[:12], cs), cs)
        except Exception as e: print("fail", ax, str(e)[:120], flush=True); return 0
        os.makedirs(os.path.dirname(out), exist_ok=True)
        json.dump({"paper": ax, "input_sha": doc["input_sha"], "model": MODEL, "version": VER, "n_chunks": len(cs), "items": its}, open(out, "w"), indent=1)
        return len(its)
    with obs.run("extract", item="f7-contam", params={"script": "extract_contam"}) as r:
        n = 0
        with cf.ThreadPoolExecutor(WIDE) as ex:
            for i, k in enumerate(ex.map(one, todo)):
                n += k
                if i % 20 == 0: print(i, "papers", n, "items", flush=True); r.metric("papers", i); r.metric("items", n)
        r.metric("papers", len(todo)); r.metric("items", n)
if __name__ == "__main__": main()
