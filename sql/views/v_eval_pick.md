# v_eval_pick: verification note

Checked on a `.backup` copy of registry.db (2026-11-27); the real DB was not written.

- eval_results rows: 21,318. After filters (dup_of/mirror_of NULL, value_pct not NULL): 16,156. View rows: 15,923.
- Uniqueness: groups with more than one row per (model_id, bench_id, subset, effort, checkpoint, variant, harness, n_shot, cot, tools): **0**.
- `merged_into` chains: 0, so one `COALESCE(merged_into, id)` hop is enough.
- Effort distribution in the view: default 11,089; high 1,182; low 538; max 1,420; medium 456; none 322; xhigh 916.
- Query time: `SELECT count(*)` over the view about 0.05 s.
- ARC-AGI, qwen3.8-27b: low/medium/none/xhigh (ARC-AGI and ARC-AGI-2). deepseek-v4.1-flash: high/low/max/none on ARC-AGI, -2, -3.
  Epoch (inspect) and ARC Prize rows land in different identities, so they do not collide.

Open points: `source_kind='third_party_paper'` (3,307 rows) is not in the spec; ranked after human_preference, before self_reported.
`minimal` is its own level between none and low (glm-5.2 has both; both survive). `thinking 1k/8k/16k/32k` to low/medium/high/xhigh is a guess.
ARC-AGI-3 ARC Prize rows have value_pct about 0.85 (a fraction not scaled to percent): an importer issue, not fixed here.
