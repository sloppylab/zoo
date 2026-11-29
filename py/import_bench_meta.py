#!/usr/bin/env python3
"""Standardized benchmark cards from Hugging Face dataset metadata (tag `benchmark`, full=true).
usage: python3 -I py/import_bench_meta.py registry.db
Fills benchmark_info (license, languages, modalities, size bucket, arxiv, likes/downloads, taxonomy, headline) and
benchmark_links (dataset, paper). Taxonomy = controlled vocabulary in BENCH_STANDARD.md section 9."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, re, pgdb, sys, time, urllib.request

UA = {"User-Agent": "model-registry-edu"}
def get(url, tries=4):
    for i in range(tries):
        try:
            r = urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=90); return r.read(), r.headers
        except Exception: time.sleep(2 * (i + 1))
    raise RuntimeError(url)

TAXONOMY = ["knowledge", "reasoning", "math", "coding", "agentic", "safety", "long_context", "multilingual", "multimodal_vision", "multimodal_audio",
            "multimodal_video", "instruction_following", "factuality", "science", "domain_professional", "retrieval_rag", "human_preference", "language_understanding",
            "generation_quality", "efficiency", "other"]
RULES = [  # (taxonomy, regex over id+tags+description head) - first match wins; order matters
 ("agentic", r"agent|tool.?use|terminal|swe[-_ ]?bench|web.?arena|browse|osworld|computer.?use|mcp|tau.?bench|gaia|workflow"),
 ("coding", r"code|coding|humaneval|mbpp|programming|livecodebench|leetcode|text.?to.?sql|\bsql\b|software"),
 ("math", r"\bmath|aime|gsm8k|olympiad|theorem|proof|arithmetic|algebra|geometry|amc\b|hmmt"),
 ("safety", r"safety|harm|toxic|jailbreak|red.?team|bias|fairness|refus|truthful|hallucin|sycophan|alignment|misuse|privacy|security"),
 ("long_context", r"long.?context|needle|haystack|\bruler\b|long.?bench|1m token|128k"),
 ("multimodal_video", r"video"), ("multimodal_audio", r"audio|speech|asr|voice|\bmusic"),
 ("multimodal_vision", r"vqa|visual|vision|image|ocr|chart|multimodal|\bvl\b|screenshot|gui"),
 ("instruction_following", r"instruction.?follow|ifeval|constraint|format.?follow|multi.?turn chat"),
 ("retrieval_rag", r"retriev|rag\b|embedding|rerank|search|open.?domain qa|citation"),
 ("human_preference", r"preference|arena|reward.?model|rlhf|pairwise|elo"),
 ("science", r"scien|physics|chemistry|biolog|medic|clinical|health|pubmed|materials|astronom|geolog|climate|genom|protein"),
 ("domain_professional", r"legal|law\b|financ|bank|accounting|tax|insurance|enterprise|business|education|exam\b|patent|real.?estate|cyber|hr\b"),
 ("multilingual", r"multilingual|translation|\bwmt|flores|cross.?lingual|low.?resource|arabic|chinese|japanese|korean|hindi|indic|african|german|french|spanish|russian|turkish|vietnam|thai|persian|polish|portuguese|italian|dutch|indonesian"),
 ("factuality", r"factual|simpleqa|fact.?check|knowledge.?graph|trivia|closed.?book"),
 ("reasoning", r"reason|logic|commonsense|puzzle|planning|inference|causal|deduct|abstract|arc[-_ ]?agi|spatial|temporal|analog|riddle"),
 ("knowledge", r"knowledge|mmlu|\bqa\b|question.?answering|multiple.?choice|trivia|exam"),
 ("language_understanding", r"nli|entail|sentiment|classification|\bglue\b|reading.?comprehension|summariz|paraphrase|ner\b|parsing|linguistic"),
 ("generation_quality", r"creative|writing|story|dialog|conversation|role.?play|generation")]
def taxonomy(blob):
    b = blob.lower()
    for t, rx in RULES:
        if re.search(rx, b): return t
    return "other"

def tagvals(tags, prefix): return [t[len(prefix):] for t in tags if t.startswith(prefix)]

def main(dbp):
    db = pgdb.connect(dbp); db.execute("PRAGMA foreign_keys=ON")
    hf_src = db.execute("select id from sources where name='bc_hf'").fetchone()[0]
    by_hf = {h: i for i, h in db.execute("select id,hf_dataset_id from benchmarks where hf_dataset_id is not null")}
    url = "https://huggingface.co/api/datasets?filter=benchmark&limit=1000&sort=likes&direction=-1&full=true"
    rows = []
    while url:
        b, h = get(url); rows += json.loads(b)
        m = re.search(r'<([^>]+)>;\s*rel="next"', h.get("Link", "") or ""); url = m.group(1) if m else None
        print("fetched", len(rows), flush=True)
    rows.sort(key=lambda x: -(x.get("likes") or 0)); n = 0
    for rank, x in enumerate(rows, 1):
        bid = by_hf.get(x["id"])
        if not bid: continue
        tags = x.get("tags") or []; card = x.get("cardData") or {}
        lic = (tagvals(tags, "license:") or [card.get("license")])[0] if (tagvals(tags, "license:") or card.get("license")) else None
        if isinstance(lic, list): lic = lic[0] if lic else None
        langs = ",".join(tagvals(tags, "language:")[:12]) or None
        mods = ",".join(tagvals(tags, "modality:")) or None
        size = (tagvals(tags, "size_categories:") or [None])[0]
        arx = (tagvals(tags, "arxiv:") or [None])[0]
        tcat = ",".join(tagvals(tags, "task_categories:")) or None
        desc = re.sub(r"\s+", " ", x.get("description") or "").strip()[:600] or None
        ctags = " ".join(card.get("tags") or []) if isinstance(card.get("tags"), list) else ""
        names = " ".join([x["id"].replace("-", " ").replace("_", " "), str(card.get("pretty_name") or ""), ctags, " ".join(t for t in tags if t.startswith(("task_ids:", "benchmark:")))])
        tax = taxonomy(names)
        if tax == "other": tax = taxonomy(names + " " + (tcat or "") + " " + (desc or "")[:260])
        official = any(t in ("benchmark:official",) for t in tags)
        likes, dl = x.get("likes") or 0, x.get("downloads") or 0
        headline = int(official or likes >= 100 or dl >= 50000)
        yr = int(x["createdAt"][:4]) if x.get("createdAt") else None
        db.execute("""INSERT INTO benchmark_info(benchmark_id,description,taxonomy,task_types,languages,modalities,license,size_bucket,arxiv_id,year,org,hf_likes,hf_downloads,popularity_rank,headline,gated,info_source,updated_at)
          VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,date('now'))
          ON CONFLICT(benchmark_id) DO UPDATE SET description=coalesce(excluded.description,benchmark_info.description),taxonomy=excluded.taxonomy,task_types=excluded.task_types,languages=excluded.languages,
            modalities=excluded.modalities,license=excluded.license,size_bucket=excluded.size_bucket,arxiv_id=excluded.arxiv_id,year=excluded.year,org=excluded.org,hf_likes=excluded.hf_likes,
            hf_downloads=excluded.hf_downloads,popularity_rank=excluded.popularity_rank,headline=max(benchmark_info.headline,excluded.headline),gated=excluded.gated,info_source=excluded.info_source,updated_at=excluded.updated_at""",
          (bid, desc, tax, tcat, langs, mods, lic, size, arx, yr, x.get("author"), likes, dl, rank, headline, 0 if x.get("gated") in (False, "False", None) else 1, "hf_api"))
        db.execute("INSERT OR IGNORE INTO benchmark_links VALUES (?,?,?,?,?)", (bid, "dataset", f"https://huggingface.co/datasets/{x['id']}", "Hugging Face", hf_src))
        if arx: db.execute("INSERT OR IGNORE INTO benchmark_links VALUES (?,?,?,?,?)", (bid, "paper", f"https://arxiv.org/abs/{arx}", "arXiv", hf_src))
        if official: db.execute("INSERT OR IGNORE INTO benchmark_links VALUES (?,?,?,?,?)", (bid, "homepage", f"https://huggingface.co/datasets/{x['id']}", "HF official benchmark", hf_src))
        n += 1
    db.commit(); print("benchmark_info rows from HF:", n)
    print(db.execute("select taxonomy,count(*),sum(headline) from benchmark_info group by 1 order by 2 desc").fetchall())
if __name__ == "__main__": main(sys.argv[1])
