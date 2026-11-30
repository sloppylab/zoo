# Roadmap (2026-11-29, evening)

Goals (owner, ../README.md): 1. reproduce a small model end to end; 2. all ideas and how well they work; 3. big picture of AI now.
Rules in force: Postgres + pgvector (no DB copies); LLM = Claude Haiku via `claude -p` on the subscription (Sonnet where
Haiku is measurably worse; never DeepSeek, never the API key); models verify quality (Sonnet samples, capped Opus
tie-breaks), not the owner; commit locally always, push only with the owner's OK; never ask for a go within goals and caps.

## A. Running now
| # | Work | Done when |
|---|---|---|
| A1 | Idea-graph fragmentation fix: coarse concepts + variants, within-paper merge, general parents (depth ≤ 3), re-merge with judge j2 | concepts/paper, cross-paper share, merge P/R on gold improve; precision ≥ 0.8; SWE-CoWork and TheAgentCompany share a concept |
| A2 | bge-small re-embed of 440k priority papers → pgvector; switch search (expansion + phrase boost) | gold R@10 beats today's; 8766 switched |
| A3 | "What works" with numbers: `idea_results` from tables, evidence chart on idea pages, evidence columns on #/ideas | ≥ 90% precision on a 40-result Sonnet check |
| A4 | Idea graph `#/graph` with timeline ("replaced by") | screenshot-checked, every node clickable |
| A5 | `#/open` open questions + `#/learn` learning path (mark-as-read) | pages live |
| A6 | `#/new` weekly feed: daily arXiv ingest, significance score without citations, digest | first week's digest |
| A7 | SWE-CoWork similar papers (agent teams) | list delivered |

## B. Next (in order)
1. **Label the top-100 significant papers with Haiku** (postponed by the owner; after A1 so labels land in the fixed graph).
   ~15 calls/paper × ~35 s → run 4 in parallel; audit a sample after.
2. **Labelling prompt v3.2**: fix the two remaining error types (unsupported concept/claim subject; measured shown as asserted); re-audit (Sonnet + Opus).
3. **Parse**: table recall 0.83 → ≥ 0.9 (`\captionof`, minipage labels, tabu/tblr); 11 PDF-only papers need a PDF parser or skip.
4. **Disagree flag** comes alive after B1 (needs more papers on the same topics).
5. **Postgres leftovers**: importers end to end on PG (network); 82 SQL strings in pg_sqlcheck; 6 FKs with orphans; papers list cold start 25 s → paged SQL; delete registry.db after one full PG rebuild.
6. **Search rest of corpus** (630k older/other papers) only if disk allows (~+1.2 GB).

## C. Goal 1: reproduce a small model
1. RECIPE_V0 (mop) → proxy experiments list exists; first: Dolma 3 vs SmolLM-Corpus (+DCLM, FineWeb-Edu) at DataDecide 152M / 14.7B tokens.
2. Needs a GPU: the ryzen 4090 is off limits without the owner → **owner decision**: when/where to run proxies.
3. elbowgrease/LLM_PLAN.md (0.6B code model) after the proxy arena works.
4. Fill recipe gaps: DONE 2026-11-30 Dolmino 7B components (24, HF card), SmolLM3 reasoning-mix shares (smoltalk2 card, 53.19/46.81); still open: data dates of the SmolLM3 mixes, per-component licences and languages.

