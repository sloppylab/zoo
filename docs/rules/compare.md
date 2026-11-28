# Comparing two models on benchmarks: the one rule

Used by `zoo report compare`, `/api/compare` and the UI Compare "Head-to-head". One implementation (Rust,
`src/report/compare.rs`); the UI renders its JSON and never recomputes wins.

## 1. Which rows count
Input is the view `v_eval_pick` (sql/views/v_eval_pick.sql): `eval_results` with `dup_of IS NULL AND mirror_of IS NULL`,
`value_pct IS NOT NULL`, benchmark resolved through `merged_into` to its **identity** (`bench_id`), effort normalised
(`effort` ∈ `none|minimal|low|medium|high|xhigh|max|default`), and exactly one row per
`(model_id, bench_id, subset, cond)` where `cond = (effort, checkpoint, variant, harness, n_shot, cot, tools)`.
Pick rule inside a group: `source_kind` independent_run > leaderboard > human_preference > third_party_paper > self_reported; then
`trust_tier` A > B > C; then latest `eval_date`; then lowest `id`.

Tier C (self-reported) rows are excluded unless `--include-self-reported`.

## 2. One value per model per benchmark identity × subset
For each model and `(bench_id, subset)`, the candidate conditions are its rows. Pair the two models:
1. **Same cond** present for both → use it (if several, the one with the highest effort rank). `matched = exact`.
2. Else **same effort**, other cond fields differ → use it. `matched = effort`.
3. Else each model's **best effort** row (highest effort rank: max > xhigh > high > default > medium > low > minimal > none;
   ties → higher value). `matched = best_vs_best`, flagged in output and UI (the user sees "max vs high").
Never pair rows from different `n_shot` when both are non-null and differ, unless rule 3 applies (flagged).
4. **Effort mismatch is not counted.** If the chosen pair has different efforts on any subset (e.g. `max` vs `none`, or `default`
   vs `high`), the family is still listed (`counted: false`, with `effort_a`/`effort_b`) but is excluded from wins, ties, the
   category mean z, the overall score and the CI. `overall.n_excluded` and `categories[].n_excluded` say how many. The UI
   shows them hatched with the chip "effort differs: max vs none". `default` means the source did not state an effort
   (shown as "unspecified"); `none` means reasoning off.

## 3. Families
A benchmark identity with subsets is one **family**. The family score of a model = mean of `value_pct` over subsets
present for **both** models (subset-level detail stays in the drill-down). A row with `subset IS NULL` and subset
rows for the same identity: prefer the `NULL` (overall) row when both models have it.
Families are the unit of counting: ParseBench chart/table/layout = 1 family.

## 4. Margin and normalisation
Per family: `diff = a − b` in points (sign flipped when `higher_is_better = 0`), and
`z = diff / sd`, where `sd` is the standard deviation of that identity's family score across **all** models with a
result (min 5 models; fewer → `sd = NULL`, family still counted in wins but not in the z aggregate).
`tie` when `|diff| < max(0.5, stderr_a + stderr_b)` (stderr NULL → 0).

## 5. Aggregates
- **Wins**: families won/lost/tied (weight 1 per family). Report `n_comparable`.
- **Category score**: per `benchmarks.category`, mean z over its families; overall = mean of category scores
  (each category weight 1, so 30 knowledge families do not drown 3 agentic ones). Categories with 0 comparable
  families are omitted, not zero.
- **CI**: bootstrap over families (1000 resamples, fixed seed 42) of the overall score → 95% interval.
  Winner is stated only when the interval excludes 0; otherwise "no clear winner".

## 6. Output (JSON, stable field names)
```
{ "a": slug, "b": slug, "policy": {"include_self_reported": bool, "effort": "match"},
  "overall": {"score": f, "ci95": [lo, hi], "winner": slug|null, "wins": {"a": n, "b": n, "tie": n}, "n_comparable": n},
  "categories": [{"category", "score", "n", "wins": {...}}],
  "families": [{"bench_id", "name", "category", "a": v, "b": v, "diff", "z", "matched", "effort_a", "effort_b", "counted",
                "subsets": [{"subset", "a", "b"}], "source_a", "source_b"}] }
```

## 7. Golden facts (tests/it/compare_golden.rs, must hold on the live data)
- qwen3.8-27b vs deepseek-v4.1-flash: DeepSeek ahead overall and in reasoning, agentic and math.
- `llamaindex/ParseBench` counts as one family.
- gpt-6.2-astra GPQA-diamond results resolve to one identity.
