# Pipeline audit, 2026-11-29 (judge: Sonnet, tie-break pending)

Reproduce: `~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python scripts/audit/sample.py` (seed 2026, read-only) builds `tests/audit/packets/*.jsonl`;
verdicts in `verdicts_sonnet.jsonl` (built by `scripts/audit/verdicts_sonnet_build.py`); `python3 -I scripts/audit/report.py` prints the tables and writes `disputed.jsonl`.
Scope note: the library holds **32** papers with `paragraphs.v3.json` (5535 chunks, 3658 concepts), not 54; the sample is drawn from those 32.
Parse sample = 24 uniform non-table chunks + 6 uniform tables (tables are over-represented on purpose). Label sample = 42 chunks with labels + 8 long eval/data chunks with no claims.
"wrong" = unusable as is; "partly" = usable but a defect a reader or a downstream rule would trip on. Small n: read the CIs, not the point estimates.

## Rates (Wilson 95%)
| Stage | n | wrong | wrong + partly |
|---|---|---|---|
| Parse (text, role, table) | 30 | 3 = 10% (3-26) | 16 = 53% (36-70) |
| Label (concepts + claims) | 50 | 3 = 6% (2-16) | 21 = 42% (29-56) |
| Link (20 merged + 20 near-not-merged) | 40 | 2 = 5% (1-17) | 7 = 18% (9-32) |
| - merged pairs only | 20 | 1 = 5% | 5 = 25% (11-47) |
| - near, not merged | 20 | 1 = 5% | 2 = 10% |
| Disagree: pairs the pipeline FLAGS | 6 | 6 = 100% false (61-100) | same |
| Disagree: 10 random claim pairs | 10 | 0 | 0 (all correctly not flagged; uninformative, base rate is near 0) |
| Gold rows where judge != agent label | 36 | judge wrong in 28 = 78% (62-88) | I side with the agent label in 28, with the judge in 8 (6 of them direction-only) |

The gold number is conditional on disagreement (selected rows), not a judge error rate. Section-level role check on 70 random (paper, heading, role) triples, informal: about 10 wrong (~14%).

## Error types (count in sample, example)
**Parse (16 of 30 affected)**
1. `dropped_ref` x7: `\ref`, `\autoref`, `\S~\ref` are removed, leaving "Some trajectories can be seen in and." (2406.12045 s4.2p1), "As shown in Figure, ..." (2501.12948). One cause, a quarter of all chunks with a reference.
2. Role by keyword x5: "3.2 Approach 2: IsoFLOP profiles" -> architecture (2203.15556, word "approach"); "3.3 Benchmark Statistics" -> eval; "B Full Corpus Statistics" -> appendix-eval; 3.6 "Pipeline Validation" -> other. Section sample: "5.2 Designing for ... AI Agents" -> architecture, "3.1.1 Repository Selection" -> eval, "Introduction" -> training (2607.21217), "3.3.1 Single-Turn Setting" -> training.
3. Appendix not detected x1 (but systematic for that paper): 2607.21217 sections 7-15 (prompts) are after the Conclusion and get `other`, not `appendix-*`.
4. Tables x3: longtable caption inside `tabularx` became the header (`columns[0]` = caption) and the real header row is repeated as a data row (2607.07946 U4); 2-row header, `columns` keeps only row 1 (2501.12948 U2); `$\mathbf{.004}$` left in a cell, bold flag lost (2608.27831 T10).
5. Verbatim/code listings are cut into one-line "paragraphs" (2405.15793 u6p95, 95 chunks in one listing), raw `\end{Verbatim}\begin{agentbox}` leaks into chunk text (2405.15793 u4p79, found in the label sample), footnotes dropped.

**Label (21 of 50 affected)**
1. Junk chunk gets a concept or a "measured" claim (6): tool output, log line "Exit due to cost limit", prompt placeholder `{severity_instruction}`, "Tool use" from a function signature.
2. Not-a-finding stored as a claim (7): future work as finding (2610.33588 s5.2p3 "Future studies should examine whether ... affects cognitive load" -> negative claim), agent prompt as claim (2611.03551 sJp17), method description (2407.01489 s3.3.2: "can select patches that fix the issue"), dataset definition (2504.21798 sA.1p6), background (2410.03859 intro).
3. Wrong target/direction/vs (5): about=agent-computer-interface for a finding about scaffolds; "agents fail root cause" stored as positive claim about root-cause analysis; vs "pass@1" when the text says "Pass rate".
4. Overclaim / basis (5): "improves for every strategy" while two cells are negative (2602.10525 T11); anecdote -> `measured`; "could help" -> `measured`.
5. Concept invented from neighbouring text (1): "unified GPU deadline admission control" from one sentence about decision D4.
Missed important claims: 0 of 8 long no-claim chunks. Recall is not the problem; precision and framing are. 29 of 50 fully correct.

