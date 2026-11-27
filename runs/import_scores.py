#!/usr/bin/env python3
"""Read an inspect .eval log and fill eval_samples (answers/scores) + eval_runs (versions, hashes); link proxy requests to samples.
usage: runs/.venv/bin/python runs/import_scores.py runs.db <run_id> [log.eval]   (default: newest runs/logs/*.eval)
Requests are matched to samples by sample-input text inside the request body; epoch = order of matching requests in time."""
import glob, gzip, hashlib, json, os, sqlite3, sys
from inspect_ai.log import read_eval_log

dbp, run = sys.argv[1], sys.argv[2]
logp = sys.argv[3] if len(sys.argv) > 3 else max(glob.glob("runs/logs/*.eval"), key=os.path.getmtime)
log = read_eval_log(logp); db = sqlite3.connect(dbp)
h = hashlib.sha256(open(logp, "rb").read()).hexdigest()
sc = (log.results.scores[0] if log.results and log.results.scores else None)
db.execute("""UPDATE eval_runs SET log_path=?,log_sha256=?,task_version=?,scorer=?,n_samples=?,served_model=coalesce(served_model,?),
   dataset_sha256=coalesce(dataset_sha256,?) WHERE id=?""",
   (logp, h, str(log.eval.task_version), sc.name if sc else None, len(log.samples or []) and len({s.id for s in log.samples}), None,
    (log.eval.dataset.sample_ids and None) or getattr(log.eval.dataset, "location", None), run))

reqs = []
for rid, path, ts in db.execute("select id, raw_request_path, t_sent_ns from eval_requests where run_id=? and role='solver' order by t_sent_ns", (run,)):
    try: reqs.append((rid, gzip.decompress(open(path, "rb").read()).decode("utf8", "replace")))
    except Exception: pass
used = set(); n = 0
for s in log.samples or []:
    inp = s.input if isinstance(s.input, str) else json.dumps([m.content if isinstance(m.content, str) else str(m.content) for m in s.input])
    needle = json.dumps(inp[:120])[1:-1]            # escaped like in the request json
    matches = [rid for rid, body in reqs if rid not in used and needle in body]
    sid, ep = str(s.id), (s.epoch or 1) - 1
    if matches:
        db.execute("UPDATE eval_requests SET sample_id=?, epoch=? WHERE id=?", (sid, ep, matches[0])); used.add(matches[0])
    score = next(iter((s.scores or {}).values()), None)
    val = score.value if score else None
    if isinstance(val, str): val = {"C": 1.0, "I": 0.0, "P": 0.5}.get(val, None)
    elif isinstance(val, dict): val = None
    u = list((s.model_usage or {}).values())
    comp = s.output.completion if s.output else None
    stop = s.output.choices[0].stop_reason if s.output and s.output.choices else None
    ref = (score.explanation if score else None)
    db.execute("""INSERT INTO eval_samples(run_id,sample_id,epoch,target,answer_raw,answer_extracted,score,correct,judge_explanation,tokens_in,tokens_out,wall_ms,working_ms,finish_reason,truncated,errored,error_text)
      VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
      ON CONFLICT(run_id,sample_id,epoch) DO UPDATE SET target=excluded.target,answer_raw=excluded.answer_raw,answer_extracted=excluded.answer_extracted,score=excluded.score,correct=excluded.correct,
        judge_explanation=excluded.judge_explanation,errored=excluded.errored,error_text=excluded.error_text,
        truncated=max(truncated, excluded.truncated), tokens_out=coalesce(eval_samples.tokens_out, excluded.tokens_out), tokens_in=coalesce(eval_samples.tokens_in, excluded.tokens_in),
        wall_ms=coalesce(eval_samples.wall_ms, excluded.wall_ms), working_ms=excluded.working_ms, finish_reason=coalesce(eval_samples.finish_reason, excluded.finish_reason)""",
      (run, sid, ep, str(s.target) if s.target is not None else None, comp, score.answer if score else None, val, None if val is None else int(val >= 0.999),
       ref, sum(x.input_tokens for x in u) or None, sum(x.output_tokens for x in u) or None,
       int((s.total_time or 0) * 1000) or None, int((s.working_time or 0) * 1000) or None, stop, int(stop in ("max_tokens", "model_length")),
       int(bool(s.error)), s.error.message if s.error else None))
    n += 1
if log.eval.model and not db.execute("select served_model from eval_runs where id=?", (run,)).fetchone()[0]:
    db.execute("update eval_runs set served_model=(select max(served_model) from eval_requests where run_id=?) where id=?", (run, run))
db.commit(); print(f"{n} samples imported from {logp}; linked {len(used)} requests")
