#!/usr/bin/env python3
"""Import proxy captures into runs.db (idempotent). usage: python3 -I runs/import_runs.py runs.db runs/raw [run_id ...]
Verifies raw file sha256 before import. Fills eval_requests, then aggregates token/latency columns onto eval_samples
(score/answer columns come from the inspect-log importer, added after the pilot). Cost: optional list prices via
--prices registry.db (api_prices lookup by requested_model is done in a later step; cost_usd_list stays NULL until then)."""
import gzip, hashlib, json, os, sqlite3, sys

COLS = ["run_id","sample_id","epoch","turn","attempt","role","t_sent_ns","t_first_byte_ns","t_first_token_ns","t_done_ns","ttft_ms","decode_ms","out_tok_per_s",
        "itl_p50_ms","itl_p99_ms","n_chunks","http_status","finish_reason","error_type","tokens_in","tokens_cached","tokens_cache_write","tokens_out","tokens_reasoning",
        "served_model","request_id","cost_usd_reported","cost_usd_list","price_window","context_tokens","headers","tokens_cache_miss","cache_write_5m","cache_write_1h","service_tier","inference_geo","speed","message_id","stop_details","usage_json","meta_json","params_json","ratelimit_remaining_req","ratelimit_remaining_tok","ratelimit_reset","raw_request_path","raw_request_sha256","raw_response_path","raw_response_sha256"]

def price_fn(reg, db):
    """list-price cost per request from registry api_prices (first-party offering of the run's model); None if unknown."""
    if not os.path.isfile(reg): return lambda *a: (None, None, None)
    r = sqlite3.connect(reg); cache = {}
    def offering(slug, route):
        k = (slug, route)
        if k not in cache:
            row = r.execute("""select o.id from api_offerings o join models m on m.id=o.model_id where m.slug=? and o.is_first_party=1
                               order by o.as_of desc limit 1""", (slug,)).fetchone()
            cache[k] = row[0] if row else None
        return cache[k]
    def price(slug, route, tin, cached, cwrite, tout, hour_utc):
        oid = offering(slug, route)
        if oid is None: return None, None, None
        ctx = (tin or 0) + (cached or 0) + (cwrite or 0)
        def usd(kind, window):
            row = r.execute("""select usd_per_mtok from api_prices where offering_id=? and token_kind=? and time_window=? and context_min<=? and (context_max is null or context_max>=?)
                               order by context_min desc limit 1""", (oid, kind, window, ctx, ctx)).fetchone()
            return row[0] if row else None
        w = "any"
        if usd("input", "any") is None:                       # time-of-day pricing (DeepSeek): ASSUMED peak = Mon-Fri 01-04 and 06-10 UTC (rawa flash-solver.sh / opencode docs); verify against platform.deepseek.com
            w = "peak" if hour_utc is not None and hour_utc[1] < 5 and (1 <= hour_utc[0] < 4 or 6 <= hour_utc[0] < 10) else "off_peak"
        pin, pout = usd("input", w), usd("output", w)
        if pin is None or pout is None: return None, None, ctx
        pc = usd("cached_input", w); pcw = usd("cache_write", w)
        base = tin if route == "anthropic" else max((tin or 0) - (cached or 0), 0)   # Anthropic input excludes cache reads; OpenAI-style includes them
        cost = ((base or 0) * pin + (cached or 0) * (pc if pc is not None else pin) + (cwrite or 0) * (pcw if pcw is not None else pin) + (tout or 0) * pout) / 1e6
        return cost, w, ctx
    return price

