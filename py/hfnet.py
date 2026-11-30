"""urlopen for huggingface.co with the HF_TOKEN from secrets/env (higher limits) and back-off on 429/5xx (Retry-After honoured)."""
import os, time, urllib.request, urllib.error
_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_TOK = os.environ.get("HF_TOKEN")
if not _TOK:
    try: _TOK = dict(l.strip().split("=", 1) for l in open(os.path.join(_ROOT, "secrets/env")) if "=" in l and not l.startswith("#")).get("HF_TOKEN")
    except OSError: _TOK = None


def urlopen(req, timeout=60, tries=6):
    if isinstance(req, str): req = urllib.request.Request(req, headers={"User-Agent": "model-registry-edu"})
    if _TOK and "huggingface.co" in req.full_url: req.add_header("Authorization", "Bearer " + _TOK)
    for i in range(tries):
        try: return urllib.request.urlopen(req, timeout=timeout)
        except urllib.error.HTTPError as e:
            if e.code not in (429, 500, 502, 503, 504) or i == tries - 1: raise
            time.sleep(min(float(e.headers.get("Retry-After") or 0) or 10 * 2 ** i, 120))
