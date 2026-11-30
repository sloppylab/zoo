"""Query expansion for paper search: one cheap LLM call per query (Claude Haiku via the `claude -p` CLI (OpenCode Go limit is exhausted)) rewrites a short query into
2-3 descriptive variants (abstract-like sentences) plus title keyword phrases / synonyms. Cached by query in data/search_index/expand.jsonl, so every
query costs once. No key or any error -> None (search then runs without expansion). Pure stdlib (serve.py's python can call it)."""
import os, json, uuid, time, subprocess, threading
HERE = os.path.dirname(os.path.abspath(__file__)); ZOO = os.path.dirname(HERE)
CACHE = os.path.join(ZOO, "data/search_index/expand.jsonl"); MODEL = "deepseek-v4.1-flash"; PRICE_IN, PRICE_OUT = 0.15, 0.60
SESSION = str(uuid.uuid4()); _L = threading.Lock(); _C = None; SPENT = {"in": 0, "out": 0, "calls": 0}
SYS = """You help search a database of ~1M arXiv papers (title + abstract, mostly machine learning). The user types a short or vague query. Reply with JSON only:
{"descriptions": [2-3 different one-sentence descriptions, each written like the first sentence of a relevant paper's abstract, using the vocabulary papers would use],
 "phrases": [4-8 short phrases (1-4 words) that would literally appear in titles of relevant papers: synonyms, standard technical terms, abbreviations, singular and plural forms]}
Do not invent paper names. Keep the original query's sense; if it is ambiguous prefer the machine learning / AI reading."""


def _env():
    """Subscription login only: never pass an API key or alternative endpoint to the CLI (it would bill the paid API)."""
    return {k: v for k, v in os.environ.items() if k not in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL")}


def _cache():
    global _C
    if _C is None:
        _C = {}
        if os.path.exists(CACHE):
            for l in open(CACHE):
                try: d = json.loads(l); _C[d["q"]] = d["x"]
                except Exception: pass
    return _C


def expand(q, live=True):
    """-> {"descriptions": [...], "phrases": [...]} or None."""
    q = " ".join((q or "").split()); c = _cache()
    if q in c: return c[q]
    if not live: return None
    try:
        t0 = time.time()
        r = subprocess.run(["claude", "-p", "--model", "haiku", "--output-format", "json", SYS + "\n\nQuery: " + q], capture_output=True, text=True, timeout=60, cwd="/tmp", env=_env())
        j = json.loads(r.stdout); t = j.get("result") or ""
        x = json.loads(t[t.find("{"): t.rfind("}") + 1])
        x = {"descriptions": [str(s) for s in x.get("descriptions", [])][:3], "phrases": [str(s) for s in x.get("phrases", [])][:8]}
        with _L:
            SPENT["calls"] += 1; SPENT["secs"] = SPENT.get("secs", 0) + time.time() - t0; c[q] = x
            os.makedirs(os.path.dirname(CACHE), exist_ok=True); open(CACHE, "a").write(json.dumps({"q": q, "x": x, "secs": round(time.time() - t0, 2)}) + "\n")
        return x
    except Exception:
        return None


