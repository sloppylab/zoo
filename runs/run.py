#!/usr/bin/env python3
"""Run one (model x benchmark x effort) through inspect-ai behind the logging proxy and register it in runs.db.
Use the venv:  runs/.venv/bin/python runs/run.py --id 20261127-haiku55-gpqa-max --slug claude-haiku-5-5 \
    --task gpqa_diamond --provider anthropic --model claude-haiku-5-5 --effort max --epochs 3 --max-tokens 64000 [--limit 3]
Keys only from env (ANTHROPIC_API_KEY / DEEPSEEK_API_KEY), never printed. The proxy must be running (python3 runs/proxy.py).
Provider-specific effort fields are passed with --gen key=value (repeatable) and recorded verbatim in eval_runs.notes."""
import argparse, hashlib, json, os, sqlite3, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import envload; envload.load()

ap = argparse.ArgumentParser()
ap.add_argument("--id", required=True); ap.add_argument("--slug", required=True)
ap.add_argument("--task", required=True, help="inspect_evals task name, e.g. gpqa_diamond, aime2026, hle")
ap.add_argument("--provider", required=True, choices=["anthropic", "deepseek", "openai-api"]); ap.add_argument("--model", required=True)
ap.add_argument("--effort"); ap.add_argument("--epochs", type=int, default=1); ap.add_argument("--max-tokens", type=int, default=32000)
ap.add_argument("--concurrency", type=int, default=8); ap.add_argument("--limit", type=int); ap.add_argument("--set", help="question_sets name to restrict to")
ap.add_argument("--gen", action="append", default=[]); ap.add_argument("--judge", help="provider/model for graded tasks (HLE)")
ap.add_argument("--proxy", default="http://127.0.0.1:8787"); ap.add_argument("--db", default="runs.db"); ap.add_argument("--logdir", default="runs/logs")
ap.add_argument("--plan", default="payg"); ap.add_argument("--dry", action="store_true")
a = ap.parse_args()

ROUTE = {"anthropic": "anthropic", "deepseek": "deepseek", "openai-api": "deepseek"}
base = {"anthropic": f"{a.proxy}/r/{a.id}/anthropic", "deepseek": f"{a.proxy}/r/{a.id}/deepseek", "openai-api": f"{a.proxy}/r/{a.id}/deepseek/v1"}[a.provider]
spec = f"{a.provider}/{a.model}" if a.provider != "openai-api" else f"openai-api/deepseek/{a.model}"
cmd = [os.path.join(os.path.dirname(sys.executable), "inspect"), "eval", f"inspect_evals/{a.task}", "--model", spec, "--model-base-url", base,
       "--epochs", str(a.epochs), "--max-tokens", str(a.max_tokens), "--max-connections", str(a.concurrency), "--log-dir", a.logdir,
       "--log-format", "eval", "--no-score-display", "--display", "plain"]
if a.effort: cmd += ["--reasoning-effort", a.effort]
if a.limit: cmd += ["--limit", str(a.limit)]
for g in a.gen: k, v = g.split("=", 1); cmd += [f"--{k.replace('_','-')}", v]
if a.set:
    ids = [r[0] for r in sqlite3.connect(a.db).execute("select sample_id from question_sets where name=? order by position", (a.set,))]
    if not ids: sys.exit(f"question set {a.set} empty/unknown")
    cmd += ["--sample-id", ",".join(ids)]
if a.judge: cmd += ["--model-role", f"grader={a.judge}"]
need = {"anthropic": "ANTHROPIC_API_KEY", "deepseek": "DEEPSEEK_API_KEY", "openai-api": "DEEPSEEK_API_KEY"}[a.provider]
env = dict(os.environ)
if need not in env and not a.dry: sys.exit(f"{need} not set in environment")
if a.provider == "openai-api": env["OPENAI_API_API_KEY"] = env.get(need, "")
print("COMMAND:", " ".join(cmd)); 
if a.dry: sys.exit(0)

import importlib.metadata as md
lock = hashlib.sha256(open("runs/requirements.lock", "rb").read()).hexdigest()
sha = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip() or None
db = sqlite3.connect(a.db)
db.execute("""INSERT OR REPLACE INTO eval_runs(id,model_slug,benchmark,provider,endpoint,requested_model,reasoning_effort,max_tokens,n_epochs,concurrency,harness,harness_version,
  requirements_sha256,runner_git_sha,plan,host,started_at,status,notes,subset_spec) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
  (a.id, a.slug, a.task, a.provider, base, a.model, a.effort, a.max_tokens, a.epochs, a.concurrency, "inspect_evals", md.version("inspect_evals"), lock, sha, a.plan,
   os.uname().nodename, time.strftime("%Y-%m-%dT%H:%M:%S"), "running", "gen=" + ",".join(a.gen), a.set))
db.commit()
rc = subprocess.run(cmd, env=env).returncode
db.execute("UPDATE eval_runs SET status=?, ended_at=? WHERE id=?", ("done" if rc == 0 else "aborted", time.strftime("%Y-%m-%dT%H:%M:%S"), a.id)); db.commit()
print("inspect exit", rc, "-> next: python3 -I runs/import_runs.py runs.db runs/raw", a.id, "&& runs/.venv/bin/python runs/import_scores.py runs.db", a.id)