**Link**
1. Over-merge of a narrower case into the parent (4 of 20 merged): "severity-level controlled obfuscation" and "severity-stratified injection" both merged into `underspecification-variant-generation`; "interactive clarification tool" into "interactive clarification". One hard wrong: "multi-backbone agent evaluation" + "shared scaffold and single bash tool" in one slug.
2. Missed merge / parent (2 of 20 near): "safety content taxonomy" vs "safety evaluation taxonomy" (same idea, two slugs); cumulative request-field ablation has no parent link to controlled input-information ablation.
3. 17 of 20 near pairs are easy negatives. The shortlist is generating mostly useless candidates (cost), yet it still misses 2.
4. Judge (gold sample): downgrades true "same" to parent_of/child_of because of qualifier words ("for agents", "model-based", word order): 17 of 36. Links different ideas as parent/child (component vs setup, method vs artifact, norm op vs placement): 11 of 36. The gold file's child_of direction is inconsistent (a is the parent in rows 02,10,17,20,33,34, the child in others); direction is not reliable in either gold or judge output.

**Disagree**: 0 of 6 flagged concepts is a real disagreement. Causes: concept too coarse (`unit-test-based bug fixing` is just the benchmark), loose outcome match ("issue resolution rate" across SWE-Lancer vs SWE-bench Lite), motivation sentences labelled with a direction (a "full benchmark is costly" sentence is negative on the subset concept), and one direction error ("fail to locate more often than succeed" labelled positive).

## Fixes, ranked by expected impact per dollar
| # | Fix | Where | Cost | Expect |
|---|---|---|---|---|
| 1 | Resolve `\ref/\autoref/\cref/\S~\ref` to "Table 3"/"Figure 2"/"Section 4" via the label->anchor map (T3/F2 already exist); when unknown emit a neutral token ("the figure") | `src/papers/latex/inline.rs` (macro strip) | code only, no LLM | removes the largest parse defect (7/30); also makes LLM prompts and quotes cleaner |
| 2 | Role rules: drop `approach`, `design`, `selection`, `configuration`, `setting` as architecture/training/eval keywords; make keywords match only the head noun; add `statistics`/`benchmark construction` -> data; after the Conclusion, numbered sections whose heading is "Prompt..."/"Example..." -> appendix; fall back to parent role, not `other`, for a numbered subsection | `src/papers/latex/role.rs` rule table (+ tests) | code only | ~14% of section roles wrong now; roles also steer which claims count as eval vs method |
| 3 | Label prompt: add three rules and a check field. (a) A claim needs a result in the chunk; future work, "should examine whether", prompts/instructions, definitions and method descriptions give no claim. (b) basis: `measured` only with a number or table cell in the quote; qualitative remark = `asserted`; "could/may" = no claim. (c) Tool output, logs, placeholders, code dumps: return no concepts. (d) every claim's `vs` must appear in the chunk. | `SYS` in `scripts/pilot/label_v3.py` | 0 extra calls (prompt only; +~200 input tokens per request) | targets 14 of 21 label defects; cheapest quality gain |
| 4 | Pre-filter chunks before the LLM: skip `kind=para` shorter than ~80 chars that are fragments, verbatim/tool-output blocks (merge a verbatim listing into one chunk in the parser), prompt-appendix sections (`appendix` role with "Prompt" in the heading) | parser (`walk.rs`/`inline.rs`) + `ctext()` in `label_v3.py` | saves money (fewer calls) | removes ~6/50 junk labels and part of the token bill |
| 5 | Disagree rule: require same outcome AND both claims `basis=measured` AND same benchmark/dataset in `conditions`; ignore claims whose quote is motivation/related work (role `intro`/`related`); require `about` slug to be a concept with >= 2 papers measuring it; drop concepts whose name is a benchmark | `py/ideas_api.py` `_contested` (Rust port: same function) | code only | false-flag rate 100% -> expect near 0; keeps "disagree" credible in the UI |
| 6 | Judge prompt: say explicitly that qualifier words that do not change the technique ("for agents", "model-based", "empirical", word order, "analysis") mean `same`; add 4-6 few-shot pairs from this audit (gold-03/05/08/15 same; gold-24/26/35 different); say child_of means the child changes a design parameter, not the context. Keep reasoning low | judge prompt in `scripts/pilot/label_v3.py` (and the `--rejudge` variants in `eval_linking.py`) | +~1K tokens per 12-pair request, about +10% judge cost | 17 of 36 downgrades and part of the 11 over-links; re-measure with `eval_linking.py --rejudge` (about $0.02) before adopting |
| 7 | Fix child direction: store `child_of` as (child, parent) once; normalise gold rows; make judge output explicit "a_is_narrower" instead of `parent_of/child_of` | `label_v3.py` judge schema, `tests/ideas/gold_pairs.csv`, `eval_linking.py` | small | removes a silent source of wrong parent links |
| 8 | Do not merge a candidate into a slug when the new name adds a severity/level/tool/setting qualifier the target's definition lacks; make it a child. One cheap check after "same": ask the judge "does A add a qualifier?" only for pairs whose word sets differ by >= 1 content word | merge step of `label_v3.py` | +1 small call for the subset | cuts over-merge (4 of 20) |
| 9 | Tables: header = first rows until the first data-like row, skipping a caption/`\caption` row inside `tabularx`/longtable; drop repeated `\endhead`/`\endfirsthead` rows; keep `\mathbf{}` -> bold; join all header rows into `columns` | `src/papers/latex/table.rs` (+ `table_tests.rs` cases from 2607.07946 U4, 2501.12948 U2) | code only | 3/6 tables had a defect |
| 10 | Shortlist: restrict to k=2 above 0.88 or lexical Jaccard >= 0.6 and skip pairs whose slugs are both already linked to the same parent | `candidates`/`shortlist` in `label_v3.py` | saves judge calls (17/20 near candidates were easy negatives) | recall on 2 misses needs a lexical rule on "taxonomy"-type heads, not more k |

