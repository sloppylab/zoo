"""Register latest-generation Anthropic API-only models (no weights) + OpenRouter prices. Idempotent. usage: python3 -I py/add_anthropic.py registry.db
Then rerun the benchmark importers so they resolve labels like 'Claude Opus 5.5'."""
import sqlite3, sys, json, urllib.request, datetime
db = sqlite3.connect(sys.argv[1], timeout=900)
UA = {"User-Agent": "Mozilla/5.0"}
get = lambda u: json.load(urllib.request.urlopen(urllib.request.Request(u, headers=UA), timeout=60))
MODELS = [("claude-fable-5.2", "Claude Fable 5.2", "fable"), ("claude-opus-5.5", "Claude Opus 5.5", "opus"),
          ("claude-sonnet-5.5", "Claude Sonnet 5.5", "sonnet"), ("claude-haiku-5.5", "Claude Haiku 5.5", "haiku")]
orm = {m["id"]: m for m in get("https://openrouter.ai/api/v1/models")["data"]}
src = db.execute("SELECT id FROM sources WHERE name='openrouter'").fetchone()[0]
for slug, name, tier in MODELS:
    m = orm[f"anthropic/{slug}"]
    rel = datetime.datetime.fromtimestamp(m["created"], datetime.UTC).strftime("%Y-%m-%d")
    db.execute("""INSERT INTO models(slug,name,series,status,access_type,gated,context_length,release_date,api_release_date,is_multimodal,description,extra)
                  VALUES (?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(slug) DO UPDATE SET context_length=excluded.context_length, release_date=excluded.release_date""",
               (slug, name, tier, "active", "api_only", 0, m["context_length"], rel, rel, int("image" in m["architecture"]["input_modalities"]),
                (m.get("description") or "")[:500], json.dumps({"vendor": "Anthropic", "openrouter_id": m["id"], "weights": "none (closed)"})))
    mid = db.execute("SELECT id FROM models WHERE slug=?", (slug,)).fetchone()[0]
    db.execute("DELETE FROM api_offerings WHERE model_id=?", (mid,))
    for oid in (m["id"], m["id"] + ":batch"):
        mm = orm.get(oid)
        if not mm: continue
        batch = oid.endswith(":batch")
        try: eps = get(f"https://openrouter.ai/api/v1/models/{m['id']}/endpoints")["data"]["endpoints"] if not batch else None
        except Exception: eps = None
        eps = eps or [{"provider_name": "OpenRouter batch" if batch else "OpenRouter (top provider)", "pricing": mm["pricing"], "context_length": mm["context_length"]}]
        if batch: eps = [{"provider_name": "OpenRouter batch", "pricing": mm["pricing"], "context_length": mm["context_length"]}]
        for e in eps:
            pr = e["pricing"]
            db.execute("""INSERT INTO api_offerings(model_id,provider,api_model_id,is_first_party,context_length,max_output_tokens,quantization,features,as_of,source_url)
                          VALUES (?,?,?,?,?,?,?,?,date('now'),?)""",
                       (mid, e.get("provider_name"), oid, int((e.get("provider_name") or "").lower().startswith("anthropic")), e.get("context_length"),
                        e.get("max_completion_tokens"), e.get("quantization"), json.dumps({"mode": "batch" if batch else "standard"}), f"https://openrouter.ai/{m['id']}"))
            o = db.execute("SELECT last_insert_rowid()").fetchone()[0]
            for kind, k in (("input", "prompt"), ("output", "completion"), ("cached_input", "input_cache_read")):
                if pr.get(k) not in (None, ""): db.execute("INSERT OR REPLACE INTO api_prices VALUES (?,?,?,?,?,?)", (o, kind, "any", 0, None, float(pr[k]) * 1e6))
db.commit()
for r in db.execute("SELECT m.slug,o.provider,p.token_kind,p.usd_per_mtok FROM api_offerings o JOIN models m ON m.id=o.model_id JOIN api_prices p ON p.offering_id=o.id WHERE m.slug LIKE 'claude-%' AND p.token_kind IN ('input','output') ORDER BY 1,2,3"): print(r)
