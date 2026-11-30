#!/usr/bin/env python3 -I
"""Dataset nutrition-label extraction (#/dataset label): Haiku pulls the label fields that the registry tables lack from the parsed dataset paper
(library/arxiv/*/*/parsed/doc.json) and the HF card. Every value must come with a quote; a quote that is not a substring of the text we sent is dropped
(no ungrounded value reaches the label). Cache: data/datacards/llm.jsonl (one line per dataset). Resumable; max 2 concurrent `claude -p`.
  .venv/bin/python -I py/datacard_extract.py run [N]      extract up to N not-yet-done datasets (default all)
  .venv/bin/python -I py/datacard_extract.py ctx <id>     print the context that would be sent"""
import os, sys, json, re, time, subprocess, hashlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, obs
from concurrent.futures import ThreadPoolExecutor
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "data", "datacards", "llm.jsonl")
LIB = os.path.realpath(os.path.join(ROOT, "library"))
FIELDS = {
 "cc_dumps": "Common Crawl snapshots/dumps used (range, e.g. 'CC-MAIN-2013-20 to 2024-18') or other web crawl dates",
 "dedup": "deduplication method (exact / MinHash / suffix array / URL / Bloom filter ...) and its scope (per dump, global)",
 "filter_heuristic": "rule-based filters (length, symbol ratios, Gopher/C4 rules, language id ...)",
 "filter_classifier": "model-based quality/domain filter: name the classifier (fastText, FineWeb-Edu classifier, reward model, LLM judge ...)",
 "pii": "personal-information handling (regex scrubbing, NER, anonymisation, none stated)",
 "toxicity": "toxicity / NSFW / safety filtering or labelling",
 "synthetic": "share of synthetic (model-generated) data as a number in percent if stated, plus the generator model(s) / teacher",
 "decontam": "benchmark decontamination method",
 "license_code": "licence of the PIPELINE CODE (curation/processing code released by the authors), with repo URL; not the data licence",
 "license_data": "licence of the DATA as stated in the paper or card",
 "languages": "languages covered and shares if stated",
}
SYS = ("You read excerpts of a dataset paper and dataset card and fill a nutrition label. Reply with ONE JSON object and nothing else. Keys: " + ", ".join(FIELDS) +
 ". Each value is null if the excerpts do not say, else {\"value\": short factual string (max 160 chars), \"quote\": an EXACT contiguous substring (max 220 chars) copied from the excerpts that supports it, "
 "\"where\": the [bracket tag] of the excerpt it came from}. Never infer from your own knowledge; only what the excerpts state. Field meanings: " +
 "; ".join("%s = %s" % kv for kv in FIELDS.items()) + ".")
KEYS = re.compile(r"dedup|minhash|filter|classif|fasttext|heuristic|common ?crawl|cc-main|dump|snapshot|pii|personal|toxic|nsfw|safety|synthetic|generated|rewrit|decontam|licen[cs]e|released|github|apache|odc|cc-by|language|multilingual|english|token|quality", re.I)
def _c():
    c = pgdb.connect("file:%s?mode=ro" % pgdb.DSN, uri=True); c.row_factory = pgdb.Row; return c
def paper_chunks(c, did):
    out = []
    for r in c.execute("select p.arxiv_id, p.title from dataset_papers dp join papers p on p.id = dp.paper_id where dp.dataset_id = %d and p.arxiv_id is not null" % did):
        a = r["arxiv_id"].split("v")[0]; f = os.path.join(LIB, "arxiv", a.split(".")[0], a, "parsed", "doc.json")
        if not os.path.exists(f): continue
        try: d = json.load(open(f))
        except Exception: continue
        for ch in d.get("chunks", []): out.append((a, ch.get("anchor"), ch.get("text") or ""))
    return out
def context(c, did, budget=9000):
    d = c.execute("select name, card_text, description from datasets where id = %d" % did).fetchone()
    parts = []; used = 0
    ch = paper_chunks(c, did); sc = []
    for a, an, t in ch:
        k = len(KEYS.findall(t))
        if k: sc.append((k / (len(t) ** 0.3 + 1), a, an, t))
    sc.sort(reverse=True)
    for _, a, an, t in sc:
        t = t[:1400]
        if used + len(t) > budget * 0.65: break
        parts.append("[paper %s#%s] %s" % (a, an, t)); used += len(t)
    card = d["card_text"] or ""
    if card:
        rest = budget - used; paras = [p for p in re.split(r"\n\s*\n", card) if p.strip()]
        keep = []; u = 0
        for i, p in enumerate(paras):
            if i < 3 or KEYS.search(p):
                if u + len(p[:1200]) > rest: break
                keep.append(p[:1200]); u += len(p[:1200])
        if keep: parts.append("[card] " + "\n\n".join(keep))
    return "\n\n".join(parts), bool(ch), bool(card)