Order to do: 1, 2, 5, 9 (code only, no LLM) then 3, 4 (prompt and filter, free or cheaper) then 6-8 with one `--rejudge` run to confirm.

## Caveats
- One judge (Sonnet), one pass; role and "partly" calls are judgemental. The Opus tie-break set is `disputed.jsonl` (30 items, full packets).
- Link sample "merged" excludes trivially different spellings (case, plural, order); including them would lower the merged error rate.
- The near-not-merged pool (9058 candidates) is dominated by easy negatives; 20 random draws cannot estimate the missed-merge rate precisely (2 of 20, CI 3-30%).
- Original (pre-resolution) concept names come from `paragraphs.v3.json.raw.json`, matched by quote.

## Opus tie-break (30 disputed items, `verdicts_opus.jsonl`)
Agreement with Sonnet: **24 of 30 = 80%** on the verdict (label-37 agrees on the verdict but not the reason). The 6 changes:
- parse-10 wrong -> partly (text is usable, role is wrong); parse-14 partly -> wrong (a two-line code fragment is not a usable chunk). The parse counts do not change.
- label-10 partly -> ok: the `vs` "complete initial disclosure" paraphrases the chunk's topic sentence ("detailed customer opening").
- label-37 stays partly, but "improves for every strategy" is true under its stated condition (Overall, n=85). The real defect is claim 3 (`mixed`, odd `vs`). Take it out of the overclaim examples.
- gold-12: the judge's child_of -> same (keyword vs term/symbol search is the same technique). gold-22 and gold-23: the judge's parent_of is defensible (b = a plus a design choice), so they no longer count as judge over-links.

Corrected rates: Parse unchanged (3 wrong, 16 wrong+partly). **Label wrong+partly 21 -> 20 = 40% (28-54)**; wrong unchanged (3); overclaim type x5 -> x4; 30 of 50 fully correct. Link and disagree unchanged. **Gold: judge wrong in 27 of 36 = 75% (59-86)**, now 18 same-downgrades and 9 over-links.

Fix ranking: nothing is dropped and the top 5 keep their order. Fix 1 gains evidence (parse-08 also lost two `Table~\ref`). Fix 4 gains evidence (parse-14). Fix 3(d): "vs must appear in the chunk" should accept a paraphrase, or it will strip valid `vs` like label-10. Fix 6: don't teach the judge that every instance-of-a-general-idea pair is `different` (gold-22/23 are fair children).

