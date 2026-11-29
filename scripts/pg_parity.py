"""Parity gate: call every /api/* endpoint of the SQLite-backed server (A) and the Postgres-backed server (B) and compare the JSON.
usage: python3 -I scripts/pg_parity.py http://127.0.0.1:8768 http://127.0.0.1:8767   (A = old tree on registry.db, B = current py/serve.py)
Floats compare to 1e-6 relative; JSON-in-strings is parsed; a list whose only difference is order is reported as ORDER."""
import json, sys, urllib.request, urllib.parse
A, B = sys.argv[1].rstrip("/"), sys.argv[2].rstrip("/")


def get(base, path):
    try:
        with urllib.request.urlopen(base + path, timeout=300) as r: raw = r.read(); ct = r.headers.get("content-type", "")
        return r.status, (json.loads(raw) if "json" in ct else len(raw))
    except urllib.error.HTTPError as e: return e.code, e.read()[:200].decode("utf8", "replace")
    except Exception as e: return -1, str(e)[:200]


def norm(x):
    if isinstance(x, str) and x[:1] in "[{":
        try: return norm(json.loads(x))
        except Exception: return x
    if isinstance(x, dict): return {k: norm(v) for k, v in x.items()}
    if isinstance(x, list): return [norm(v) for v in x]
    return x


def diff(a, b, path="$"):
    if isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool) and not isinstance(b, bool):
        return None if abs(a - b) <= 1e-6 * max(1, abs(a), abs(b)) else f"{path}: {a!r} != {b!r}"
    if type(a) != type(b): return f"{path}: type {type(a).__name__} {str(a)[:40]!r} vs {type(b).__name__} {str(b)[:40]!r}"
    if isinstance(a, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b: return f"{path}.{k}: missing in {'A' if k not in a else 'B'}"
            d = diff(a[k], b[k], f"{path}.{k}")
            if d: return d
        return None
    if isinstance(a, list):
        if len(a) != len(b): return f"{path}: length {len(a)} vs {len(b)}"
        for i, (x, y) in enumerate(zip(a, b)):
            d = diff(x, y, f"{path}[{i}]")
            if d: return d
        return None
    return None if a == b else f"{path}: {str(a)[:60]!r} != {str(b)[:60]!r}"


def canon(x):
    if isinstance(x, dict): return {k: canon(v) for k, v in x.items()}
    if isinstance(x, list): return sorted((canon(v) for v in x), key=lambda v: json.dumps(v, sort_keys=True, default=str))
    return x


def order_only(a, b):
    return not diff(canon(a), canon(b))


def _old_order_only(a, b):
    try: return sorted(json.dumps(x, sort_keys=True) for x in a) == sorted(json.dumps(x, sort_keys=True) for x in b)
    except Exception: return False


def paths():
    s, cat = get(A, "/api/catalog"); ms = [m["slug"] for m in (cat if isinstance(cat, list) else cat.get("models", []))][:400] if s == 200 else []
    two = ms[:2] if len(ms) > 1 else ["deepseek-v4.1-flash", "qwen3.8-27b"]
    ds = get(A, "/api/datasets")[1]; dids = [str(d["id"]) for d in (ds if isinstance(ds, list) else ds.get("datasets", []))[:3]] if isinstance(ds, (list, dict)) else ["1"]
    p = ["/api/catalog", "/api/datasets", "/api/external", "/api/hardware", "/api/spec-fields", "/api/concepts", "/api/languages", "/api/divergence",
         "/api/paper-library", "/api/obs", "/api/idea-queue", "/api/papers?k=&w=24&sort=now&n=100", "/api/papers?k=&w=12&sort=cites&n=50", "/api/papers?k=tech_report&w=24&sort=now&n=50",
         "/api/paper-search?q=mixture+of+experts&mode=word", "/api/paper-search?q=attention+is+all+you+need", "/api/paper-search?q=2401.04088", "/api/paper-search?q=%22scaling+laws%22",
         "/api/ideas?n=50", "/api/ideas?q=attention&n=30", "/api/ideas?status=accepted&sort=papers&n=30",
         "/api/specs?model=" + two[0], "/api/spec-coverage", "/api/compare?a=%s&b=%s" % tuple(two), "/api/report/bench", "/api/report/data", "/api/report/data-setups", "/api/report/data-gaps",
         "/api/dataset-compare?ids=" + ",".join(dids), "/api/fit?models=%s&gpu=H100" % two[0]]
    s, pp = get(A, "/api/papers?k=&w=24&sort=now&n=5")
    if s == 200 and isinstance(pp, dict):
        for r in (pp.get("papers") or pp.get("rows") or [])[:4]:
            ax = r.get("ax") or r.get("arxiv_id") or (r[1] if isinstance(r, list) else None)
            if ax: p += ["/api/paper?id=" + str(ax), "/api/paper-ideas?id=" + str(ax), "/api/paper-labels?id=" + str(ax)]
    s, ii = get(A, "/api/ideas?n=3")
    if s == 200 and isinstance(ii, dict):
        for o in ii.get("ideas", [])[:3]: p.append("/api/idea?slug=" + urllib.parse.quote(o["slug"]))
    s, rr = get(A, "/api/obs")
    if s == 200 and isinstance(rr, dict):
        for o in (rr.get("recent") or [])[:3]: p.append("/api/obs/run?id=%s" % o["id"])
    return p


bad = 0
for path in paths():
    sa, a = get(A, path); sb, b = get(B, path)
    if sa != sb: print(f"DIFF   {path}: status {sa} vs {sb} {str(b)[:100] if sb != 200 else ''}"); bad += 1; continue
    if sa != 200: print(f"same   {path}: both {sa}"); continue
    if isinstance(a, int): print(f"ok     {path}: bytes {a} vs {b}" if a == b else f"DIFF   {path}: bytes {a} vs {b}"); bad += a != b; continue
    d = diff(norm(a), norm(b))
    if not d: print(f"ok     {path}"); continue
    if order_only(norm(a), norm(b)): print(f"ORDER  {path}"); continue
    print(f"DIFF   {path}: {d}"); bad += 1
print("failing:", bad)
