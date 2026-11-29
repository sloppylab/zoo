"""One-off: copy data/obs.db (SQLite, opened read-only) into Postgres schema `obs` (ids kept). Idempotent: skips rows that exist.
usage: .venv/bin/python -I scripts/pg_load_obs.py [path/to/obs.db]"""
import os, sqlite3, sys
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ZOO, "py"))
import obs
src = sqlite3.connect("file:%s?mode=ro" % (sys.argv[1] if len(sys.argv) > 1 else os.path.join(ZOO, "data", "obs.db")), uri=True)
c = obs.connect()
for t in ("runs", "metrics", "llm_calls", "evals"):
    cols = [r[1] for r in src.execute(f"pragma table_info({t})")]
    rows = src.execute(f"select {','.join(cols)} from {t}").fetchall()
    c.db.executemany(f"insert into {t} ({','.join(cols)}) values ({','.join('?' * len(cols))}) on conflict do nothing", rows)
    print(t, len(rows))
for t in ("runs", "llm_calls", "evals"):
    c.execute(f"select setval(pg_get_serial_sequence('{t}','id'), coalesce((select max(id) from {t}),0)+1, false)")
c.commit()