def _env():
    e = {k: v for k, v in os.environ.items() if k not in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL")}; return e
def ask(model, prompt):
    r = subprocess.run(["claude", "-p", "--model", model, "--output-format", "json", prompt], capture_output=True, text=True, timeout=240, cwd="/tmp", env=_env())
    j = json.loads(r.stdout); u = j.get("usage") or {}
    try: obs.llm(model, (u.get("input_tokens") or 0) + (u.get("cache_read_input_tokens") or 0) + (u.get("cache_creation_input_tokens") or 0), u.get("output_tokens") or 0, usd=j.get("total_cost_usd"))
    except Exception: pass
    return j.get("result") or ""
def parse(txt):
    m = re.search(r"\{.*\}", txt, re.S)
    return json.loads(m.group(0)) if m else {}
def norm(s): return re.sub(r"\s+", " ", (s or "").replace("*", "").replace("`", "")).strip().lower()
def ground(reply, ctx):
    n = norm(ctx); out = {}
    for k in FIELDS:
        v = reply.get(k)
        if not isinstance(v, dict) or not v.get("value") or not v.get("quote"): continue
        q = norm(v["quote"])
        if len(q) < 8 or q not in n: continue
        out[k] = {"value": str(v["value"])[:200], "quote": str(v["quote"])[:260], "where": str(v.get("where") or "")[:60]}
    return out
def one(did, name, ctx):
    try:
        rep = parse(ask("haiku", SYS + "\n\nDataset: %s\n\nExcerpts:\n%s" % (name, ctx)))
        return {"id": did, "name": name, "sha": hashlib.sha1(ctx.encode()).hexdigest()[:12], "fields": ground(rep, ctx), "n_claimed": sum(1 for k in FIELDS if rep.get(k)), "model": "haiku", "ts": int(time.time())}
    except Exception as e: return {"id": did, "name": name, "error": str(e)[:200]}
def main():
    c = _c(); cmd = sys.argv[1] if len(sys.argv) > 1 else "run"
    if cmd == "ctx": print(context(c, int(sys.argv[2]))[0]); return
    done = set()
    if os.path.exists(OUT):
        for l in open(OUT):
            try:
                r = json.loads(l)
                if "error" not in r: done.add(r["id"])
            except Exception: pass
    # training datasets with a paper or a card, those with a paper / known pipeline first
    rows = [dict(r) for r in c.execute("select d.id, d.name, (select count(*) from dataset_papers p where p.dataset_id = d.id) np, (select count(*) from pipeline_steps s where s.dataset_id = d.id) ns, "
        "(select count(*) from model_datasets m where m.dataset_id = d.id) nm from datasets d where coalesce(d.kind, '') not like 'eval%' and (d.card_text is not null or exists (select 1 from dataset_papers p where p.dataset_id = d.id))")]
    rows.sort(key=lambda r: -(r["np"] > 0) * 1000 - r["ns"] * 10 - r["nm"])
    lim = int(sys.argv[2]) if len(sys.argv) > 2 else 10**9
    todo = []
    for r in rows:
        if r["id"] in done: continue
        ctx, hp, hc = context(c, r["id"])
        if len(ctx) < 300: continue
        todo.append((r["id"], r["name"], ctx))
        if len(todo) >= lim: break
    print("todo", len(todo), flush=True)
    with obs.run("extract", item="datacards", params={"n": len(todo)}) as run, ThreadPoolExecutor(2) as ex, open(OUT, "a") as fh:
        for i, res in enumerate(ex.map(lambda t: one(*t), todo)):
            fh.write(json.dumps(res, ensure_ascii=False) + "\n"); fh.flush()
            if i % 10 == 0: print(i, res.get("name"), len(res.get("fields", {})), res.get("error", ""), flush=True)
if __name__ == "__main__": main()
