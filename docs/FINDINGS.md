# Findings and decisions log

Every measured result and every decision, newest first per section. Agents: append here when you measure or decide
something (one line: date, finding, number, source file/commit). Never delete; mark superseded lines with ~~strike~~.

## Model per pipeline stage (decided by measurement)
| Stage | Model | Why (evidence) |
|---|---|---|
| Labelling (concepts + claims per chunk) | **Haiku**, prompt v3.1 | DS vs Haiku blind h2h, Opus tie-break: equal (wrong+partly 18% both); Haiku free on subscription (tests/audit/H2H_DS_HAIKU.md) |
| Idea pair judge (same/child/parent/different) | **Haiku**, prompt j2 | gold: Haiku P 0.80 R 0.84, Sonnet worse (fragmentation agent, 2026-11-30) |
| Result facts from tables (numbers, labels) | **Haiku** + verbatim check | 96% facts precision on two fresh 40-item samples |
| Result idea-fit ("does A vs B test this idea?") | **Sonnet** | Haiku 76% strict precision, Haiku vetting didn't help (2026-11-30) |
| Query expansion (search) | **Haiku**, cached | +0.12 R@10 on gold; ~8 s/call so cached + background |
| Verification / audits | **Sonnet** verdicts, **Opus** (capped) tie-breaks on disputes | owner rule 2026-11-29 |
| DeepSeek / OpenCode Go | **not used** since 2026-11-29 (owner limit over) | |
| All `claude -p` calls | subscription only: ANTHROPIC_API_KEY/AUTH_TOKEN/BASE_URL stripped from env | verified with a bogus key |

## Search
- 2026-11-30: **bge-small-en-v1.5** chosen. 20k+gold bake-off (hybrid + Haiku expansion + title-phrase boost): R@10 .605, R@50 .883, MRR .717, "Digital workers"→SWE-CoWork rank 6; e5-small .452/.610/.546/rank 25. gte/e5-base not finished (stopped: too slow to embed). Commit ae83c7d.
- 2026-11-30: title-phrase boost gives most of the gain (e5-small R@10 .19 → .45 with expansion + boost).
- 2026-11-29: multilingual-e5-small int8 too weak: similarity band 0.80–0.89 (unrelated pairs 0.817); "digital workers" ≈ "digital employees" 0.958, so synonyms were not the problem — short query vs whole abstract is.
- 2026-11-29: word search (FTS) finds only exact titles/ids; plain "digital workers" → 7,498 junk hits.
- Gold set: tests/search/gold.csv (25 queries); eval scripts/eval_search.py.

## Ideas graph / linking
- 2026-11-30: near-dup audit (30 of 193 lexical clusters, Haiku): ~7 true duplicates the judge missed (wording/suffix like 'X' vs 'X pipeline'), ~9 qualifier variants (narrower: 'matched to token horizon'), ~14 different-but-similar (siblings, method vs metric/taxonomy; the metric over-counts these). New stage 4 in consolidate.py (close within-paper pairs, strict few-shot, both orders): 312 pairs, 6 merged; near-dups 15.7%->15.3%, gold same P/R 0.89/0.69 unchanged, concepts/paper 84 unchanged. Floor is ~12% of true lexical siblings, so the metric is mostly a proxy ceiling.
- 2026-11-30: consolidation v2 (merge only 'same' in both A/B orders; narrower = child + roll-up): gold merge P/R 0.89/0.69 (was 0.84/0.43); concepts/paper 92→84; cross-paper 8.8%→11.1% own, 19.6% rolled up; depth 3; near-dups 15.7%. SWE-CoWork↔TheAgentCompany share category 'simulated coworkers' + concept colleague-messaging-for-requirement-elicitation. Haiku, $0. Commit 2309bba. Trade-off: v1 (merge narrower) had 54 concepts/paper but precision 0.73.
- 2026-11-30: fragmentation fix: concepts/paper 92 → 54, cross-paper 8.8% → 12.5%, depth 10 → 3, near-dups 22% → 6.9%, merge recall .43 → .65, but precision .84 → .73 (narrower merged into broader). Decision: merge only "same", narrower = child link + roll-up (in progress).
- 2026-11-30: "papers disagree" flag: 0 real disagreements in 32 papers once it requires measured numbers both sides, same counterpart, same outcome (was 6 then 2 flags, all false). Empty is correct.
- 2026-11-29: e5 shortlist floor 0.9 loses 15% of true pairs (median partner rank 1); new k=4, floor 0.85 + name-overlap → 93% link recall in simulation.
- 2026-11-29: SWE-CoWork and TheAgentCompany had no shared concept; TheAgentCompany had 3 duplicates of "LLM-simulated colleagues".
- Gold: tests/ideas/gold_pairs.csv (121 pairs); eval scripts/pilot/eval_linking.py.