def main(dbp, root, only):
    db = sqlite3.connect(dbp); n = 0
    price = price_fn(os.environ.get("REGISTRY_DB", os.path.join(os.path.dirname(os.path.abspath(dbp)), "registry.db")), db)
    for run in sorted(os.listdir(root)):
        f = os.path.join(root, run, "requests.jsonl")
        if not os.path.isfile(f) or (only and run not in only): continue
        db.execute("DELETE FROM eval_requests WHERE run_id=?", (run,))      # re-import replaces
        for line in open(f):
            r = json.loads(line)
            for p, s in (("raw_request_path", "raw_request_sha256"), ("raw_response_path", "raw_response_sha256")):
                if hashlib.sha256(gzip.decompress(open(r[p], "rb").read())).hexdigest() != r[s]: raise SystemExit(f"sha mismatch {r[p]}")
            for k in ("headers","stop_details","usage_json","meta_json","params_json"): r[k] = json.dumps(r.get(k)) if r.get(k) is not None else None
            slug = (db.execute("select model_slug from eval_runs where id=?", (run,)).fetchone() or [None])[0]
            r["cost_usd_list"], r["price_window"], r["context_tokens"] = price(slug, r.get("route"), r.get("tokens_in"), r.get("tokens_cached"), r.get("tokens_cache_write"), r.get("tokens_out"), (lambda t: (t.tm_hour, t.tm_wday))(__import__('time').gmtime(r["t_sent_wall_ns"] / 1e9)))
            db.execute(f"INSERT INTO eval_requests({','.join(COLS)}) VALUES ({','.join('?'*len(COLS))})", [r.get(c) for c in COLS]); n += 1
        # run-level parameters from the first request (what we actually sent / what was served)
        pj = db.execute("select params_json, served_model, meta_json from eval_requests where run_id=? order by id limit 1", (run,)).fetchone()
        if pj and pj[0]:
            pr = json.loads(pj[0]); mj = json.loads(pj[2] or "{}")
            db.execute("""UPDATE eval_runs SET temperature=coalesce(temperature,?), top_p=coalesce(top_p,?), max_tokens=coalesce(max_tokens,?), thinking_mode=coalesce(thinking_mode,?),
                          reasoning_effort=coalesce(reasoning_effort,?), served_model=coalesce(served_model,?), system_fingerprint=coalesce(system_fingerprint,?) WHERE id=?""",
                       (pr.get("temperature"), pr.get("top_p"), pr.get("max_tokens") or pr.get("max_completion_tokens"), json.dumps(pr.get("thinking")) if pr.get("thinking") is not None else None,
                        (pr.get("output_config") or {}).get("effort") or pr.get("reasoning_effort"), pj[1], mj.get("system_fingerprint"), run))
        db.execute("UPDATE eval_samples SET cost_usd_list=(SELECT sum(cost_usd_list) FROM eval_requests q WHERE q.run_id=eval_samples.run_id AND q.sample_id=eval_samples.sample_id AND coalesce(q.epoch,0)=eval_samples.epoch AND q.role='solver') WHERE run_id=?", (run,))
        # aggregate solver requests per sample/epoch (do not touch score columns)
        db.execute("""INSERT INTO eval_samples(run_id,sample_id,epoch,n_requests,n_retries,tokens_in,tokens_cached,tokens_cache_write,tokens_out,tokens_reasoning,wall_ms,finish_reason,truncated,errored)
          SELECT run_id,sample_id,coalesce(epoch,0),count(*),sum(coalesce(attempt,0)>0),sum(tokens_in),sum(tokens_cached),sum(tokens_cache_write),sum(tokens_out),sum(tokens_reasoning),
                 (max(t_done_ns)-min(t_sent_ns))/1000000, max(finish_reason),
                 max(finish_reason IN ('length','max_tokens')), max(http_status<>200 OR error_type IS NOT NULL)
          FROM eval_requests WHERE run_id=? AND role='solver' AND sample_id IS NOT NULL GROUP BY run_id,sample_id,coalesce(epoch,0)
          ON CONFLICT(run_id,sample_id,epoch) DO UPDATE SET n_requests=excluded.n_requests,n_retries=excluded.n_retries,tokens_in=excluded.tokens_in,tokens_cached=excluded.tokens_cached,
            tokens_cache_write=excluded.tokens_cache_write,tokens_out=excluded.tokens_out,tokens_reasoning=excluded.tokens_reasoning,wall_ms=excluded.wall_ms,
            finish_reason=excluded.finish_reason,truncated=excluded.truncated,errored=excluded.errored""", (run,))
    db.commit(); print("requests imported:", n)
if __name__ == "__main__": main(sys.argv[1], sys.argv[2], set(sys.argv[3:]))