## D. Goal 2/3 features (not started)
- Papers as entities + BibTeX/citation export; CSV/SVG export with a source per value.
- DONE 2026-11-30: data-mix pages (#/mixes, #/mix/<id>), pipeline-step pages (#/steps, #/step/<type>), lineage graphs (#/lineage, embedded in #/dataset and #/model); py/lineage_api.py.
- Tokenizer pages; contamination evidence.
- "What changed" feed for the catalogue (diff between builds).
- Architecture diff view; adoption share per period for every idea (modern canon + history).

## E. zoo catalogue fixes (from PLAN.md / HANDOFF)
- Benchmark identity ("GPQA" vs "GPQA diamond"); verdict thresholds.
- Known wrong values (hy4 active, ornith total, deepseek artifacts, nemotron hybrids) — need HF tensor headers (wifi).
- Daily update job failures (aa, llmstats, tbench, boards).
- 158 models without parameter counts (GPU fit).
- Publish zoo read-only on sloppylab.org (rawa1) — owner decision.

## F. Owner decisions open
1. Push zoo / mop main (many local commits).
2. GPU for proxy experiments (ryzen or elsewhere).
3. Publish zoo on the website.
4. Top-100 labelling: when (postponed).

## Where to look
#/pipeline (stages, spend, failures) · #/stage/<id> (GOOD/RIGHT metrics) · tests/audit/REPORT.md · docs/OBSERVABILITY.md ·
docs/PLAN_POSTGRES.md · ../mop/RECIPE_V0.md

## Status 2026-11-30 (max-parallel run)
Running in parallel: A1–A7, B2 (prompt v3.2 + re-audit), B3 (parser table recall, latex-6), B5 (Postgres leftovers, full PG
rebuild, then registry.db moved to backups), saved topics (#/topic/digital-workers), D1 (exports + #/changes),
D2 (lineage, data-mix, pipeline-step pages, recipe gaps C4), D3 (tokenizers, #/archdiff, adoption per period), E (catalogue fixes).
Waiting on the owner: B1 top-100 labelling (postponed), C2 GPU for proxies, F decisions.

## Paper selection after the top-100 (decided 2026-11-30)
1. Snowball: significant references of labelled papers. 2. Gaps: papers testing thin/contested ideas (#/open).
3. Saved topics + weekly #/new top. Stop rule: saturation metric (new concepts per added paper) per topic.
Throughput: Haiku ~9 min/paper serial, ~150/day at 4 parallel.
## Parse re-audit (after B3 / latex-6)
Fresh seeded sample (Sonnet verdicts, Opus disputes) for text fidelity + role accuracy + tables; result on #/stage/parse.

## Haiku parallelism (for B1 and later labelling)
Ramp concurrency 4 → 8 → 16 claude -p workers; measure throughput, errors, rate-limit responses (obs); keep the highest
error-free level. Shares the owner's Claude plan limits with interactive sessions: a guard pauses the batch on rate-limit
errors. Each worker ≈ 200–300 MB RAM. Prefer larger calls (section batches) over more calls.

## Status 2026-11-30 01:55
Done today: A1 idea fragmentation (P/R .89/.69) · A3 evidence with numbers (Opus check 30/30) · A4 #/graph · A5 #/open + #/learn ·
A6 #/new + daily ingest · saved topics (#/topic/digital-workers, 172 papers indexed) · B3 parser latex-6 + PDF fallback ·
B5 Postgres leftovers (SQL check 0, papers cold start 6 s, make check green) · D1 exports + #/changes · D2 lineage, mixes,
steps · D3 tokenizers, archdiff, adoption per period · E catalogue fixes · dataset/model/benchmark gap fills ·
connectors: 29 sources on launchd (hourly/daily/weekly) with freshness + byte caps · search on bge-small.
Running: bge-small embedding (60k/440k, ~12 h) · Extract facts (tech reports → catalogue).
Next (no owner input needed): parse re-audit (latex-6) · prompt v3.3 · near-duplicate concepts (15.7%) · full PG rebuild
(hung in add_many.sh) then retire registry.db · Sources first heavy run (Sunday) · icons/UX polish from screenshots.
Needs owner: B1 top-100 labelling go · GPU for proxy experiments · push · publish on sloppylab.org.
- 2026-11-30 night: running parse re-audit (latex-6), prompt v3.3, near-duplicates, full PG rebuild + retire registry.db, UX polish. **Tomorrow with the owner: ryzen 4090 for bge-small embedding (all 1.07M ≈ 5 min GPU; ~15–30 min with transfers).**
