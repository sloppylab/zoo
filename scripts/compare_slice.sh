#!/bin/sh
# Rebuilds tests/fixtures/compare/slice.sql, the fixture of tests/it/compare_golden.rs, from a scratch DB copy.
#   sqlite3 registry.db ".backup $TMPDIR/zoo-cmp.db" && python3 -I py/apply_bench_identity.py $TMPDIR/zoo-cmp.db
#   sqlite3 $TMPDIR/zoo-cmp.db < sql/views/v_eval_pick.sql
#   scripts/compare_slice.sh $TMPDIR/zoo-cmp.db            (reads only; never pass the real registry.db)
# The file is a standalone sqlite script: it creates the 3 tables the view needs and fills them.
# Slice = every benchmark identity that both models of a golden pair score.
#  - golden models: all their v_eval_pick rows (plus gpt-6.2-astra's raw GPQA-diamond rows for the identity check);
#  - every other model: ONE synthetic row per (model, identity, tier C or not) holding its family score exactly as
#    compare.rs computes it for the sd (overall subset, else mean of per-subset best-effort values). Lossless for z.
set -eu
DB=${1:?scratch db copy}
OUT=$(dirname "$0")/../tests/fixtures/compare/slice.sql
PAIRS="qwen3.8-27b:deepseek-v4.1-flash claude-opus-5:kimi-k3 gpt-6.2-astra:glm-5.3 gemini-3.8-flash:deepseek-v4.1-flash llama-3.1-8b:qwen2.5-7b gemma-2-9b:llama-3.1-8b"
SLUGS=""
INSERTS=""
for p in $PAIRS; do
  SLUGS="$SLUGS${SLUGS:+,}'${p%%:*}','${p##*:}'"
  INSERTS="$INSERTS INSERT INTO ids SELECT bid FROM sc WHERE slug='${p%%:*}' INTERSECT SELECT bid FROM sc WHERE slug='${p##*:}';"
done
sqlite3 "$DB" <<SQL > "$OUT"
CREATE TEMP TABLE sc AS SELECT DISTINCT m.slug, p.bench_id AS bid FROM v_eval_pick p JOIN models m ON m.id=p.model_id;
CREATE TEMP TABLE ids(bid INTEGER);
$INSERTS
CREATE TEMP TABLE sel AS SELECT id FROM models WHERE slug IN ($SLUGS);
CREATE TEMP TABLE ranked AS SELECT p.*, ROW_NUMBER() OVER (PARTITION BY p.model_id, p.bench_id, p.subset, p.trust_tier='C' ORDER BY
    CASE p.effort WHEN 'max' THEN 7 WHEN 'xhigh' THEN 6 WHEN 'high' THEN 5 WHEN 'default' THEN 4 WHEN 'medium' THEN 3 WHEN 'low' THEN 2 WHEN 'minimal' THEN 1 ELSE 0 END DESC,
    CASE WHEN b.higher_is_better=0 THEN -p.value_pct ELSE p.value_pct END DESC, p.eval_id) AS rn
  FROM v_eval_pick p JOIN benchmarks b ON b.id=p.bench_id WHERE p.bench_id IN (SELECT bid FROM ids);
CREATE TEMP TABLE ev AS SELECT * FROM eval_results WHERE id IN (SELECT eval_id FROM ranked WHERE model_id IN (SELECT id FROM sel))
  OR (model_id=(SELECT id FROM models WHERE slug='gpt-6.2-astra') AND dup_of IS NULL AND mirror_of IS NULL AND value_pct IS NOT NULL
      AND benchmark_id IN (SELECT id FROM benchmarks WHERE COALESCE(merged_into,id) IN (SELECT id FROM benchmarks WHERE name LIKE 'GPQA%diamond%')));
CREATE TEMP TABLE synth AS SELECT 100000000 + ROW_NUMBER() OVER () AS id, model_id, bench_id AS benchmark_id, NULL AS subset, ROUND(v,4) AS value_pct,
    NULL AS stderr, NULL AS checkpoint, NULL AS variant, NULL AS reasoning_effort, NULL AS harness, NULL AS tools, NULL AS n_shot, NULL AS cot,
    'leaderboard' AS source_kind, CASE WHEN c=1 THEN 'C' ELSE 'B' END AS trust_tier, 1 AS source_id, NULL AS lbl
  FROM (SELECT model_id, bench_id, trust_tier='C' AS c,
          COALESCE(MAX(CASE WHEN subset IS NULL THEN value_pct END), AVG(value_pct)) AS v
        FROM ranked WHERE rn=1 AND model_id NOT IN (SELECT id FROM sel) GROUP BY 1,2,3);
.mode list
.header off
SELECT 'CREATE TABLE benchmarks(id INTEGER PRIMARY KEY,name,category,higher_is_better,merged_into,version);';
SELECT 'CREATE TABLE models(id INTEGER PRIMARY KEY,slug,name);';
SELECT 'CREATE TABLE eval_results(id INTEGER PRIMARY KEY,model_id,benchmark_id,subset,value_pct,stderr,checkpoint,variant,reasoning_effort,harness,tools,n_shot,cot,source_kind,trust_tier,source_id,raw_model_label);';
SELECT 'CREATE TABLE slice_synth(m,b,v,c);';
.mode insert benchmarks
SELECT id,name,category,higher_is_better,merged_into,version FROM benchmarks WHERE id IN (SELECT benchmark_id FROM ev UNION SELECT benchmark_id FROM synth) OR id IN (SELECT bid FROM ids) OR id IN (SELECT merged_into FROM benchmarks WHERE id IN (SELECT benchmark_id FROM ev)) ORDER BY merged_into IS NOT NULL, id;
.mode insert models
SELECT id,slug,name FROM models WHERE id IN (SELECT model_id FROM ev UNION SELECT model_id FROM synth);
.mode insert eval_results
SELECT id,model_id,benchmark_id,subset,ROUND(value_pct,4),stderr,checkpoint,variant,reasoning_effort,harness,tools,n_shot,cot,source_kind,trust_tier,source_id,CASE WHEN lower(raw_model_label) LIKE '%(xhigh)%' THEN raw_model_label END FROM ev ORDER BY id;
.mode list
.header off
SELECT 'INSERT INTO slice_synth VALUES '||group_concat('('||model_id||','||benchmark_id||','||printf('%.3f',value_pct)||','||(trust_tier='C')||')')||';' FROM synth;
SELECT 'INSERT INTO eval_results(id,model_id,benchmark_id,value_pct,trust_tier,source_kind,source_id) SELECT 100000000+rowid,m,b,v,CASE c WHEN 1 THEN ''C'' ELSE ''B'' END,''leaderboard'',1 FROM slice_synth; DROP TABLE slice_synth;';
SELECT 'ALTER TABLE eval_results ADD COLUMN dup_of; ALTER TABLE eval_results ADD COLUMN mirror_of; ALTER TABLE eval_results ADD COLUMN eval_date;';
SQL
