# Port status: Python to `zoo`

One row per script, in `build.sh` order (the order is the dependency order). Parity is defined in `docs/rules/rust/data.md` "Parity".
Status: `todo` · `wip` · `green` (parity clean, Python deleted) · a note that explains every remaining difference.

| # | Python | zoo command | Rust module | Status / parity |
|---|---|---|---|---|
| 0 | `build.sh schema lines` | `zoo init` | `db.rs` | green: `.schema` identical (unit test counts tables) |
| 1 | `py/serve.py + py/export_catalog.py` | `zoo serve` | `serve/` | todo: quick win: cmp every /api/* response |
| 2 | `py/import_hf.py` | `zoo add` | `hf/config.rs` | todo |
| 3 | `py/import_tensors.py` | `zoo add` | `hf/tensors.rs` | todo: HTTP Range headers |
| 4 | `py/add_many.sh add_one.sh add_model.sh` | `zoo add <repo>... -j N` | `hf/mod.rs` | todo: rayon, replaces xargs fan-out |
| 5 | `py/backfill_raw.py` | `zoo add --backfill` | `hf/backfill.rs` | todo |
| 6 | `sql/seed_cost_case.sql, seed_hardware.sql` | `(stay SQL) zoo init --seeds?` | `db.rs` | todo: decide: keep as sqlite3 lines |
| 7 | `py/import_benchmarks.py` | `zoo import epoch,lmarena,hf` | `sources/benchmarks.rs` | todo |
| 8 | `py/import_aa.py` | `zoo import aa` | `sources/aa.rs` | todo: HTML |
| 9 | `py/import_llmstats.py` | `zoo import llmstats` | `sources/llmstats.rs` | todo |
| 10 | `py/import_tbench.py` | `zoo import tbench` | `sources/tbench.rs` | todo |
| 11 | `py/import_swe.py` | `zoo import swe` | `sources/swe.rs` | todo |
| 12 | `py/import_more.py` | `zoo import arcprize,matharena,scale` | `sources/more.rs` | todo: split per board if large |
| 13 | `py/import_boards.py` | `zoo import boards` | `sources/boards.rs` | todo |
| 14 | `py/import_openrouter_live.py` | `zoo import openrouter` | `sources/openrouter.rs` | todo |
| 15 | `py/import_readme.py` | `zoo import readme` | `sources/readme.rs` | todo |
| 16 | `py/import_meta.py` | `zoo derive meta` | `derive/meta.rs` | todo |
| 17 | `py/add_stub.py` | `zoo add --stub` | `hf/stub.rs` | todo: gated repos |
| 18 | `py/fill_dates.py` | `zoo derive dates` | `hf/dates.rs` | todo |
| 19 | `py/load_oss.py + py/regrade_oss.py` | `zoo derive oss [files]` | `derive/oss.rs` | todo: also used by serve ingest |
| 20 | `py/classify_models.py` | `zoo derive classify` | `derive/classify.rs` | todo |
| 21 | `py/import_catalogs.py` | `zoo import catalogs` | `sources/catalogs.rs` | todo: offline (data/catalogs) |
| 22 | `py/import_bench_catalog.py` | `zoo import bench-catalog` | `sources/bench_catalog.rs` | todo |
| 23 | `py/seed_bench_specs.py` | `zoo derive bench-specs` | `derive/bench_specs.rs` | todo |
| 24 | `py/import_bench_meta.py` | `zoo import bench-meta` | `sources/bench_meta.rs` | todo |
| 25 | `py/import_bench_harness.py` | `zoo import harness` | `sources/harness.rs` | todo: last: YAML of harness repos, runs/.venv today |
| 26 | `py/import_openllm.py` | `zoo import openllm` | `sources/openllm.rs` | todo |
| 27 | `py/import_helm.py` | `zoo import helm` | `sources/helm.rs` | todo |
| 28 | `py/import_papers.py` | `zoo import papers` | `sources/papers.rs` | todo: offline (data/research) |
| 29 | `py/fill_dataset_meta.py` | `zoo derive dataset-meta` | `hf/dataset_meta.rs` | todo |
| 30 | `py/import_dataset_quality.py` | `zoo import dataset-quality` | `sources/dataset_quality.rs` | todo: offline |
| 31 | `py/apply_bench_identity.py` | `zoo derive bench-identity` | `derive/bench_identity.rs` | todo: seeds/*.csv |
| 32 | `py/check_evals.py` | `zoo check` | `derive/check.rs` | todo: exit 1 on the same hard errors |
| 33 | `py/divergence.py` | `zoo report divergence` | `report/divergence.rs` | todo: stdout bytes |
| 34 | `py/physics.py` | `zoo report physics` | `report/physics.rs` | todo |
| 35 | `py/compare.py` | `zoo report compare A B` | `report/compare.rs` | partial: benchmark head-to-head done as the new rule in `docs/rules/compare.md` (z, wins, CI; golden test `tests/it/compare_golden.rs`; `/api/compare` shells out from `py/serve.py`). The arch/memory/price/train sections of `py/compare.py` are not ported yet, so the file stays |
| 36 | `py/benchtable.py, evolution.py, valuerank.py, memctx.py` | `zoo report <name>` | `report/*.rs` | todo: not in build.sh |
| 37 | `py/add_anthropic.py` | `zoo add --api` | `sources/openrouter_models.rs` | green: replaced; now every closed model of seeds/api_vendors.csv from OpenRouter, not 4 Claude |
| 38 | `py/merge_benchmarks.py` | (delete) | | todo: superseded by apply_bench_identity |
| 39 | `py/import_languages.py` | `zoo derive languages` | `derive/languages.rs` | todo: offline; seeds/languages.csv, dataset_languages.csv, bench_languages.csv; schema `sql/schema_lang.sql`; see `docs/LANGUAGES.md` |

## New commands (not ports)
| Command | What it does |
|---|---|
| `zoo report fit` | Memory and decode-speed calculator for one model (`--all`: data-coverage summary) |
| `zoo report bench` | Quality card per benchmark: is it still worth reading? `--json` includes `sota` (record-setting models by release date). `py/serve.py` shells out to it as `/api/report/bench` (all benchmarks, `--min-models 1`, cached per DB version) for the card on `#/bench/<name>` and the Verdict/Usefulness columns on `#/benches` |
| `zoo report data` | Which pretraining dataset wins on which benchmark, from published ablations. `--compare <id,id,..>` (2-6 dataset ids or `l:<label>`) is the N-way head-to-head within shared setups (`report/data_compare.rs`); `--setups --json` lists every ablation setup with its full table and `--gaps --json` the never-compared dataset pairs and the ranked missing comparisons (`report/data_setups.rs`; served as `/api/report/data-setups` and `/api/report/data-gaps`, shelled out like the others); `py/serve.py` shells out to it as `/api/report/data` (ranking, `--json`) and `/api/dataset-compare?ids=` |

## Serve endpoints not yet in Rust
- `GET /api/concepts` (py/serve.py): returns `seeds/arch_concepts.csv` as a JSON array of row objects (header names as keys, all strings), read on every request. Feature pages (`web/js/views/feature.js`) need it; the Rust serve must port it.

- `GET /api/languages` (py/serve.py, `export_catalog.build_lang`): per language `{code,name,iso3,family,script,claimed:[model ids],trained:[..],measured:[..],scores:[{m,b,v,e}],datasets:[[id,share,n]],benches:[{id,name}]}`, one JSON object `{languages:[..]}`. The language page and `#/langs` need it. `py/import_languages.py` (row in `build.sh` / `update.sh`) is still Python; `/api/catalog` models gained `lang` and `/api/datasets` entries `langs`.

## Measurements
| | Python | Rust |
|---|---|---|
| full build time | | |
| peak RAM | | |

## Later (not during the port)
- Schema ideas found while porting go here, not into `sql/schema*.sql`.
