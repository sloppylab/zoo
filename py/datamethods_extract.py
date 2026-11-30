#!/usr/bin/env python3 -I
"""Haiku extraction for the three dataset-method features (f9). LLM = Haiku via the Claude CLI on the subscription (scripts/pilot/llm_claude.py), 2 workers max.
  python3 -I py/datamethods_extract.py mix [--only 2512.13961,...]     data-mixing evidence from parsed papers -> data/datamethods/mix/<arxiv>.json
  python3 -I py/datamethods_extract.py ledger [--limit N] [--only id,id]  per dataset: synthetic ledger + reproducibility facts -> data/datamethods/ledger/<id>.json
Every claim carries a verbatim quote that must be found in the text given to the model; unverified items are dropped. Cached: re-runs cost nothing."""
import os, sys, re, json, subprocess, concurrent.futures as cf
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE); sys.path.insert(0, os.path.join(os.path.dirname(HERE), "scripts", "pilot"))
import pgdb, llm_claude
ROOT = os.path.dirname(HERE); OUT = os.path.join(ROOT, "data", "datamethods")
WORKERS = 2
def norm(s): return " ".join(re.sub(r"[^a-z0-9%.]+", " ", (s or "").lower()).split())
def ok_quote(q, text): q = norm(q); return len(q) >= 12 and q in norm(text)
def swap_ok():
    o = subprocess.run(["sysctl", "-n", "vm.swapusage"], capture_output=True, text=True).stdout
    m = re.search(r"used = ([\d.]+)M", o); return not m or float(m.group(1)) < 2000
def jparse(t):
    t = t.strip(); m = re.search(r"\[.*\]|\{.*\}", t, re.S)
    return json.loads(m.group(0)) if m else None

MIX_PAPERS = """2512.13961 2501.00656 2504.11393 2502.02737 2406.11794 2407.21783 2402.00159 2503.12294 2412.17743 2409.02060 2506.05209 2509.25531 2402.00786 2610.15542 2509.14233
2610.19331 2609.00791 2512.06201 2312.06550 2412.06845 2411.04905 2506.07900 2402.17834 2310.10631 2507.18013 2412.02595 2506.14111 2509.09009 2411.15124 2301.13688 2512.20848 2505.09388
2604.03444 2609.37891 2303.18223 2101.00027 2406.17557 2404.14219 2412.15115 2410.12881""".split()
MIXQ = ("mixture | mixing | mix | proportions | domain | domains | upsample | upsampled | annealing | anneal | proxy | swarm | ablation | ablations | reweight | reweighting | doremi | regmix | olmix | optimal | optimize | optimized")
MIX_SYS = """You extract evidence about DATA-MIXING METHODS (choosing pretraining/mid-training data domain proportions) from excerpts of one paper. Output ONLY a JSON array (maybe empty).
Item schema: {"method": name of the mixing method or practice (e.g. DoReMi, RegMix, Olmix, DoGE, data-mixing laws, proxy-model swarm, annealing ablation, hand-tuned mix, upsampling), "role": "own" if this paper proposes/uses it or "cited" if it only mentions someone else's result,
"gain": short text of the reported gain vs baseline mix (include numbers), "gain_value": number or null, "gain_unit": one of "avg_points" (benchmark score points), "pct_relative", "token_efficiency_x" (x times fewer tokens/compute for same quality), "loss" , or null, "baseline": what it was compared against, "benchmark": which metric/benchmark, "scale_params": model size in parameters as a number or null (e.g. 1.2e9), "scale_tokens": training tokens as number or null, "method_cost": compute cost of the method itself (e.g. number of proxy runs, GPU hours, % of final compute) or null, "open_code": true/false/null (is code for the METHOD released, only if stated), "quote": ONE verbatim sentence copied exactly from the excerpts supporting it, "anchor": the [anchor] id of the excerpt}.
Only include items where the excerpts really state something about choosing/optimizing data mixes or mix ablations. Never invent numbers; use null when not stated."""

