# Languages: claimed, trained on, measured

Which natural languages a model supports, as three kinds of evidence that are never merged.

| Evidence | Meaning | Source | Table rows |
|---|---|---|---|
| claimed | the maker says so | HF card `language` (`raw_imports` `<repo>#model_info`); later `field_provenance` rows with entity `models`, field `languages`, method `paper` or `prose` (value: JSON list, or `{"langs":[..],"n":119,"quote":".."}`) | `model_languages` `source` = hf_card / paper / prose |
| trained | languages of the datasets the model used (roles pretrain, midtrain, anneal, sft, preference, rl; not eval or referenced) | `dataset_languages`, parsed from `datasets.languages` | `source` = dataset, `ref` = dataset id |
| measured | a result on a multilingual benchmark | `v_eval_pick` through `seeds/bench_languages.csv` | `source` = benchmark, `ref` = benchmark name, `value` = best score in percent, `eval_id` = the picked result |

Code system: ISO 639-1 where one exists, else ISO 639-3. Macro-language and script variants are folded in by the aliases of
`seeds/languages.csv` (`zho_Hans`, `cmn`, `zh-TW` -> `zh`; `arb` -> `ar`; `iw` -> `he`). `mul` = "multilingual, not listed" (with `n` when
a count is stated). `code` and programming languages are dropped. A 3-letter code with no row in the seed is kept as it is (the long
FineWeb-2 lists) and gets its name from `Intl.DisplayNames` in the UI.

Seeds (the only place human decisions live): `languages.csv` (code, name, iso3, family, script, aliases), `dataset_languages.csv` (per-dataset
override of the parser: `code[:share]` or `mul[=n]`, separated by `|`), `bench_languages.csv` (benchmark -> language; mode `fixed` gives one
language set, `subset` reads the language from the result's subset name; `mul` benchmarks without a breakdown count as multilingual only).

Run: `python3 -I py/import_languages.py registry.db [--report]` (after dataset fixes and `v_eval_pick`; `build.sh` and `scripts/update.sh` do it).
Offline and idempotent: it deletes and rebuilds `languages`, `model_languages`, `dataset_languages`, `benchmark_languages` in one transaction.
`--report` lists the tokens it could not read: fix them with an alias or a `dataset_languages.csv` row.

Mismatch markers in the UI (`web/js/views/langs.js`): measured but not claimed (only when the maker lists languages), claimed but in no
known training dataset (softened by the count of datasets without language information).
API: `/api/catalog` models carry `lang` ({c, t, m, dt, du}); datasets carry `langs`; `/api/languages` is per language.