## After fixes (2026-11-29)
Same sample (seed 2026, packets in `tests/audit/packets`), same reference verdicts (`verdicts_sonnet.jsonl` + Opus changes). Small n; judged by one reader (Sonnet), so read the direction, not the decimals. Code: fixes 1+2 `cfb2493`, fix 4 `bafa2c5`, fixes 3+5 in the commit after it.
`obs.eval_record` does not import right now (the Postgres port of `py/obs.py`/`pgdb.py` is mid-flight), so the numbers below are not in the evals table yet.

| Fix | Measure | Before | After |
|---|---|---|---|
| 1 refs resolved (`inline.rs`, label->number map from a first walk; parser `latex-5`) | chunks with a dangling "Figure,"/"Table,"/"Section," on the 32 papers (5535 chunks) | 775 | 134 (strict regex, ref kind followed by punctuation or a verb: 29 left in 8 papers; causes: `\captionof` inside a float, labels inside minipage/macros) |
| 2 roles (`role.rs`: dropped approach/design/setting/setup/configuration, added statistics/benchmark construction/selection -> data, "pipeline validation" -> eval) | audited headings changed | - | 3.6 Pipeline Validation other->eval; 3.3 Benchmark Statistics eval->data; B Full Corpus Statistics appendix-eval->appendix-data; Approach 2 architecture->training (inherits parent); 4.2 Key Characteristics eval->data (parent "Benchmark Construction", correct). "Introduction -> training" (2607.21217) did not reproduce on re-parse (it is `intro`). Heading "statistic" matched "statistically" in a caption: fixed to "statistics" |
| 3 label prompt (`SYS`, prompt `v3.1`, hash stored in `paragraphs.v3.json` `prompt` and in `.raw.json` `_prompt`) | the 50 audited label chunks re-labelled (`scripts/audit/relabel_audited.py`, deepseek-v4.1-flash, reasoning low, $0.17), judged by me with the verdict_sonnet criteria | wrong 3, wrong+partly 20 (40%) | wrong 0, wrong+partly 8 (16%) |
| 4 `_contested` (measured both sides, same outcome, compatible conditions/metric) | concepts flagged on the whole library | 6 (6 false) | 2 (both still false: coarse concept, a "models fail" claim vs a "techniques solve more with hints" claim) |
| 5 judge prompt `j2` (`JUDGE_SYS`, qualifier-only = same, 7 few-shot pairs) | 36 disputed gold pairs, agreement with the reference label (agent label, judge label where the audit sided with it, Opus changes; child_of/parent_of count equal) | 17/36 with the old prompt re-run in the same harness (9/36 in the audit run) | 25/36; held-out (the 29 pairs that are not few-shot examples) 15/29 -> 18/29; true-same pairs judged same 5/18 -> 11/18; true-different judged different 4/10 -> 8/10 |

Fix 3 detail: 14 of the 20 defects are gone (junk chunks no longer get concepts/claims: log line, tool output, file listing, function signature, `{severity_instruction}` no; future work, prompt text, definition, method description give no claims; anecdote and "could help" are `asserted`). Still partly (6): label-00 (weak concept from a caption), 06 (placeholder still gets "Parameterized prompt template"), 14 (hedge lost), 29 (intro background stat kept as a measured claim), 37 (direction of a table claim), 23 (invented `vs`). New defects (2): label-25 (mixed DPO table became `neutral` with two cherry-picked rows), label-45 (concept invented from an agent transcript that leaks `\end{Verbatim}`; fix 4 of the report, the verbatim parser, is not done). One sample at temperature 0.1 on re-parsed chunks: part of the change is noise.
Fix 5 caveat: 7 of the 36 pairs are the few-shot examples, so the 25/36 is optimistic; use the held-out 18/29. 11 pairs the judge still gets wrong are mostly `parent_of` where the agent said `different` (component vs setup).
Not done: report fixes 4 (pre-filter/verbatim merge), 6-10. Reproduce: `scripts/audit/relabel_audited.py`, `scripts/audit/show_relabel.py`, `scripts/audit/rejudge_gold.py [--old]`; `eval_linking.py --rejudge v5` uses the same `JUDGE_SYS`.