ABS_PAPERS = """2305.10429 2310.15393 2403.16952 2405.14908 2407.01492 2410.11820 2411.05735 2504.13161 2507.15640 2604.07963 2601.13588 2606.03773 2506.10952 2606.07597 2606.14971 2605.30348 2404.07177 2403.08370 2504.16511 2312.02406 2406.01477 2407.20177""".split()
def abs_one(aid):
    f = os.path.join(OUT, "mix", aid + ".json")
    if os.path.exists(f): return aid, "cached"
    db = pgdb.connect(os.path.join(ROOT, "registry.db"))
    p = db.execute("select id,title,abstract from papers where arxiv_id=?", (aid,)).fetchone()
    if not p or not p[2]: return aid, "no abstract"
    txt, u = llm_claude.chat(MIX_SYS, "Paper: %s (arXiv %s). ONLY the abstract is available (paper not parsed); anchor is \"abstract\".\n\nExcerpts:\n[abstract] %s" % (p[1], aid, p[2]), "haiku")
    try: items = jparse(txt) or []
    except Exception: return aid, "bad json"
    keep = [i for i in items if isinstance(i, dict) and i.get("method") and ok_quote(i.get("quote", ""), p[2])]
    json.dump({"arxiv": aid, "title": p[1], "source": "abstract", "n_raw": len(items), "items": keep}, open(f, "w"), indent=1)
    return aid, "%d/%d" % (len(keep), len(items))

def mix_one(aid):
    f = os.path.join(OUT, "mix", aid + ".json")
    if os.path.exists(f): return aid, "cached"
    db = pgdb.connect(os.path.join(ROOT, "registry.db"))
    p = db.execute("select id,title from papers where arxiv_id=?", (aid,)).fetchone()
    if not p: return aid, "no paper"
    rows = db.execute("select anchor,text from paper_chunks where paper_id=? and tsv @@ to_tsquery('english',?) order by ts_rank(tsv,to_tsquery('english',?)) desc limit 9", (p[0], MIXQ, MIXQ)).fetchall()
    if not rows: return aid, "no chunks"
    ex = "\n\n".join("[%s] %s" % (a, t[:1500]) for a, t in rows); alltext = " ".join(t[:1500] for a, t in rows)
    txt, u = llm_claude.chat(MIX_SYS, "Paper: %s (arXiv %s)\n\nExcerpts:\n%s" % (p[1], aid, ex), "haiku")
    try: items = jparse(txt) or []
    except Exception as e: return aid, "bad json"
    keep = [i for i in items if isinstance(i, dict) and i.get("method") and ok_quote(i.get("quote", ""), alltext)]
    json.dump({"arxiv": aid, "title": p[1], "n_raw": len(items), "items": keep}, open(f, "w"), indent=1)
    return aid, "%d/%d" % (len(keep), len(items))

LED_SYS = """You audit ONE dataset for (A) synthetic content and (B) reproducibility, from its Hugging Face card, registry facts and excerpts of its paper. Output ONLY one JSON object:
{"synthetic": "none" | "partly" | "fully" | "unknown",
 "synthetic_share": percent 0-100 of tokens/samples that are model-generated, or null,
 "generators": [{"model": exact generator model name+size as stated (e.g. "Mixtral-8x7B-Instruct"), "role": what it did}],
 "method": array of any of "rephrasing","textbook_generation","qa_generation","reasoning_distillation","instruction_generation","translation","augmentation","other",
 "synth_quote": verbatim sentence supporting the synthetic claims or null,
 "repro": {"code": true|false|null (pipeline/processing code published, e.g. a GitHub repo for building THIS dataset), "code_url": url or null, "code_quote": verbatim or null,
           "raw_sources": true|false|null (raw inputs - crawl snapshots, source corpora, seed prompts - are named and obtainable), "raw_quote": verbatim or null,
           "config": true|false|null (exact filter thresholds / configs / seeds / prompts are published), "config_quote": verbatim or null,
           "rebuild": true|false|null (a third party could rebuild it from the published code+inputs, rather than only download the result), "rebuild_quote": verbatim or null}}
Rules: use null/"unknown" when the text does not say. Quotes must be copied EXACTLY from the given text. A dataset made only by humans/crawling is "none". Human-annotated data is not synthetic. Be strict: "code" is true only if a processing/generation repo is mentioned, not merely a training repo."""

