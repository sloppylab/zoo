#!/usr/bin/env python3
"""Corpus ancestry / overlap and data-repetition evidence from parsed papers (and HF dataset cards) -> library/arxiv/*/*/extract/{overlap,repeat}.v1.json.
Rules pick candidate paragraphs, Haiku (claude -p, 2 wide) structures them, rules verify (quote verbatim in the paragraph, number occurs in the quote).
usage: .venv/bin/python -I scripts/extract_corpus.py overlap|repeat [--limit N] [--paper ID]"""
import glob, json, os, re, sys, argparse, concurrent.futures as cf
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py")); sys.path.insert(0, os.path.join(ZOO, "scripts", "pilot"))
import pgdb, obs, llm_claude
LIB = os.environ.get("ZOO_LIBRARY") or os.path.join(ZOO, "library")
NAMES = r"FineWeb|DCLM|\bC4\b|Dolma|RedPajama|The Pile|\bPile\b|RefinedWeb|SlimPajama|CulturaX|OSCAR|mC4|TxT360|Nemotron-CC|DataComp|Common ?Crawl|CC-MAIN|Wikipedia|StarCoder|The Stack|peS2o|Books3|OpenWebText|ROOTS|Falcon|Zyda|MAP-CC|CC-100|RefinedWeb|SmolLM|Cosmopedia"
MODES = {
 "overlap": dict(
  cand=[re.compile(NAMES), re.compile(r"overlap|share[sd]?\b|same (source|snapshot|dump|crawl)|derived from|built (from|on|upon)|subset of|snapshots?|dumps?\b|CC-MAIN|filtered (from|version)|re-?process|double[- ]count|in common|also (appear|present|contained)|union of|sourced from|consists of|composed of", re.I)], no=None,
  sys="""You extract facts about where web/text training corpora come from and how they overlap, from a paper's paragraphs. Output ONLY a JSON array (possibly empty).
Item kinds:
 {"i": paragraph number, "kind": "source", "corpus": name as written, "source": canonical upstream: "common_crawl" | "wikipedia" | "github" | "arxiv" | "stackexchange" | "books" | "reddit" | "pubmed" | "patents" | "news" | "youtube" | "other_corpus" | "model_generated" | "other", "source_name": if other_corpus or other, its name (e.g. "C4", "FineWeb"), "relation": "built_from"|"includes"|"filtered_from"|"derived_from"|"reuses", "detail": short text (dump ids / count / date range if stated) or null, "n_dumps": number of Common Crawl dumps/snapshots if stated else null, "first": first dump id or year if stated else null, "last": last dump id or year if stated else null, "quote": VERBATIM <=350 chars}
 {"i":..., "kind": "overlap", "a": corpus A, "b": corpus B, "pct": number or null (percent), "what": "share of A's documents/tokens also found in B" (say which), "method": e.g. "URL match", "MinHash", or null, "quote": VERBATIM}
Only statements the paragraph supports. Use the names as the paper writes them. Numbers must appear in the quote. One item per (corpus, source) or (a, b)."""),
 "repeat": dict(
  cand=[re.compile(r"epochs?\b", re.I), re.compile(r"repeat|multi-epoch|data-constrained|data constrained|unique (data|tokens)|token budget|passes? over|re-?used|re-?visit", re.I)], no=re.compile(r"fine-?tun|SFT|instruction tun", re.I),
  sys="""You extract evidence on repeating pre-training data (multiple epochs over the same tokens) from a paper's paragraphs. Output ONLY a JSON array (possibly empty).
Each item: {"i": paragraph number, "kind": "measurement" (a stated result at a given number of epochs/repeats) | "threshold" (authors state up to N epochs is fine / beyond N it hurts or stops helping) | "recommendation",
 "epochs": number of passes over the unique data (epochs = repeats + 1) or null, "unique_tokens": unique token count as a number (e.g. 1e11) or null, "total_tokens": number or null,
 "data": "web"|"high_quality_web"|"code"|"math"|"synthetic"|"mixed"|"other"|null, "model_params": number or null, "metric": e.g. "validation loss", "avg accuracy" or null,
 "value": number or null, "baseline_value": number (same metric at one epoch / unique data) or null, "effect": "none" | "small_loss" | "degrades" | "gain",
 "claim": one short sentence in your words, "quote": VERBATIM <=350 chars with the numbers}
Only pre-training or continued pre-training; skip fine-tuning epochs and generic mentions. Numbers must appear in the quote."""),
}
def norm(s): return re.sub(r"\s+", " ", s or "").strip()
def ok(M, t): return all(r.search(t) for r in M["cand"]) and not (M["no"] and M["no"].search(t))
def cands(mode, doc):
    M = MODES[mode]; out = [c for c in doc["chunks"] if c.get("kind") in ("para", "caption", "table", "footnote") and ok(M, c["text"])]
    out.sort(key=lambda c: -bool(re.search(r"\d", c["text"])))
    return out[:10]