## Independent re-audit v3.1 (2026-11-29)
The fix agent graded its own re-labelling of the audited 50 chunks (8/50 wrong+partly). This is a fresh check. Sample: seed 2027, 40 chunks (35 with labels + 5 long result-ish chunks without claims; only 5 such exist) from the 9 papers that are NOT in the 2026 sample (`scripts/audit/sample_v31.py`, `tests/audit/packets_v31/label.jsonl`). Labelled with prompt v3.1 through the same harness (`relabel_audited.py`, PACKET env). **Model: Haiku via `claude -p --model haiku` (subscription, ANTHROPIC_* keys stripped), not DeepSeek: the OpenCode limit was over.** So this is "v3.1 prompt + Haiku", not comparable one-to-one with the DeepSeek numbers above. Cost reported by the CLI about $0.14. Raw output `tests/audit/relabel_v31_haiku.json`. Judged strictly by one reader (Sonnet 5.5) with the same criteria as the first audit.

| Verdict | n of 40 | % (Wilson 95%) |
|---|---|---|
| wrong | 0 | 0% (0-9) |
| partly | 7 | 18% (9-32) |
| unsure | 1 | 3% |
| fully correct | 32 | 80% (65-90) |
| wrong + partly | 7 | 18% (9-32); with unsure 20% (10-35) |

Compared with the fix agent's own 8/50 = 16% (CI 8-29): consistent, the CIs overlap, so v3.1 is about 15-20% wrong+partly on unseen papers, not clearly better than 16%. Old v3 was 40% (28-54) on the first sample; the improvement over v3 is real, the size is uncertain.
Defects (the 8 are in `disputed_v31.jsonl` for the Opus tie-break): concept/claim subject mismatch (v31-02, v31-28: claim about the model attached to the evaluation-method concept), concept more specific than the chunk (v31-05, v31-25), weak concept from a stats-table caption (v31-36), weak name (v31-32), basis `asserted` for a measured ranking (v31-01), and one result table with no label at all (v31-17, unsure: harness failure or missed claim). No junk-chunk concepts, no invented numbers.
Caveats: 3 of 40 got no label (v31-17, v31-37 prompt template, v31-39 corpus table; the last two are correct). One judge, one pass; Haiku not DeepSeek; only 5 "no claims" chunks exist so the missed-claim check is thin. Recorded with `obs.eval_record` suite `label-audit-v31-independent`.

## Disagree flag (2026-11-29, second pass)
`_contested` flagged 2 concepts, both false: (1) "unit-test-based bug fixing": a claim `vs None` "models fail on SWE-bench" (negative) against "techniques solve more with hints" (positive), different outcomes and no counterpart; (2) "code localization": same shape. Cause: with `vs` empty, direction is the sentiment of the sentence, not an effect against a counterpart, and the coarse concept groups unrelated claims. Fix (`py/ideas_api.py`, `_comparable`/`_compare`): both claims measured with a number each, a real counterpart (`vs` non-empty and equal), same outcome, no clashing benchmark or metric, different papers. `_compare` also returns agreements, stored as `agreeing` on each idea (same rules, same direction).
Check: of 686 opposite-direction cross-paper pairs on the 32 papers only 4 (2 distinct) have a real counterpart and are both measured, all "global vs single-dump deduplication" (2406.17557 downstream performance vs 2401.02954 duplicates removed): different outcomes, not a disagreement. 10 random near-misses (seed 2027): none is a disagreement. So the correct list is empty: 0 flags, 0 agreements, precision undefined. There is currently no real disagreement among the 32 papers; it will fill as more papers with the same counterpart arrive.

## Opus tie-break v3.1 (8 disputed items, `verdicts_opus_v31.jsonl`)
Judged from the chunk text alone. Agreement with Sonnet: 7 of 8 on the verdict. The change: v31-17 unsure -> wrong (a results table with no label is a missed result, whatever the cause). v31-32 stays partly, but the main defect is rel `uses` where the chunk says "we propose", not the concept name.

