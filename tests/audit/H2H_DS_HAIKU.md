# Head to head: DeepSeek v4.1-flash vs Claude Haiku, same items (2026-11-29)

No new DeepSeek calls: its outputs are the fix agent's runs (`h2h/deepseek_label.json`, `h2h/deepseek_judge.json`). Haiku ran the same prompts
(label `v3.1` SYS via `scripts/audit/relabel_audited.py` with `ZOO_LLM=claude`; judge `j2` via `scripts/audit/judge_haiku.py`), `claude -p --model haiku`, subscription login (API env vars removed).
Grading: shuffled A/B per item (keys in `h2h/label_key.json`, `h2h/judge_key.json`), graded blind by one reader (Sonnet), strict audit criteria; grades in `h2h/label_grades.json`. Small n, one grader: read the direction.
Items where the two grades differ: `h2h_disputed.jsonl` (16 label + 9 judge) for the Opus tie-break.

| | DeepSeek | Haiku |
|---|---|---|
| Label, wrong (50 chunks) | 2/50 = 4% [1-13] | 1/50 = 2% [0-10] |
| Label, wrong+partly | 12/50 = 24% [14-37] | 11/50 = 22% [13-35] |
| Judge j2 agreement with reference (36 pairs) | 25/36 = 69% [53-82] | 26/36 = 72% [56-84] |
| Judge held-out (29, no few-shot) | 18/29 | 19/29 |
| true-same judged same / true-different judged different | 11/18, 8/10 | 13/18, 10/10 |
| Latency | not recorded in the old run | label: 47 calls, whole run ~28 min wall (one paper at a time, ~35 s per call); judge: 3 calls, 11-15 s each |
| Failures / unparseable | not recorded in the old run | 0 retries, 0 empty labels, 0 bad judge replies |
| Tokens / cost | label 195k in, 250k out, ~$0.17 (OpenCode) | label 310k out (+cached input), CLI list cost $0.20; judge $0.005 (subscription, not billed) |

The fix report's "wrong 0, wrong+partly 8 (16%)" for DeepSeek was graded less strictly; here the same outputs get 2 wrong, 12 wrong+partly. Compare only the two columns of this table.

Where they differ (16 label chunks; Haiku better on 8, DeepSeek better on 7, 1 shifted wrong/partly): Haiku adds fewer concepts from junk (placeholders, prompt text, caption: labels 00, 06, 13, 16, 45)
and keeps hedges (14, 29 cited); DeepSeek is better on claim coverage (limitations 11, 27 where Haiku misses a limitation claim) and on a few concept/claim matches (10, 23). Both give weak table claims (02, 25, 37).
Judge: Haiku fixes the DeepSeek over-hierarchy on same pairs (00, 01, 14, 25, 28), but over-collapses hierarchy to same/different (10, 20, 34) and calls 11 child_of.

## Verdicts
- Labelling: tie. Differences (2 vs 1 wrong, 12 vs 11 wrong+partly) are far inside the CIs; Haiku is not worse. Cost: Haiku is free on the subscription but slower and rate-bound; DeepSeek was $0.17 per 50 chunks.
- Judge: tie, Haiku +1 pair (26 vs 25), same-pair recall better (13/18 vs 11/18). Not significant.
- Neither loses, so Sonnet is not needed for these two tasks. Test Sonnet only if the Opus tie-break on `h2h_disputed.jsonl` shows Haiku losing claims (limitations/claim coverage) or hierarchy calls.

## Opus tie-break
Opus re-graded the 25 disputed items from their source text, then opened the keys. Note: `h2h_disputed.jsonl` is not blind (it names both models and carries Sonnet's grades), so this pass was blind to the A/B key file only.
- Label, 16 chunks. Opus agrees with Sonnet on 12. Changes: 16 Haiku p->o (the purpose-clause claim is fine), 17 DeepSeek p->o, 37 DeepSeek w->o and Haiku p->o (no table misreadings found), 47 DeepSeek p->o (the counts and 2289 total are right).
  Corrected over 50: wrong DeepSeek 1/50 = 2% [0-10], Haiku 1/50 = 2% [0-10]; wrong+partly DeepSeek 9/50 = 18% [10-31], Haiku 9/50 = 18% [10-31].
- Judge, 9 pairs. All 9 agree with Sonnet vs gold: DeepSeek 25/36 = 69% [53-82], Haiku 26/36 = 72% [56-84].
- Pattern holds. DeepSeek adds concepts from junk (caption, placeholder, transcript, example) and drops hedges (29). Haiku misses claims (11 third limitation, 23 second claim) and makes up concept fits (04, 10).

Verdict: no significant difference on either task (labelling 9 vs 9 wrong+partly, judge 25 vs 26 of 36).
