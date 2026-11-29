"""Run a SQL file (SQLite-flavoured seeds like sql/seed_*.sql are translated by pgdb) in the build schema: python run_sql.py file.sql [file2.sql ...]
Schema from env ZOO_SCHEMA (build.sh sets build_<ts>), default live."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb
db = pgdb.connect()
a = sys.argv[1:]
if a and a[0] == "-c": db.executescript(a[1]); db.commit()
else:
    for f in a: db.executescript(open(f, encoding="utf-8").read()); db.commit(); print("ran", f)
