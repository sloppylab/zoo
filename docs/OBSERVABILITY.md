# Pipeline observability

Local, stdlib only, no Grafana. Store: `data/obs.db` (SQLite, gitignored, separate from `registry.db` so `build.sh` does not erase history).
Code: `py/obs.py` (store, API, CLI), `py/obs_api.py` (JSON for the page), page `#/pipeline` (`web/js/views/pipeline.js`, sub-tab of Papers).

## Recorded
| Table | What |
|---|---|
| `runs` | one row per step execution: batch, step (fetch parse label resolve embed eval import other), item (arXiv id), version, params json (incl. `cmd` = re-run command), host, pid, started, heartbeat, ended, status (running ok error killed), error, log |
| `metrics` | (run, key, value): parse chunks/bib/tables/other_share; label and resolve stats (aligned_pct, quote_ok_pct, claims_kept_pct, judged, new_ideas, ...) |
| `llm_calls` | ts, model, tokens in/out, usd (OpenCode Go list price 0.15 / 0.60 USD per 1M tokens), ok |
| `evals` | ts, suite (search-gold, linking-gold), method, metric, value, git sha |

A run is `running` while its heartbeat (every 30 s) is fresh. Running + heartbeat older than 3 minutes + pid gone becomes `killed`
(done by `obs.py status`, `reap`, and every `/api/obs` call). Caps: 5 h rolling 12 USD, 7 days 30 USD (`OBS_CAP_5H`, `OBS_CAP_WEEK`).

## Instrument a new step
```python
sys.path.insert(0, "py"); import obs
with obs.run("embed", item=ax, version="e5s", params={"cmd": "python3 scripts/x.py " + ax}) as r:   # error/ctrl-C recorded automatically
    obs.check_budget(est_usd)                    # raises BudgetExceeded before a call that would cross a cap
    obs.llm("deepseek-v4.1-flash", tin, tout)    # after each LLM call; attaches to the run
    r.metric("chunks", n)
obs.eval_record("search-gold", "hybrid", "recall@10", 0.71)   # any eval script
```
Shell batch: `python3 py/obs.py run --step fetch --batch top100 -- ./fetch.sh` (one run per command; exit code and signal recorded).
Put the log path in `OBS_LOG` to get a log tail on the page.

## CLI
- `python3 py/obs.py status`: running, failed, spend vs caps, last evals.
- `python3 py/obs.py backfill`: import history from `library/*/status.json` (fetch, parse), `extract/paragraphs.v3.json` (resolve, per-call usage), `logs/v3-label-*.log`, `v3-resolve-*.log` and `registry.db` extractions. Idempotent (keyed rows are replaced). Spend timestamps of imported calls are file mtimes.
- `python3 py/obs.py reap`: mark dead runs killed.
- Tests: `python3 -I tests/py/test_obs.py`.

## Page
Live runs (heartbeat age), unresolved failures (error, log tail, re-run command; click a row), spend gauges and charts, funnel
(each number links to `#/papers?have=...`), quality dots per paper (click to `#/paper/<id>`, listed worst to `#/read/<id>`), eval scores, recent runs.

Storage sits behind `obs.Store` (one class; portable SQL with `?` placeholders), so a Postgres store can replace it later without touching callers.