def ask(mode, title, links, cs):
    u = "Paper: %s\nRegistry names linked to this paper: %s\n\n" % (title, "; ".join(links) or "none") + "\n\n".join("[%d] %s" % (i, norm(c["text"])[:1000]) for i, c in enumerate(cs))
    txt, us = llm_claude.chat(MODES[mode]["sys"], u, "haiku"); obs.llm("haiku", us["prompt_tokens"], us["completion_tokens"])
    m = re.search(r"\[.*\]", txt, re.S); return json.loads(m.group(0)) if m else []
def num(v):
    try: return float(v)
    except Exception: return None
def in_quote(v, q):
    if v is None: return True
    q = q.replace(",", "")
    return any(re.search(r"(?<![\d.])" + re.escape(s) + r"(?!\d)", q) for s in {"%g" % abs(v), "%g" % round(abs(v), 1), "%d" % round(abs(v))}) or (abs(v) >= 1e6 and bool(re.search(r"\d[\d.]*\s?(k|m|b|t|billion|million|trillion|B|M|T)\b", q, re.I)))
def verify(mode, items, cs):
    ok = []
    for it in items:
        try: c = cs[int(it["i"])]
        except Exception: continue
        q = norm(it.get("quote"))
        if not q or q.lower() not in norm(c["text"]).lower(): continue
        it = dict(it); it["anchor"] = c["anchor"]; it["quote"] = q; it.pop("i", None)
        if mode == "overlap":
            if it.get("kind") not in ("source", "overlap"): continue
            if it["kind"] == "overlap":
                it["pct"] = num(it.get("pct"))
                if not in_quote(it["pct"], q): it["pct"] = None
            else: it["n_dumps"] = num(it.get("n_dumps")); it["n_dumps"] = it["n_dumps"] if in_quote(it["n_dumps"], q) else None
        else:
            if it.get("kind") not in ("measurement", "threshold", "recommendation"): continue
            for k in ("epochs", "value", "baseline_value"):
                it[k] = num(it.get(k)); it[k] = it[k] if in_quote(it[k], q) else None
            for k in ("unique_tokens", "total_tokens", "model_params"): it[k] = num(it.get(k))
        ok.append(it)
    return ok
def main():
    ap = argparse.ArgumentParser(); ap.add_argument("mode", choices=list(MODES)); ap.add_argument("--limit", type=int, default=0); ap.add_argument("--paper"); a = ap.parse_args(); mode = a.mode
    db = pgdb.connect(); links = {}
    for r in db.execute("select p.arxiv_id, d.name from dataset_papers dp join papers p on p.id=dp.paper_id join datasets d on d.id=dp.dataset_id union all select p.arxiv_id, m.name from model_papers mp join papers p on p.id=mp.paper_id join models m on m.id=mp.model_id"): links.setdefault(r[0], []).append(r[1])
    todo = []
    for f in sorted(glob.glob(os.path.join(LIB, "arxiv", "*", "*", "parsed", "doc.json"))):
        d = os.path.dirname(os.path.dirname(f)); ax = os.path.basename(d)
        if a.paper and ax != a.paper: continue
        out = os.path.join(d, "extract", "%s.v1.json" % mode); doc = json.load(open(f, encoding="utf-8")); cs = cands(mode, doc)
        if not cs: continue
        if os.path.exists(out) and json.load(open(out)).get("input_sha") == doc["input_sha"]: continue
        todo.append((ax, out, doc, cs))
    todo.sort(key=lambda t: (-(t[0] in links), -len(t[3]))); todo = todo[:a.limit or 120]
    print("papers to do:", len(todo), flush=True)
    def one(t):
        ax, out, doc, cs = t
        try: its = verify(mode, ask(mode, doc["title"], links.get(ax, [])[:12], cs), cs)
        except Exception as e: print("fail", ax, str(e)[:120], flush=True); return 0
        os.makedirs(os.path.dirname(out), exist_ok=True)
        json.dump({"paper": ax, "input_sha": doc["input_sha"], "model": "haiku", "version": "v1", "n_chunks": len(cs), "items": its}, open(out, "w"), indent=1); return len(its)
    with obs.run("extract", item="f7-" + mode, params={"script": "extract_corpus"}) as r:
        n = 0
        with cf.ThreadPoolExecutor(2) as ex:
            for i, k in enumerate(ex.map(one, todo)):
                n += k
                if i % 10 == 0: print(i, "papers", n, "items", flush=True); r.metric("papers", i); r.metric("items", n)
        r.metric("papers", len(todo)); r.metric("items", n)
if __name__ == "__main__": main()
