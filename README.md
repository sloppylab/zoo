<a href="https://github.com/sloppylab"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/sloppylab/.github/main/brand/logo-dark.png"><img align="right" alt="Sloppy Lab" src="https://raw.githubusercontent.com/sloppylab/.github/main/brand/logo.png" width="96"></picture></a>

# zoo

Data about every model, dataset and benchmark in the world: architecture, parameters, tensors, licenses and true-openness
(weights + data + code + license), hardware, prices, live provider stats, and benchmark results pulled from many published
sources — with the divergence between sources made visible instead of hidden.

- SQLite registry, rebuilt from scratch by importers (Hugging Face, Epoch, leaderboards, Artificial Analysis, OpenRouter, model cards…)
- every value carries its source URL
- our own models and eval runs go in as one more source, flagged as ours

## Observability

With the local server running (`py/serve.py 8766`):

| What | Link |
|---|---|
| Pipeline: live/failed runs, re-run commands, LLM spend vs caps, funnel, quality per paper, eval scores | http://127.0.0.1:8766/#/pipeline |
| Papers library funnel (indexed › downloaded › parsed › labelled) + search | http://127.0.0.1:8766/#/papers |
| Papers by stage: downloaded / parsed / labelled / linked | [f](http://127.0.0.1:8766/#/papers?have=f&sort=new) · [p](http://127.0.0.1:8766/#/papers?have=p&sort=new) · [l](http://127.0.0.1:8766/#/papers?have=l&sort=new) · [linked](http://127.0.0.1:8766/#/papers?have=linked&sort=new) |
| Ideas (ranked) / duplicate review queue | http://127.0.0.1:8766/#/ideas · http://127.0.0.1:8766/#/ideas?tab=review |
| APIs (JSON) | [/api/obs](http://127.0.0.1:8766/api/obs) · `/api/obs/run?id=<run>` · [/api/paper-library](http://127.0.0.1:8766/api/paper-library) · [/api/idea-queue](http://127.0.0.1:8766/api/idea-queue) |

Files and commands:
- `python3 -I py/obs.py status`: terminal summary (running, failed, spend vs caps, last evals); `obs.py run -- <cmd>` wraps a batch; `obs.py backfill` imports history from logs and the library.
- [docs/OBSERVABILITY.md](docs/OBSERVABILITY.md): what is recorded and how to instrument a step.
- Quality audits (model-verified random samples per stage, error rates, ranked fixes): [tests/audit/REPORT.md](tests/audit/REPORT.md); sample with `scripts/audit/sample.py`.
- Gold sets and evals: [tests/search/gold.csv](tests/search/gold.csv) + `scripts/eval_search.py`; [tests/ideas/gold_pairs.csv](tests/ideas/gold_pairs.csv) + `scripts/pilot/eval_linking.py`.
- Run store: `data/obs.db` (moving to Postgres schema `obs`); raw logs: `logs/`.

---
Part of [Sloppy Lab](https://github.com/sloppylab) · *The lab is sloppy. The data is not.* · Status: empty, work starts soon.