## Labelling (audits: tests/audit/REPORT.md)
- 2026-11-30: prompt **v3.2 worse** than v3.1 (wrong+partly 32.5% vs 20%, n=40 seed 2027) → reverted to v3.1 (b757448).
- 2026-11-30: v3.1 + Haiku, independent sample: wrong 3%, wrong+partly 20% (CI 10–35). Remaining errors: unsupported subject (4/8), measured marked asserted.
- 2026-11-29: original v3 + DeepSeek: wrong+partly 40% (n=50). The fix agent's self-graded "8/50" was optimistic: strict blind grading 12/50.
- Rule learned: never let an agent grade its own change; re-audit on a new seed.

## Results evidence ("what works with numbers")
- 2026-11-30: 606 results, 59 ideas, 32 papers; facts precision 96%, strict (idea-fit) 76% with Haiku → Sonnet for fit (in progress). Commit 3d9bc1d.

- 2026-11-30: Sonnet idea-fit on all 877 results: 320 fit, 451 partial, 106 no-fit. Strict precision on shown (fit) results 90% (72/80, seeds 92.5/87.5), facts 100%. Caveat: fit judge and precision judge both Sonnet → Opus independent check pending. Commit e039436.
- 2026-11-30: Opus independent check of fit results (30 random, seed 4242): 30/30 ok, precision 100% (Wilson CI 89-100); sample is concentrated in 2 papers. `tests/audit/verdicts_opus_results.jsonl`.

## Parsing
- 2026-11-30: table recall: parser fixes 0.832 → 0.843; metric corrected (top-level tables outside figures, files reachable from main .tex) → 0.982. Most "missing" tables were never real tables of the paper.
- 2026-11-30: dangling refs 17.4/paper (latex-4) → 2.0 (latex-5); 496 chunks by the corrected count.
- 2026-11-30: 18 PDF-only papers → PDF fallback parser (pdf-1, confidence 0.6, no table structure). Commit 14cf88e.
- 2026-11-29: first parse audit (pre-fix): text fidelity 57%, wrong+partly 53% (n=30). **Not re-audited after fixes yet** (roadmap).
- 2026-11-30: two concurrent `zoo paper load` runs deadlock → advisory lock (in progress).

## Data sources (docs/SOURCES.md)
- 2026-11-30: 29 sources inventoried (py/sources.py); launchd: hourly OpenRouter, daily 06:15 update.sh, daily 07:30 daily_new.sh, weekly Sun 05:00. Old daily job failed on an HF daily-papers 429. First light test: 17/19 ok; heavy sources (benchmarks, openllm, helm, hf-datasets, hf-meta, bench-meta, bench-catalog, kaggle-arxiv) never run yet; sources fresh 69%. openalex-refs slow (738 s / 200 papers). Advisory locks stop concurrent-load deadlocks. Heavy sources skipped on cellular/iPhone hotspot.

