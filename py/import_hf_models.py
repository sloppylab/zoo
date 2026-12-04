#!/usr/bin/env python3
"""Sync Hugging Face model repos.
usage: py/import_hf_models.py refresh [N=all]  for the N stalest of every registered open-weights repo: GET /api/models/<repo> (small JSON, no weights) and update
                                          models.hf_last_modified, models.gated and extra.hf_stats {downloads, likes, fetched}.
       py/import_hf_models.py discover   for every HF org already in the registry: newest text-generation repos (createdAt desc) that are not registered
                                          and not quant/adapter re-uploads are appended to seeds/models/hf_candidates.txt. Nothing is added to the registry:
                                          review the list, then `py/add_many.sh seeds/models/hf_candidates.txt`.
HF_TOKEN comes from secrets/env (py/hfnet.py). Prints counts; never deletes."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, re, time, datetime, pgdb, hfnet
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CAND = os.path.join(ROOT, "seeds", "models", "hf_candidates.txt")
SKIP = re.compile(r"(gguf|awq|gptq|bnb|fp8|int4|int8|mlx|lora|adapter|onnx|exl2|quant|-4bit|-8bit|nvfp4|w4a16|w8a8)", re.I)
REPO = re.compile(r"^[\w.-]+/[\w.-]+$")

def get(url):
    with hfnet.urlopen(url) as r: return json.load(r)

def repos(db):
    out = {}
    for slug, ext in db.execute("""SELECT m.slug,(SELECT external_id FROM external_ids e WHERE e.model_id=m.id AND e.external_id LIKE '%/%' LIMIT 1)
                                   FROM models m WHERE m.access_type<>'api_only'""").fetchall():
        r = (ext or "").split(" ")[0]
        if REPO.match(r): out[slug] = r
    return out

EXPAND = "expand%5B%5D=downloads&expand%5B%5D=likes&expand%5B%5D=lastModified&expand%5B%5D=gated&expand%5B%5D=baseModels"   # ~150 B per repo instead of ~150 KB


def refresh(limit=100000, workers=8):
    """Every registered open repo in one run: tiny expand= requests, `workers` in parallel (the hfnet back-off handles 429). Stalest first when limited."""
    from concurrent.futures import ThreadPoolExecutor
    db = pgdb.connect("x"); now = datetime.datetime.now(datetime.timezone.utc).strftime("%F %T")
    fetched = dict(db.execute("SELECT slug, COALESCE(extra->'hf_stats'->>'fetched','') FROM models").fetchall())
    todo = sorted(repos(db).items(), key=lambda kv: fetched.get(kv[0], ""))[:limit]
    def one(kv):
        try: return kv, get(f"https://huggingface.co/api/models/{kv[1]}?{EXPAND}")
        except Exception as e: return kv, str(e)[:60]
    n = bad = links = 0; ids = dict(db.execute("SELECT slug, id FROM models").fetchall()); by_repo = {r.lower(): sl for sl, r in repos(db).items()}; missing = {}
    with ThreadPoolExecutor(workers) as ex:
        for (slug, repo), j in ex.map(one, todo):
            if isinstance(j, str): bad += 1; print("skip", repo, j); continue
            lm = (j.get("lastModified") or "")[:10] or None
            stats = json.dumps({"downloads": j.get("downloads"), "likes": j.get("likes"), "fetched": now})
            db.execute("""UPDATE models SET hf_last_modified=COALESCE(?,hf_last_modified), gated=?,
                          extra=jsonb_set(COALESCE(extra,'{}'::jsonb),'{hf_stats}',?::jsonb) WHERE slug=?""", (lm, 1 if j.get("gated") else 0, stats, slug))
            n += 1
            bm = j.get("baseModels") or {}; rel = bm.get("relation")   # lineage from the card's base_model: finetune / merge only (quantized and adapter are not new models)
            for b in (bm.get("models") or []) if rel in ("finetune", "merge") else []:
                par = by_repo.get(b["id"].lower())
                if par and par != slug:
                    db.execute("INSERT OR IGNORE INTO model_relations(child_id,parent_id,relation) VALUES (?,?,?)", (ids[slug], ids[par], rel)); links += 1
                elif not par: missing[b["id"]] = missing.get(b["id"], 0) + 1
    seen = {l.strip().lower() for l in open(CAND) if l.strip()} if os.path.exists(CAND) else set()
    add = [b for b in missing if b.lower() not in seen and not SKIP.search(b)]   # parents of registered models that the registry lacks
    if add:
        with open(CAND, "a") as f: f.write("".join(b + "\n" for b in add))
    db.commit(); print(f"hf-models refresh: {n} updated, {bad} failed, of {len(todo)}; base-model links {links}, {len(add)} missing parents -> candidates")

PIPES = {"text-generation", "image-text-to-text", "any-to-any", "text2text-generation", "video-text-to-text", "audio-text-to-text", "feature-extraction", None}
BASE = re.compile(r"^base_model:([\w.-]+/[\w.-]+)$")   # plain base_model tag; quantized:/finetune:/adapter: variants carry an extra segment


def discover():
    """Three feeds, merged: (1) newest repos of every org already in the registry (any LLM-ish pipeline tag, last 14 days);
    (2) HF trending: originals (no base_model tag) from ANY org, so new labs show up; (3) base models that trending derivatives point to
    (finds the original when only its quants/finetunes are trending, e.g. baselabs/elephant-1)."""
    db = pgdb.connect("x"); rp = repos(db); have = {r.lower() for r in rp.values()}
    have |= {r[0].lower() for r in db.execute("SELECT slug FROM models").fetchall()}
    seen = {l.strip().lower() for l in open(CAND) if l.strip()} if os.path.exists(CAND) else set()
    since = (datetime.date.today() - datetime.timedelta(days=14)).isoformat(); new = []; bases = {}
    def take(r, why):
        if r.lower() in have or r.split("/")[1].lower() in have or r.lower() in seen or SKIP.search(r): return
        new.append(r); seen.add(r.lower()); print("  +", r, why)
    orgs = sorted({r.split("/")[0] for r in rp.values()})
    for o in orgs:
        try: lst = get(f"https://huggingface.co/api/models?author={o}&sort=createdAt&direction=-1&limit=15")
        except Exception as e: print("skip org", o, str(e)[:60]); continue
        for m in lst:
            if (m.get("createdAt") or "")[:10] >= since and m.get("pipeline_tag") in PIPES: take(m["id"], "(org)")
        time.sleep(0.2)
    for pipe in ("text-generation", "image-text-to-text"):
        try: lst = get(f"https://huggingface.co/api/models?pipeline_tag={pipe}&sort=trendingScore&direction=-1&limit=200")
        except Exception as e: print("skip trending", pipe, str(e)[:60]); continue
        for m in lst:
            tags = m.get("tags") or []; bm = [b.group(1) for t in tags if (b := BASE.match(t))]
            if not bm and (m.get("createdAt") or "")[:10] >= since: take(m["id"], "(trending original)")
            for b in bm: bases[b] = bases.get(b, 0) + 1
    for pipe in ("text-generation", "image-text-to-text"):   # newest 1000 per pipeline (about a day): derivatives (quants, finetunes) reveal originals that are not trending
        try: lst = get(f"https://huggingface.co/api/models?pipeline_tag={pipe}&sort=createdAt&direction=-1&limit=1000")
        except Exception as e: print("skip newest", pipe, str(e)[:60]); continue
        for m in lst:
            for t in m.get("tags") or []:
                if (b := BASE.match(t)): bases[b.group(1)] = bases.get(b.group(1), 0) + 1
    bases = {b: n for b, n in bases.items() if n >= 2 or b.split("/")[0] in {r.split("/")[0] for r in rp.values()}}
    for b, n in sorted(bases.items(), key=lambda kv: -kv[1]):
        if b.lower() in have or b.lower() in seen: continue
        try: j = get(f"https://huggingface.co/api/models/{b}")
        except Exception: continue
        if not any(t.startswith("base_model:") for t in j.get("tags") or []): take(b, f"(base of {n} trending)")   # an original, however old or oddly tagged
        time.sleep(0.2)
    if new:
        with open(CAND, "a") as f: f.write("".join(r + "\n" for r in new))
    print(f"hf-models discover: {len(orgs)} orgs, {len(new)} new candidates -> seeds/models/hf_candidates.txt")

if __name__ == "__main__":
    if len(sys.argv) not in (2, 3) or sys.argv[1] not in ("refresh", "discover"): sys.exit(__doc__)
    refresh(int(sys.argv[2]) if len(sys.argv) > 2 else 100000) if sys.argv[1] == "refresh" else discover()
