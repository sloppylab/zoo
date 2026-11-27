# Published data-quality evidence -> JSON (one file per paper/report). Loaded by py/import_dataset_quality.py into table dataset_quality_evals.
Quality of a training dataset = how well a model trained on it scores, at a FIXED model size and token budget, vs other datasets trained the same way (data ablation).
```json
{"paper": {"title": "...", "url": "...", "arxiv": "2406.11794", "org": "...", "date": "YYYY-MM-DD"},
 "setups": [
  {"ref": "Table 4", "model_params": 1.4e9, "train_tokens": 2.8e10, "arch": "Llama-like", "harness": "lighteval", "notes": "same model/hparams for every row",
   "source_quote": "We train 1.82B models on 28B tokens of each dataset ...",
   "rows": [
     {"dataset": "FineWeb-Edu", "hf_id": "HuggingFaceFW/fineweb-edu", "variant": "score>=3", "benchmark": "MMLU", "n_shot": 0, "value": 37.3, "metric": "acc", "notes": null},
     {"dataset": "FineWeb-Edu", "hf_id": "HuggingFaceFW/fineweb-edu", "variant": "score>=3", "benchmark": "Aggregate", "value": 45.1, "metric": "avg of 9 tasks"}
   ]}
 ]}
```
Rules: exact numbers as printed; every row belongs to a setup with model size + token budget (otherwise the comparison is meaningless);
hf_id exact repo or null; variant = filtering threshold / subset / version; include ALL datasets compared in the table (baselines too).
