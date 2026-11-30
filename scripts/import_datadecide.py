#!/usr/bin/env python3
"""Build data/research/dataset_quality/2504.11393_datadecide.json from the released DataDecide eval parquet.
usage: python3 -I scripts/import_datadecide.py macro_avg-00000-of-00001.parquet   (needs pyarrow; file: huggingface.co/datasets/allenai/DataDecide-eval-results/data/)
One setup per model size (14 sizes, 4M..1B), each = 25 recipes x 11 tasks (10 OLMES + macro) at the last evaluated checkpoint:
accuracy % (primary metric) per seed + mean of 3 seeds; likelihood (margin_per_char, correct_prob_per_char; the released parquet has no logits fields for sizes >=150M) mean of 3 seeds.
Also writes seeds/datadecide_model_configs.csv (paper Table 2 + last evaluated step/tokens)."""
import json, os, sys, collections
import pyarrow.parquet as pq
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
old = json.load(open(f"{root}/data/research/dataset_quality/2504.11393_datadecide.json"))
meta = {}
for s in old["setups"]:
    for r in s["rows"]: meta[r["dataset"]] = (r["hf_id"], r["variant"])
# paper Table 2: size -> (batch, hidden, lr, nonemb params M, heads, layers, steps, tokens B)
CFG = {"4M": (32, 64, 1.4e-2, 3.7, 8, 8, 5725, 0.4), "6M": (32, 96, 1.2e-2, 6.0, 8, 8, 9182, 0.6), "8M": (32, 128, 1.1e-2, 8.5, 8, 8, 13039, 0.9),
       "10M": (32, 144, 1.0e-2, 9.9, 8, 8, 15117, 1.0), "14M": (32, 192, 9.2e-3, 14.4, 8, 8, 21953, 1.4), "16M": (32, 208, 8.9e-3, 16.0, 8, 8, 24432, 1.6),
       "20M": (64, 192, 8.4e-3, 19.1, 8, 16, 14584, 1.9), "60M": (96, 384, 5.8e-3, 57.1, 12, 16, 29042, 5.7), "90M": (160, 528, 4.9e-3, 97.9, 12, 16, 29901, 9.8),
       "150M": (192, 768, 4.2e-3, 151.9, 12, 12, 38157, 15.0), "300M": (320, 1024, 3.3e-3, 320.0, 16, 16, 45787, 30.0), "530M": (448, 1344, 2.8e-3, 530.1, 16, 16, 57786, 53.0),
       "750M": (576, 1536, 2.5e-3, 681.3, 16, 16, 63589, 75.0), "1B": (704, 2048, 2.1e-3, 1176.8, 16, 16, 69369, 100.0)}
BENCH = {"mmlu": "MMLU", "hellaswag": "HellaSwag", "arc_challenge": "ARC-Challenge", "arc_easy": "ARC-Easy", "piqa": "PIQA", "csqa": "CommonsenseQA",
         "socialiqa": "Social IQa", "openbookqa": "OpenBookQA", "boolq": "BoolQ", "winogrande": "WinoGrande", "olmes_10_macro_avg": "OLMES-10 macro avg"}
SEEDN = {"default": "seed default", "small aux 2": "seed aux 2", "small aux 3": "seed aux 3", "large aux 2": "seed aux 2", "large aux 3": "seed aux 3"}
T = pq.read_table(sys.argv[1]).to_pylist()
last = {}
for r in T:
    k = (r["params"], r["data"], r["seed"], r["task"])
    if k not in last or r["step"] > last[k]["step"]: last[k] = r
sizes = sorted({k[0] for k in last}, key=lambda s: CFG[s][3])
setups = []
quote = ("We pretrain a suite of 1,050 models using 25 data recipes x 14 model scales x 3 random seeds ... All models finish training at a token to parameter ratio of 100")
for sz in sizes:
    c = CFG[sz]; rows = []; steps = set(); toks = set()
    for data in sorted(meta):
        for task, bn in BENCH.items():
            acc, ll, pc = {}, [], []
            for seed in SEEDN:
                r = last.get((sz, data, seed, task))
                if not r: continue
                m = json.loads(r["metrics"]); steps.add(r["step"]); toks.add(r["tokens"])
                acc[seed] = m["primary_metric"] * 100; ll.append(m.get("margin_per_char")); pc.append(m.get("correct_prob_per_char"))
            hf, var = meta[data]
            base = {"dataset": data, "hf_id": hf, "variant": var, "benchmark": bn}
            for seed, v in acc.items(): rows.append({**base, "value": round(v, 3), "metric": f"primary metric acc %, {SEEDN[seed]}"})
            if len(acc) == 3:
                rows.append({**base, "value": round(sum(acc.values()) / 3, 3), "metric": "primary metric acc %, mean of 3 seeds"})
                if None not in ll: rows.append({**base, "value": round(sum(ll) / 3, 5), "metric": "likelihood: margin_per_char (P(correct) minus best wrong, length-normalised per char), mean of 3 seeds; higher = better"})
                if None not in pc: rows.append({**base, "value": round(sum(pc) / 3, 5), "metric": "likelihood: correct_prob_per_char, mean of 3 seeds; higher = better"})
    assert len(steps) == 1 and len(toks) == 1, (sz, steps, toks)
    step, tok = steps.pop(), toks.pop()
    setups.append({"ref": f"DataDecide released eval results (allenai/DataDecide-eval-results, macro_avg split), {sz} models", "model_params": round(c[3] * 1e6), "train_tokens": tok,
        "arch": f"OLMo model ladder, {c[5]} layers, d={c[1]}, {c[4]} heads, MLP ratio 8, seq len 2024, batch {c[0]} seqs, peak LR {c[2]:g} (Table 2)",
        "harness": "OLMES (10 MC tasks)",
        "notes": f"NOT printed in the paper (only plots of decision accuracy); computed from the authors' released eval parquet at the last evaluated checkpoint (step {step}; paper Table 2 lists {c[6]} steps, {c[7]}B tokens), 5xC = ~100 tokens/param. Params = non-embedding (Table 2). Values acc %=fraction*100. Per-task = primary_metric; likelihood rows are means over 3 seeds.",
        "source_quote": quote, "_rows": rows})
out = {"paper": old["paper"], "setups": []}
with open(f"{root}/data/research/dataset_quality/2504.11393_datadecide.json", "w") as f:
    f.write('{"paper": ' + json.dumps(out["paper"]) + ',\n "setups": [\n')
    for i, s in enumerate(setups):
        rows = s.pop("_rows"); h = json.dumps(s)[:-1]
        f.write(("  " if i == 0 else ",\n  ") + h + ',\n   "rows": [\n' + ",\n".join("    " + json.dumps(r) for r in rows) + "\n   ]}")
    f.write("\n ]}\n")
with open(f"{root}/seeds/datadecide_model_configs.csv", "w") as f:
    f.write("size,nonemb_params_m,layers,hidden,heads,mlp_ratio,seq_len,batch_seqs,peak_lr,steps_paper,tokens_paper_b,last_eval_step,last_eval_tokens,source\n")
    for sz in sizes:
        c = CFG[sz]; r = last[(sz, "C4", "default", "mmlu")]
        f.write(f"{sz},{c[3]},{c[5]},{c[1]},{c[4]},8,2024,{c[0]},{c[2]:g},{c[6]},{c[7]},{r['step']},{r['tokens']},arXiv 2504.11393 Appendix Table 2; eval parquet\n")
print(len(sizes), "setups", sum(1 for _ in last), "last points")