def led_src(db, did):
    d = db.execute("select name,hf_id,description,card_text,kind,url from datasets where id=?", (did,)).fetchone()
    rel = db.execute("select r.relation,p.name from dataset_relations r join datasets p on p.id=r.parent_id where r.child_id=?", (did,)).fetchall()
    st = db.execute("select step_type,tool,notes from pipeline_steps where dataset_id=? order by step_order limit 15", (did,)).fetchall()
    pap = db.execute("select p.id,p.arxiv_id,p.title from dataset_papers dp join papers p on p.id=dp.paper_id where dp.dataset_id=?", (did,)).fetchall()
    chunks = []
    q = "synthetic | generated | generate | rephrase | rephrased | rewrite | distill | distilled | github | released | pipeline | seed | prompts | threshold | reproduce"
    for pid, aid, title in pap[:2]:
        for a, t in db.execute("select anchor,text from paper_chunks where paper_id=? and tsv @@ to_tsquery('english',?) order by ts_rank(tsv,to_tsquery('english',?)) desc limit 3", (pid, q, q)).fetchall():
            chunks.append("[paper %s] %s" % (aid, t[:1000]))
    card = (d[3] or "")[:4500]
    src = "Card:\n%s\n\nRegistry description: %s\nRelations: %s\nPipeline steps: %s\n\nPaper excerpts:\n%s" % (card, (d[2] or "")[:500], rel, [tuple(x) for x in st], "\n".join(chunks))
    has = len(card) >= 80 or chunks or d[2]
    return d, src, has

def led_post(did, d, src, o):
    o["id"] = did; o["name"] = d[0]
    r = o.get("repro") or {}
    for vk, qk in (("code", "code_quote"), ("raw_sources", "raw_quote"), ("config", "config_quote"), ("rebuild", "rebuild_quote")):
        if r.get(vk) and not ok_quote(r.get(qk) or "", src): r[vk + "_unverified"] = True
    if o.get("synthetic") in ("partly", "fully") and not ok_quote(o.get("synth_quote") or "", src): o["synth_unverified"] = True
    json.dump(o, open(os.path.join(OUT, "ledger", str(did) + ".json"), "w"), indent=1)

def led_batch(ids):
    ids = [i for i in ids if not os.path.exists(os.path.join(OUT, "ledger", str(i) + ".json"))]
    if not ids: return ids, "cached"
    db = pgdb.connect(os.path.join(ROOT, "registry.db")); S = {}; parts = []
    for did in ids:
        d, src, has = led_src(db, did)
        if not has: json.dump({"id": did, "name": d[0], "no_text": True}, open(os.path.join(OUT, "ledger", str(did) + ".json"), "w")); continue
        S[did] = (d, src); parts.append("=== DATASET id=%d: %s (%s), kind=%s ===\n%s" % (did, d[0], d[1], d[4], src))
    if not S: return ids, "no text"
    txt, u = llm_claude.chat(LED_SYS.replace("Output ONLY one JSON object:", "Several datasets follow, separated by === lines. Output ONLY a JSON array with one object per dataset, each object also having the key \"id\" (integer from its header). Object schema:"), "\n\n".join(parts), "haiku", timeout=900)
    try: arr = jparse(txt)
    except Exception: return ids, "bad json"
    if isinstance(arr, dict): arr = [arr]
    n = 0
    for o in arr or []:
        try: did = int(o.get("id"))
        except Exception: continue
        if did in S: led_post(did, S[did][0], S[did][1], o); n += 1
    return ids, "%d/%d" % (n, len(S))

def main():
    a = sys.argv[1:]; mode = a[0]; only = None; lim = None
    if "--only" in a: only = a[a.index("--only") + 1].split(",")
    if "--limit" in a: lim = int(a[a.index("--limit") + 1])
    if mode == "abs": jobs = [(abs_one, x) for x in (only or ABS_PAPERS)]
    elif mode == "mix": jobs = [(mix_one, x) for x in (only or MIX_PAPERS)]
    else:
        db = pgdb.connect(os.path.join(ROOT, "registry.db"))
        ids = [int(r[0]) for r in db.execute("select id from datasets order by (case when kind like 'eval%' then 1 else 0 end), downloads desc nulls last, id").fetchall()]
        ids = [int(x) for x in only] if only else ids
        if lim: ids = ids[:lim]
        jobs = [(led_batch, ids[k:k + 3]) for k in range(0, len(ids), 3)]
    n = 0
    with cf.ThreadPoolExecutor(WORKERS) as ex:
        futs = []
        for fn, x in jobs:
            if not swap_ok(): print("swap high, stop"); break
            futs.append(ex.submit(fn, x))
            while sum(1 for f in futs if not f.done()) >= WORKERS * 2: cf.wait(futs, return_when=cf.FIRST_COMPLETED); 
        for f in futs:
            try: print(*f.result(), flush=True)
            except Exception as e: print("ERR", str(e)[:150], flush=True)
if __name__ == "__main__": main()
