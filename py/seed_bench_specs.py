#!/usr/bin/env python3
"""Seed benchmark_specs: every inspect_evals task is runnable (readiness=specced at best 'cataloged'),
plus hand-written specs for the first calibration targets. usage: python3 -I py/seed_bench_specs.py registry.db"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import re, pgdb, sys
db = pgdb.connect(sys.argv[1]); db.execute("PRAGMA foreign_keys=ON")

# 1) all inspect_evals entries: harness known, everything else unknown -> readiness 'cataloged'
n = 0
for bid, alias in db.execute("""select a.benchmark_id, a.alias from benchmark_aliases a join sources s on s.id=a.source_id where s.name='bc_inspect'"""):
    n += db.execute("INSERT OR IGNORE INTO benchmark_specs(benchmark_id,readiness,harness,task_id,updated_at) VALUES (?,?,?,?,date('now'))",
                    (bid, "cataloged", "inspect_evals", f"inspect_evals/{alias}")).rowcount
print("inspect_evals specs", n)

# 2) hand specs for the first matrix (BENCH_PLAN section 2). readiness 'specced' = we know how to run it, nothing run yet.
HAND = [
 dict(names=["GPQA diamond", "GPQA-Diamond"], task="inspect_evals/gpqa_diamond", n=198, fmt="mcq", scorer="choice", judge=0, mod="text", inter="single_turn",
      url="https://huggingface.co/datasets/Idavidrein/gpqa", lic="CC-BY-4.0", gated=1, canary=1, cont="public_static", sat=0,
      ref="Epoch AI hub tier A: DeepSeek-V4.1-Flash-1017 max = 93.2", note="4-option MCQ, 198 questions; keep raw questions out of anything published"),
 dict(names=["Humanity's Last Exam", "hle"], task="inspect_evals/hle", n=2500, fmt="free_text_judged", scorer="model_graded", judge=1, mod="multi", inter="single_turn",
      url="https://huggingface.co/datasets/cais/hle", lic="MIT", gated=1, canary=1, cont="public_static", sat=0,
      ref="AA tier B: Haiku 5.5 27.0-44.4 by effort; Scale SEAL 30.1", note="we run a text-only fixed random subset (seed 20261126); report offset vs full set"),
 dict(names=["AIME 2026"], task="inspect_evals/aime2026", n=30, fmt="numeric", scorer="exact_match", judge=0, mod="text", inter="single_turn",
      url="https://huggingface.co/datasets/MathArena/aime_2026", lic="CC-BY-NC-SA-4.0", gated=0, canary=0, cont="public_dated", sat=0,
      ref="none published for our two models", note="30 questions -> run >=4 epochs; integer answers 000-999"),
]
for h in HAND:
    row = None
    for nm in h["names"]:
        row = db.execute("select id from benchmarks where name=? order by version is null desc limit 1", (nm,)).fetchone()
        if row: break
    if not row:
        db.execute("INSERT INTO benchmarks(name,category) VALUES (?,?)", (h["names"][0], "knowledge")); row = db.execute("select last_insert_rowid()").fetchone()
    db.execute("""INSERT INTO benchmark_specs(benchmark_id,readiness,harness,task_id,n_questions,answer_format,scorer,judge_required,modality,interaction,dataset_url,license,gated,canary_string,contamination,saturated,reference_result_note,notes,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,date('now'))
        ON CONFLICT(benchmark_id) DO UPDATE SET readiness='specced',harness=excluded.harness,task_id=excluded.task_id,n_questions=excluded.n_questions,answer_format=excluded.answer_format,
        scorer=excluded.scorer,judge_required=excluded.judge_required,modality=excluded.modality,interaction=excluded.interaction,dataset_url=excluded.dataset_url,license=excluded.license,
        gated=excluded.gated,canary_string=excluded.canary_string,contamination=excluded.contamination,saturated=excluded.saturated,reference_result_note=excluded.reference_result_note,notes=excluded.notes,updated_at=excluded.updated_at""",
        (row[0], "specced", "inspect_evals", h["task"], h["n"], h["fmt"], h["scorer"], h["judge"], h["mod"], h["inter"], h["url"], h["lic"], h["gated"], h["canary"], h["cont"], h["sat"], h["ref"], h["note"]))
db.commit()
print(dict(db.execute("select readiness,count(*) from benchmark_specs group by 1").fetchall()))