Corrected rates (n=40): **wrong 1 = 3% (0-13); wrong+partly 8 = 20% (10-35)**; fully correct 32 = 80% (65-90). No unsure left.
Main remaining error type: concept or claim subject not grounded in the chunk (4 of 8: v31-02, 05, 25, 28; detail imported from elsewhere in the paper, or a model's result attached to the evaluation-method concept). Next: basis `asserted` for measured statements (v31-01, 02).

## Prompt v3.2 re-label, same seed-2027 sample (2026-11-30)
v3.2 (`SYS` in `scripts/pilot/label_v3.py`): GROUNDING rule (concept/about/vs only from the chunk's own words; a model's result is not about the evaluation method), measured for qualitative rankings/comparisons from the paper's own runs, `uses` never when the chunk says "we propose/design". Same 40 chunks, Haiku via `claude -p`, harness `relabel_audited.py` (`tests/audit/relabel_v32_haiku.json`, $0.16). Graded strictly by me; 10 disputed items (`disputed_v32.jsonl`) went to one Opus agent (`verdicts_opus_v32.jsonl`), which changed 2 (v31-10 ok -> partly, v31-15 partly -> wrong).

| | v3.1 | v3.2 |
|---|---|---|
| wrong | 1 (3%, CI 0-13) | 5 (12%, CI 5-26) |
| wrong + partly | 8 (20%, CI 10-35) | 13 (32%, CI 20-48) |

**v3.2 is not better; the point estimate is worse (CIs overlap).** Fixed: basis `asserted` on measured rankings (v31-01 ok), `proposes` for "we propose" (v31-32 concept). Not fixed: ungrounded subjects (v31-02, 05, 15, 33 still attach to an imported or evaluation-method concept). New regressions: the "no claim" rules now drop measured results (v31-17, 18, 28: missed result = wrong) and a corpus-statistics table gets 3 invented concepts (v31-39). Next: restrict the no-claim rule to non-result chunks, and require a claim when the quote has a number plus a named system; keep v3.1 as the default until a v3.3 beats 20%.

## Opus independent check (results) (2026-11-30)
Seeded random sample (Python `random.Random(4242).sample`, rows ordered by paper, uid) of 30 of the 320 `live.idea_results` rows with fit='fit'. Each judged against its cited chunk in `library/arxiv/<yymm>/<id>/parsed/doc.json` (by anchor) without reading the earlier Sonnet verdicts: numbers exact, A vs B a fair test of the named idea, direction right. Verdicts in `verdicts_opus_results.jsonl`.

**Precision 30/30 = 100% (Wilson 95% CI 89-100).** No wrong rows. Numbers matched the source in every case, column mapping included (multi-column tables in 2401.02954 T5/T7, 2406.17557 T2, 2605.08366 T1), and lower-is-better perplexity got the right direction.
Minor, not counted as wrong: r11 (2603.26233) marks queries per task as higher-better, which follows the paper's "improved" framing but is a count, not a score; r17 unit '%' while the values are fractions; r10 benchmark label "Pass" stands for Pass^3.
Caveat: the sample is concentrated (2401.02954 is 12 of 30 and 2406.17557 is 5), so it says little about the long tail of papers.

## Parse re-audit latex-6 / pdf-1 (2026-11-30, seed 2028)
Sampler `scripts/audit/sample_parse6.py` (reuses `sample.py` span locator), 40 chunks over all 1,390 parsed papers (1,372 latex-6, 18 pdf-1): 24 LaTeX non-table, 6 LaTeX tables, 10 pdf-1 (pdftotext source). Packet `tests/audit/packets_p6/parse.jsonl`. Judged strictly by one reader (Sonnet 5.5) against the raw span; 11 unsure/partly/wrong items (`disputed_parse6.jsonl`) tie-broken by one Opus agent (`verdicts_opus_parse6.jsonl`; changed p6-09 partly->ok, p6-18 wrong->partly, p6-00/02 unsure->partly).

| Metric | pre-fix (latex-4/5, n=30) | now (n=40) Wilson 95% |
|---|---|---|
| Text fidelity | 57% | 34/40 = 85% (71-93); LaTeX 28/30 = 93% (79-98), PDF 6/10 |
| Role accuracy | - | 36/40 = 90% (77-96) |
| Table rows/cells | - | 6/6 = 100% (61-100), no wrong cell/header |
| Wrong + partly | 53% (36-70) | 10/40 = 25% (14-40); LaTeX 6/30 = 20% (10-37), PDF 4/10 = 40% (17-69) |
| Wrong | 10% (3-26) | 2/40 = 5% (1-17) |

Fidelity and wrong+partly improved clearly (CIs barely touch for wrong+partly: 36-70 vs 14-40). Caveats: tables n=6 only; 3 sources not located (p6-00 matched a sibling caption), so the check there used the chunk alone; one judge.

Error types, ranked, with concrete fixes:
1. PDF fallback junk and layout (4 of 10): TOC line, display equation promoted to section heading, flattened superscripts ("2 15"), soft hyphen kept / real hyphen lost. Fix `pdf` path: drop lines with dot leaders or "Contents" sections; never take a line with math symbols or under 3 words as a heading; join `-\n` and strip U+00AD only.
2. Junk chunks kept as prose (p6-17 agent terminal output, p6-21 JSON example, p6-15 orphan sentence after a dropped equation): treat `trajectoryCode`/verbatim/lstlisting/JSON-looking blocks as `kind=code` (skipped by labelling); keep a one-line equation placeholder so following "Where ..." sentences have a referent.
3. Leaked TeX tokens (p6-18 `\looseness=-1`, p6-21 `example_2`): strip `\looseness`, `\needspace`, `\vspace`-style assignments with their `=-1` argument in `inline.rs`.
4. Role by section heading (p6-00 convergence plot -> training, p6-02 "Models" -> architecture): in `role.rs` map "convergence", "results plot", "models" under an evaluation paper to eval/other; captions inherit from their float's text, not the appendix parent.

## Prompt v3.3 (v3.1 + only the two v3.2 fixes), same seed-2027 sample (2026-11-30)
v3.3 = v3.1 plus (a) basis measured for rankings/results from the paper's own runs, (b) `uses` never when the chunk says "we propose/design". Haiku via `claude -p`, same harness (`relabel_v33_haiku.json`, $0.16). 14 items to one Opus tie-break (`disputed_v33.jsonl`, `verdicts_opus_v33.jsonl`).

| | v3.1 | v3.3 |
|---|---|---|
| wrong | 1 (3%) | 2 (5%) |
| wrong + partly | 8 (20%) | 9 (22.5%) |

**Not adopted; v3.1 stays the default** (needs < 20% and wrong <= 3%). Fixed: proposes/design (v31-10 ok), measured rankings. Remaining: model results filed under the evaluation-method concept (v31-18, 28, 33, 17, 08), invented concepts from tables (v31-36, 39), and basis `asserted` for own-run observations (03, 13). The grounding defect needs a different fix than prompt wording (e.g. a post-check that `about` appears in the quote).

## Parser latex-7 / pdf-2: recheck of the latex-6 sample (2026-11-30)
Fixes from the ranked list above (commits 4b51543, role fix after it), all 1,390 sourced papers re-parsed (1,372 latex-7, 18 pdf-2, 0 failed; 3,911 `code` chunks now kept out of prose). `scripts/audit/recheck_parse7.py` finds each of the 40 audited chunks in the new docs by text; the 10 partly/wrong items were judged again by hand against the Opus notes (`recheck_parse7.json`).

| item | was | now |
|---|---|---|
| p6-00 convergence caption role | training | eval: fixed |
| p6-02 "3.2 Models" role | architecture | data (parent "Finetuning data and models"): defensible, training would be better |
| p6-15 orphan "Where U and W ..." | no referent | `[equation]` marker leads the paragraph: fixed |
| p6-17 terminal output | prose | code: fixed |
| p6-18 `=-1` leak | leaked | gone: fixed |
| p6-21 JSON prompt example | prose | code: fixed |
| p6-30 "2 15" | flattened | `2^{15}`: fixed |
| p6-31 TOC line | kept | dropped (0 dot-leader lines left in the doc): fixed |
| p6-33 hyphens | "engi- neering", "testsagent" | "engineering", "agent-tests-agent": fixed |
| p6-39 equation heading, subscripts | wrong | `pr_1`, no equation heading: text fixed, role still `other` |

Same-sample result: text fidelity 40/40, role 38/40, wrong+partly 2/40 (suite `parse-audit-latex7`). **Optimistic**: the fixes targeted exactly these chunks, so this is a regression check, not a quality number. The next independent number needs a fresh seed.

## Independent parse audit latex-7 / pdf-2 (seed 2029)
Fresh sample so the number is not tuned to the fixes. `scripts/audit/sample_parse7.py` = `sample_parse6.py` with seed 2029, versions latex-7/pdf-2, plus two locator fallbacks (tables: header/row window when the caption is not verbatim; PDF: sliding window over plain `pdftotext`). Same mix over all 1,390 papers: 24 LaTeX non-table, 6 LaTeX tables, 10 pdf-2 (pdf-2 is only 18 papers; 6 of the 10 come from one paper, 2608.25512). Packet `tests/audit/packets_p7/parse.jsonl`, verdicts `tests/audit/packets_p7/verdicts.jsonl`. One strict judge (Opus 5.5) against the raw span; 3 spans the sampler got wrong (p7-15 hit the Conclusion, p7-24/26 hit sibling tables with the same header) were located by hand in the source. Role is scored strict (a generic `other` where a specific role fits counts as an error) and lenient (`other` accepted).

| Metric | latex-6 / pdf-1 (seed 2028) | latex-7 / pdf-2 (seed 2029) Wilson 95% |
|---|---|---|
| Text fidelity | 34/40 = 85% (71-93) | 32/40 = 80% (65-90); LaTeX 25/30 = 83% (66-93), PDF 7/10 = 70% (40-89) |
| Role accuracy | 36/40 = 90% (77-96) | strict 32/40 = 80% (65-90); lenient 35/40 = 88% (74-95) |
| Table rows/cells | 6/6 = 100% (61-100) | 6/6 = 100% (61-100), no wrong cell/header; multirow/multicolumn right |
| Kind (code vs prose) | - | 38/40 = 95% (83-99) |
| Wrong + partly | 10/40 = 25% (14-40) | 16/40 = 40% (26-55) strict; 13/40 = 32% (20-48) without `other`-only and heading-only items |
| Wrong | 2/40 = 5% (1-17) | 1/40 = 2% (0-13) |

**No measurable improvement on fresh data.** Every interval overlaps the latex-6 one; the point estimates are flat or worse (partly a stricter role rule, partly new error types the latex-6 fixes did not address). The latex-6 fixes themselves held: no TOC lines, no `\looseness`-style leaks, no superscript flattening in PDF, `[equation]` markers for `equation` environments, JSON/terminal output as code. The 40/40 recheck number in the previous section was a regression check, as it said. Caveats: one judge, n=40, PDF n=10 with 6 from one paper, tables n=6.

Remaining error types, ranked, with concrete fixes:
1. Role from section keywords (6 strict: p7-11, 18, 26, 32, 38 misfiled; p7-10, 17, 27 `other`). In `role.rs`: "framework" maps to architecture even under an evaluation/analysis parent (p7-18); "implementation" loses to "case study" -> eval (p7-32, 38; 2608.25512 ch. 5 "Implementation and Case Study"); a regression over model results under a data-looking parent -> appendix-data (p7-26). Fix: let an eval/analysis parent win over child keywords "framework"/"setup"; rank "implementation" (-> infra) above "case study"; add "error analysis", "error themes", "regression analysis" -> eval; for a benchmark paper map the benchmark-name section and "teleoperation data"/"release" -> data instead of `other`.
2. Dropped citations leave broken sentences (p7-04 "described by to a", p7-17 "similar to."). Fix in `inline.rs`: when `\citet`/`\citeauthor`/`\cite` is used as a noun (preceded by "by", "to", "of", "in", "from", "following", "see" or sentence start), emit the author list from the .bib/.bbl (or `[cite]`) instead of nothing; keep dropping parenthetical `\citep`.
3. Display math without marker (p7-00): `\[ ... \]`, `$$ $$`, `align*`/`gather*` are dropped silently while `equation` gets `[equation]`. Fix: emit the same marker for all display-math forms.
4. Macro / superscript leaks in LaTeX (p7-09 `pass\textsuperscript{4}` -> "pass4"; p7-20 `$\mathbf{Pass\text{\textasciicircum}5}$` raw, "App. Appendix C"). Fix: `\textsuperscript{x}` -> `^{x}` (as pdf-2 already does), `\textasciicircum` -> `^`, unwrap `\text{}` inside math; when a `\ref` resolves to "Appendix X", drop a preceding "App."/"Appendix" word.
5. PDF hyphenation and headings (p7-33 "selfmanagement", p7-39 "Seamless- MSA"/"thirdranking"; p7-33/34 "2.3.<spaces>Title" heading missed; p7-36 "Definition 28. ... defined as:" taken as a heading). Fix in `pdf.rs`: at `-\n` keep the hyphen when the next word starts uppercase or the prefix is a known compound head (self, non, multi, third, ...), and never emit "- " (strip the space after a line-end hyphen); accept headings with runs of spaces after the number; never take lines starting "Definition/Lemma/Theorem/Proof N." or ending with ":" as headings.
6. Code-like blocks as prose (p7-38 PDF "Algorithm N" pseudocode flattened to one line, the only `wrong`; p7-23 LaTeX prompt template in `quote`+`\ttfamily`). Fix: in `pdf.rs` a line "Algorithm N <title>" followed by a run of bare line numbers starts a `kind=code` block until the next blank line + prose; in LaTeX treat `\ttfamily`/`\texttt` blocks containing `{placeholder}` braces as `kind=code` (prompt).
7. Sampler: caption-less table locate by rows hits sibling tables with the same header (p7-24, 26). Fix in the next sampler: match on a body row with numbers, not the header.
