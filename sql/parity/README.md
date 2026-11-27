Parity queries for `scripts/parity.sh`: one `<table>.sql` per table whose ids depend on insert order
(parallel `add`). Select natural keys instead of ids and write `${db}.` before every table name, e.g.

    select m.slug, b.name, r.value from ${db}.eval_results r
    join ${db}.models m on m.id = r.model_id join ${db}.benchmarks b on b.id = r.benchmark_id
