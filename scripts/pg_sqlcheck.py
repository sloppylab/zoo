"""Static SQL gate: extract every SQL string literal from the Python sources, translate it like py/pgdb.py does and PREPARE it on
Postgres (parse + type check, nothing runs). usage: .venv/bin/python -I scripts/pg_sqlcheck.py [files...]  (default: py scripts scripts/pilot)"""
import ast, glob, os, re, sys
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb
db = pgdb.connect(autocommit=True, readonly=True); db.raw.prepare_threshold = None
files = sys.argv[1:] or sorted(glob.glob(f"{ZOO}/py/*.py") + glob.glob(f"{ZOO}/scripts/*.py") + glob.glob(f"{ZOO}/scripts/pilot/*.py"))
SQL = re.compile(r"^\s*(select|insert|update|delete|with|replace)\b", re.I)
bad = n = 0
for f in files:
    if f.endswith(("pgdb.py", "pg_sqlcheck.py", "gen_pg_schema.py")): continue
    tree = ast.parse(open(f).read())
    inner = {id(v) for n_ in ast.walk(tree) if isinstance(n_, ast.JoinedStr) for v in n_.values}
    for node in ast.walk(tree):
        if id(node) in inner: continue
        if isinstance(node, ast.JoinedStr):
            s = "".join(v.value if isinstance(v, ast.Constant) else "x" for v in node.values)
        elif isinstance(node, ast.Constant) and isinstance(node.value, str): s = node.value
        else: continue
        if not SQL.match(s) or len(s) < 20 or " " not in s.strip(): continue
        if not re.search(r"(?i)\b(from|into|set|values)\b", s): continue
        s = s.replace('(%s)', '(?)').replace('%s', 'x').replace('%d', '1')   # python-format templates
        try: t = db._tr(s, has_params=True)
        except Exception as e: print(f"{os.path.relpath(f, ZOO)}:{node.lineno} TRANSLATE {e}"); bad += 1; continue
        i = [0]
        def num(m): i[0] += 1; return f"${i[0]}"
        t = re.sub(r"%s", num, t).replace("%%", "%")
        n += 1
        try: db.raw.execute(f"PREPARE q{n} AS " + t)
        except Exception as e:
            bad += 1; print(f"{os.path.relpath(f, ZOO)}:{node.lineno} {str(e).splitlines()[0]}  <<{' '.join(s.split())[:110]}>>")
print(f"{n} statements, {bad} failing")
