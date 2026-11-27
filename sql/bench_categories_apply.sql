-- Fill benchmarks.category from seeds/bench_categories.csv (keyed by benchmarks.name).
-- Only rows with an empty category are touched; safe to run repeatedly.
-- usage: cd zoo && sqlite3 registry.db < sql/bench_categories_apply.sql
DROP TABLE IF EXISTS temp.temp_bc;
CREATE TEMP TABLE temp_bc (name TEXT, category TEXT);
.import --csv --skip 1 seeds/bench_categories.csv temp_bc
UPDATE benchmarks
   SET category = (SELECT t.category FROM temp_bc t WHERE t.name = benchmarks.name)
 WHERE name IN (SELECT name FROM temp_bc)
   AND (category IS NULL OR category = '');
DROP TABLE temp.temp_bc;

-- one name for agent benchmarks (older importers wrote 'agents')
UPDATE benchmarks SET category='agentic' WHERE category='agents';
