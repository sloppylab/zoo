"""Client of py/search_worker.py for serve.py (stdlib only). One long-lived worker in mop's venv python; started on first use, restarted
once if it died; any failure -> raises, and papers_api.rank then falls back to word search. Absent index or venv: sem() returns []."""
import glob, json, os, subprocess, threading

HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
PY = os.environ.get("ZOO_SEARCH_PY") or os.path.expanduser("~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python")
_lock = threading.Lock(); _p = None


def _start():
    global _p
    _p = subprocess.Popen([PY, os.path.join(HERE, "search_worker.py")], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    if "ready" not in json.loads(_p.stdout.readline()): raise RuntimeError("search worker did not start")


def sem(q, k=100, desc=None):
    """[(paper_id, score)] by meaning; [] when there is no index or no venv."""
    global _p
    if not os.path.exists(PY) or not glob.glob(os.path.join(ROOT, "data/search_index/**/vec.*.npy"), recursive=True): return []
    with _lock:
        for attempt in (0, 1):
            try:
                if _p is None or _p.poll() is not None: _start()
                _p.stdin.write(json.dumps({"q": q, "k": k, "desc": desc}) + "\n"); _p.stdin.flush()
                r = json.loads(_p.stdout.readline())
                if "hits" not in r: raise RuntimeError(r.get("error", "worker error"))
                return [tuple(h) for h in r["hits"]]
            except Exception:
                try: _p.kill()
                except Exception: pass
                _p = None
                if attempt: raise
