# Paper / tech-report benchmark tables -> JSON (one file per paper)
Loaded by `py/import_papers.py` into eval_results (source `paper_tables`). File name: `<short-id>.json`.

```json
{
 "paper": {"title": "OLMo 3", "url": "https://arxiv.org/abs/2512.xxxxx", "arxiv": "2512.xxxxx",
           "org": "Ai2", "date": "2025-11-20", "own_models": ["allenai/Olmo-3-1025-7B", "..."]},
 "tables": [
  {"ref": "Table 5", "caption": "Base model results ...", "page": 12,
   "protocol": {"harness": "OLMES", "n_shot": 5, "cot": 0, "prompt_format": "mc|cloze|gen|chat",
                "metric": "acc", "reasoning_effort": null, "notes": "default for the whole table"},
   "rows": [
     {"model": "Olmo 3 7B", "hf_repo": "allenai/Olmo-3-1025-7B", "benchmark": "MMLU", "subset": null,
      "value": 63.2, "n_shot": null, "cot": null, "metric": null, "notes": null}
   ]}
 ]
}
```
Rules
- Copy numbers exactly as printed (no rescaling). `value` is the printed number; if the table prints fractions (0.632) keep them, set protocol.metric accordingly.
- Take EVERY model column, including competitor models (Qwen, Llama, Gemma, ...): a vendor's run of a competitor is the most useful divergence data.
- `hf_repo`: the exact HF repo id when identifiable (base vs instruct matters!), else null. Never guess between base and instruct.
- Per-row `n_shot`/`cot`/`metric` override the table protocol only when the table states them per benchmark (e.g. "MMLU (5-shot)").
- `benchmark`: the name as printed, minus shot annotations (put those in n_shot). `subset` for sub-columns (e.g. "MMLU STEM").
- Only tables with numeric results for named models. Skip ablation tables about internal checkpoints unless they are released models.
- Put a one-line `source_quote` per table if the protocol is stated in text (e.g. "All base evals use OLMES, 5-shot MC").
