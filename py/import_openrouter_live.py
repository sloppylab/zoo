"""Snapshot of OpenRouter per-model metadata and per-provider live stats (throughput, latency, uptime, caching, tool support, quantization, limits).
Append-only time series: rerun to build history.  usage: python3 -I py/import_openrouter_live.py registry.db"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys, json, urllib.request, datetime, concurrent.futures as cf
UA = {"User-Agent": "Mozilla/5.0"}
def get(u):
    for i in range(4):
        try:
            return json.load(urllib.request.urlopen(urllib.request.Request(u, headers=UA), timeout=60))
        except Exception:
            if i == 3: return None
db = pgdb.connect(sys.argv[1], timeout=900); db.execute("PRAGMA journal_mode=WAL")
db.executescript("""
CREATE TABLE IF NOT EXISTS or_model_snapshots (model_id INTEGER REFERENCES models ON DELETE CASCADE, taken_at TEXT, or_id TEXT, created INTEGER, knowledge_cutoff TEXT,
  expiration_date TEXT, context_length INTEGER, max_completion INTEGER, modality TEXT, tokenizer TEXT, is_moderated INTEGER, reasoning JSON,
  supported_parameters JSON, default_parameters JSON, n_endpoints INTEGER, n_providers_up INTEGER, PRIMARY KEY (model_id, or_id, taken_at));
CREATE TABLE IF NOT EXISTS or_endpoint_snapshots (model_id INTEGER REFERENCES models ON DELETE CASCADE, taken_at TEXT, or_id TEXT, provider TEXT, tag TEXT,
  quantization TEXT, context_length INTEGER, max_completion INTEGER, max_prompt INTEGER, price_in REAL, price_out REAL, price_cache_read REAL,
  uptime_5m REAL, uptime_30m REAL, uptime_1d REAL, latency_30m REAL, throughput_30m REAL, status INTEGER, implicit_caching INTEGER,
  tools INTEGER, structured_outputs INTEGER, reasoning_effort INTEGER, supported_parameters JSON, PRIMARY KEY (model_id, or_id, provider, tag, taken_at));
""")
now = datetime.datetime.utcnow().strftime("%Y-%m-%dT%H:%MZ")
models = get("https://openrouter.ai/api/v1/models")["data"]
repos = db.execute("SELECT e.model_id, lower(e.external_id) FROM external_ids e JOIN sources s ON s.id=e.source_id WHERE s.name='hf_config'").fetchall()
by_hf = {}
for m in models:
    if m.get("hugging_face_id"): by_hf.setdefault(m["hugging_face_id"].lower(), []).append(m)
jobs = [(mid, m) for mid, repo in repos for m in by_hf.get(repo, []) if not m["id"].endswith(":batch")]
f = lambda x: float(x) * 1e6 if x not in (None, "") else None
def fetch(j):
    d = get(f"https://openrouter.ai/api/v1/models/{j[1]['id'].split(':')[0]}/endpoints"); return j, d
nm = ne = 0
with cf.ThreadPoolExecutor(8) as ex:
    for (mid, m), d in ex.map(fetch, jobs):
        eps = (d or {}).get("data", {}).get("endpoints", []) if d else []
        tp = m.get("top_provider") or {}; ar = m.get("architecture") or {}
        up = sum(1 for e in eps if (e.get("uptime_last_30m") or 0) > 90)
        db.execute("INSERT OR REPLACE INTO or_model_snapshots VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                   (mid, now, m["id"], m.get("created"), m.get("knowledge_cutoff"), m.get("expiration_date"), m.get("context_length"), tp.get("max_completion_tokens"),
                    ar.get("modality"), ar.get("tokenizer"), int(bool(tp.get("is_moderated"))), json.dumps(m.get("reasoning")),
                    json.dumps(m.get("supported_parameters")), json.dumps(m.get("default_parameters")), len(eps), up)); nm += 1
        for e in eps:
            p = e.get("pricing") or {}; sp = e.get("supported_parameters") or []
            db.execute("INSERT OR REPLACE INTO or_endpoint_snapshots VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                       (mid, now, m["id"], e.get("provider_name"), e.get("tag") or "", e.get("quantization"), e.get("context_length"), e.get("max_completion_tokens"),
                        e.get("max_prompt_tokens"), f(p.get("prompt")), f(p.get("completion")), f(p.get("input_cache_read")),
                        e.get("uptime_last_5m"), e.get("uptime_last_30m"), e.get("uptime_last_1d"), e.get("latency_last_30m"), e.get("throughput_last_30m"),
                        e.get("status"), int(bool(e.get("supports_implicit_caching"))), int("tools" in sp), int("structured_outputs" in sp or "response_format" in sp),
                        int("reasoning_effort" in sp), json.dumps(sp))); ne += 1
db.commit(); print(f"{now}: {nm} model snapshots, {ne} endpoint snapshots")
