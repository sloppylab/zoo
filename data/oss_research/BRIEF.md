# Task: document one "true OSS" LLM family for a registry. Research only (web + HF); do NOT touch any local DB.
Definition: a model is TRUE OSS only if ALL of these are open under OSI-style terms (code: OSI license; data: CC0/CC-BY/ODC-By/permissive or exact public sources + build code):
weights, license, pretrain_data, post_train_data (SFT/pref/RL), data_pipeline_code, data_recipe (mix weights, token budgets, thresholds), train_code, hyperparams, tokenizer, eval_code, tech_report.
Bonus: intermediate_ckpts, train_logs, optimizer_state, contamination_report.
Be strict and honest: status per component = open | partial | closed | unknown, with URL evidence and a one-line quote/fact. Never guess numbers; use null when not published. Today is 2026-11-26.
Read primary sources: HF model/dataset cards, GitHub repos, tech report (arXiv), blog. Use WebFetch / WebSearch / curl to HF API (https://huggingface.co/api/...).

## Return ONE JSON object (write it to the file path given in your task, AND show it as final message). Schema:
{
 "family": str, "org": str, "homepage": str,
 "alive": {"verdict": "active|slowing|dormant|dead", "last_model_release": "YYYY-MM-DD", "last_code_commit": "YYYY-MM-DD", "last_data_release": "YYYY-MM-DD", "evidence": str},
 "models": [ {"slug": "<given slug>", "hf_id": str, "variant": "base|instruct|reasoning|...", "context_length": int|null, "knowledge_cutoff": str|null,
    "openness": { "<component>": {"status": "...", "license": "spdx or null", "url": str, "evidence": str} , ...all 11 required + bonus that apply },
    "true_oss": true|false|null, "true_oss_reason": str,
    "stages": [ {"order":int,"name":"pretrain|midtrain|long_context|anneal|sft|dpo|rlvr|distill|merge", "objective":str|null,"tokens":int|null,"seq_len":int|null,"global_batch_tokens":int|null,"steps":int|null,
                 "optimizer":str|null,"lr_peak":float|null,"lr_min":float|null,"lr_schedule":str|null,"warmup_steps":int|null,"weight_decay":float|null,"precision":str|null,"framework":str|null,"hardware":str|null,"gpu_hours":float|null,"init_from_slug":str|null,"source_url":str,
                 "datasets":[ {"hf_id":str|null,"name":str,"role":"pretrain|midtrain|sft|preference|rl","tokens":int|null,"weight":float|null,"epochs":float|null} ] } ],
    "checkpoints": {"intermediate": true|false, "how": str, "count": int|null, "url": str|null},
    "relations": [ {"parent_slug_or_hf_id": str, "relation":"finetune|continued_pretrain|distill|merge|successor"} ] } ],
 "datasets": [ {"hf_id": str|null, "name": str, "url": str, "kind":"pretrain|midtrain|sft|preference|rl|eval|tokenizer", "license": str|null, "tokens": int|null, "docs": int|null, "languages": str|null, "description": str,
    "synthetic": true|false|null, "built_by_code_repo": str|null,
    "components": [ {"name":str,"hf_id":str|null,"share_pct":float|null,"tokens":int|null,"note":str|null} ],   // what is INSIDE this dataset/mix (sources, subsets)
    "pipeline": [ {"order":int,"step_type":"crawl|extract|language_id|heuristic_filter|classifier_filter|dedup_exact|dedup_fuzzy|pii_scrub|decontaminate|synthetic_gen|rewrite|mix|tokenize","tool":str|null,"params":object|null,"docs_in":int|null,"docs_out":int|null,"tokens_in":int|null,"tokens_out":int|null,"url":str|null,"notes":str|null} ] } ],
 "code_repos": [ {"url":str,"name":str,"kind":"training|data_pipeline|eval|tokenizer|inference|rl|synthetic_data","license":"spdx","language":str|null,"framework":str|null,"last_commit":"YYYY-MM-DD|null","notes":str|null} ],
 "papers": [ {"title":str,"arxiv_id":str|null,"url":str} ],
 "gaps": [ str ]    // things you could not verify or that are NOT open
}
Keep datasets list complete for everything used by the listed models (all stages), but only the pipeline/components you can source. Prefer exact numbers from the paper tables. Max effort on accuracy, not on length.
