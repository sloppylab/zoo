"""Load secrets/env into os.environ (existing env vars win). Values are never printed."""
import os
def load(path=None):
    path = path or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "secrets", "env")
    if not os.path.isfile(path): return
    for line in open(path):
        line = line.strip()
        if line and not line.startswith("#") and "=" in line:
            k, v = line.split("=", 1)
            if v.strip(): os.environ.setdefault(k.strip(), v.strip())