## Catalogue coverage (models 410: 282 open, 128 API)
- 2026-11-30 open models: params 98%, specs 98%, ctx 88%, licence 86%, results 72% → 77% (card tables + EvalPlus), training data 48% → 55%, knowledge cutoff 12% → 13% (API 32% → 35%).
- 2026-11-30: only 81 catalogue values came from 1,200 parsed papers → "Extract facts" stage (in progress).
- 2026-11-30 datasets: dated pretrain rows 49 → 65 of 143; linked components 206 → 290; lineage 172 → 282; datasets 421 → 480.
- 2026-11-30: citation counts missing for classics (ChatDev, AutoGen, CAMEL, Generative Agents) because counts were fetched only for linked papers.
- 2026-11-30: daily update launchd job last exit 1; not all importers scheduled (connectors agent in progress).

## Infrastructure
- 2026-11-30: agents' unfinished edits to web/js go live on 8766 at once (files served from disk): #/idea pages showed "No numeric results" while the API had 31 (fit filter before any fit was judged). Rule: web edits must keep the page working at every step; larger UI changes go in a git worktree (code only, small) and land when done.
- 2026-11-29: SQLite → Postgres 18 + pgvector (owner). pgloader: 89 tables, 6.83M rows, counts match. Dirty data found: text in token columns, NaN/Infinity in JSON, FK orphans (importers deleted without cascade), NULL PK parts.
- 2026-11-30: one database `zoo`, schemas live + obs; temporary `build` schema only during a rebuild (importers are separate processes, one transaction can't span them); tests drop their schemas.
- 2026-11-30: DB 6.6 GB (papers 3.9 GB); registry.db 3.6 GB kept until a full PG rebuild succeeds (last attempt hung in add_many.sh).
- 2026-11-29: ~20 GB of registry.db copies in /private/tmp scratchpads deleted; rule: never copy DBs.
- 2026-11-30: Mac: RAM fine (judge by memory pressure); CPU is the limit (load 50–150 with parallel agents); bge embed 32/s idle vs 9/s under load.
- 2026-11-30: /api/paper-library took 22 s per visit (disk scan) → cached with background refresh (1cb5ce7).

## Selection and process
- Paper selection: 24-month citations + builder citations + young-and-fast; after top-100: snowball, gaps, topics, feed; stop by saturation (roadmap).
- Owner rules: never ask for a go within goals/caps; commit locally always; push only with OK; models verify, owner does direction.
- 2026-11-30: parse re-audit latex-6/pdf-1 (seed 2028, n=40, 30 LaTeX + 10 PDF; Sonnet + Opus tie-break): text fidelity 85% (71-93) vs 57% pre-fix, role 90% (77-96), tables 6/6, wrong+partly 25% (14-40) vs 53%; PDF 4/10 bad, LaTeX 6/30; tests/audit/REPORT.md, disputed_parse6.jsonl
- 2026-11-30: DataDecide fully imported (P2): 14 sizes 4M..1B x 25 recipes x 11 tasks (10 OLMES + macro) x 3 seeds, final evaluated checkpoint, one setup per size (setup_ref "... , <size> models"), acc per seed + mean, likelihood (margin_per_char, correct_prob_per_char) mean of 3 seeds; 23.8k dataset_quality_evals rows (data/research/dataset_quality/2504.11393_datadecide.json, generator scripts/import_datadecide.py, parquet allenai/DataDecide-eval-results macro_avg); configs per size (layers/width/heads/batch/LR/steps/tokens) in seeds/datadecide_model_configs.csv (paper App. Table 2). Caveat: released last evaluated step is below the paper's final step for 150M (37500 vs 38157, 14.7B vs 15.0B tok), 300M, 530M, 750M (26250 steps = 31B tok vs 75B nominal) and 14M; recorded as train_tokens. Importer now ranks per (benchmark, metric).
- 2026-11-30: DataDecide decision accuracy from our imported numbers (300 pairs of 25 recipes, 150M predicting 1B ranking, mean of 3 seeds both sides): OLMES macro 83.0% (150M default seed only 78.0%; 150M margin_per_char likelihood 80.0%; 60M 76.7%, 300M 86.0%, 530M 88.3%); mean over the 11 tasks 76.4%; per task MMLU 92%, ARC-E 95%, PIQA 84%, ARC-C 85%, HellaSwag 71%, BoolQ 61%, WinoGrande 47% (chance). Agrees with the paper's ~80% claim; but the 150M macro winner (DCLM-Baseline QC FW 3%) is only 21st of 25 at 1B (1B best: DCLM QC 20%), tau 0.66 -> pair accuracy is fine, top-1 picks are not (strictness does not transfer). scripts/import_datadecide.py data; analysis run on live.dataset_quality_evals.
- 2026-11-30: label prompt v3.3 (v3.1 + two v3.2 fixes) on seed-2027 n=40 (Haiku, Opus tie-break): wrong 2 (5%), wrong+partly 9 (22.5%) vs v3.1 1 (3%) / 8 (20%); not adopted, v3.1 stays. Main residue: model result filed under the evaluation-method concept; concepts invented from tables. Suite label-audit-v33; tests/audit/REPORT.md.

## 2026-11-30 Parser latex-7 / pdf-2 (code chunks, layout-macro leaks, PDF TOC/scripts/hyphens)
Same 40-chunk sample as parse-audit-latex6 (seed 2028), rechecked by the main session (Opus 5.5) without LLM calls: 9 of 10 partly/wrong items fixed, text fidelity 40/40, role 38/40, wrong+partly 25% -> 5% (same sample, optimistic). 3,911 code chunks across 1,390 papers. Fresh-seed audit still needed. Details: tests/audit/REPORT.md.

## 2026-11-30 Recipe card (f3-recipe): #/recipe-card/<slug>
- 2026-11-30: Pythia sizes 70m, 160m-deduped, 410m, 1.4b, 1.4b-deduped, 6.9b were "open weights" only because their openness items were never audited (reason "data/code not audited yet"); cloned the pythia-1b/160m audit with per-size yml values (data/oss_research/w3_pythia_suite.json, regrade lines in py/regrade_oss.py): all 9 Pythia models now true_oss=1 / fully_open (was 3). Loaded into live with py/load_oss.py (no model; no LLM).
- 2026-11-30: Pythia training rows were wrong in the registry vs the per-size NeoX yml (github EleutherAI/pythia models/<size>): precision bf16 -> fp16 (1B), weight decay missing -> 0.1, 1B peak LR 3e-4 -> 2.5e-4, min LR = 0.1 x peak, grad clip 1.0; corrected in w3_pythia_suite.json (source = the yml).
- 2026-11-30: recipe card facts that the registry tables lacked are in seeds/recipe_card_facts.csv (168 rows) and seeds/recipe_card_mix.csv (33 rows), each with the paper anchor (SmolLM2 2502.02737 sec 4/6/Table 6, OLMo 2 2501.00656 Table 3/4/13 + Appendix B, TinyLlama 2401.02385 sec 2, Qwen3 2505.09388 sec 3.2); read by hand from the PDFs (pdftotext), no LLM. Honest gaps stay red: SmolLM2-360M batch/warmup/mix shares, OLMo-2-1B Adam betas/precision/hardware, Qwen3 all LR/batch/mix numbers, TinyLlama v1.1 LR.
- 2026-11-30: RTX 4090 estimate assumptions: 165 TFLOPS bf16 dense, 40% MFU (plan figure), 16 bytes/parameter of training state, activations 34 B per token-layer-hidden (2 B with checkpointing), fp32 logits 6 B per token-vocab, 1.5 GB context; 14 h/day GPU window. SmolLM2-360M x 4T = 8.7e21 FLOPs = about 4.2 years continuous on one 4090.
