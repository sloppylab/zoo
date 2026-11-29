"""Static SQL gate: extract every SQL string literal from the Python sources, translate it like py/pgdb.py does and PREPARE it on
Postgres (parse + type check, nothing runs). usage: .venv/bin/python -I scripts/pg_sqlcheck.py [files...]  (default: py scripts scripts/pilot)"""
import ast, glob, os, re, sys
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb
db = pgdb.connect(autocommit=True, readonly=True); db.raw.prepare_threshold = None
db.raw.execute('SET search_path = "%s", obs, public' % db.schema)   # py/obs*.py use the obs schema
DYN = "__dyn__"   # stands for every f-string {expr}; an error that mentions it is an artifact (unverifiable), not a bug
files = sys.argv[1:] or sorted(glob.glob(f"{ZOO}/py/*.py") + glob.glob(f"{ZOO}/scripts/*.py") + glob.glob(f"{ZOO}/scripts/pilot/*.py"))
SQL = re.compile(r"^\s*(select|insert|update|delete|with|replace)\b", re.I)
bad = n = dyn = 0
for f in files:
    if f.endswith(("pgdb.py", "pg_sqlcheck.py", "gen_pg_schema.py")): continue
    tree = ast.parse(open(f).read())
    inner = {id(v) for n_ in ast.walk(tree) if isinstance(n_, ast.JoinedStr) for v in n_.values}
    # operands of "a" + x / "a" % x are SQL fragments built at runtime: not checkable on their own
    inner |= {id(v) for n_ in ast.walk(tree) if isinstance(n_, ast.BinOp) and isinstance(n_.op, (ast.Add, ast.Mod)) for v in (n_.left, n_.right)}
    for node in ast.walk(tree):
        if id(node) in inner: continue
        if isinstance(node, ast.JoinedStr):
            s = "".join(v.value if isinstance(v, ast.Constant) else DYN for v in node.values)
        elif isinstance(node, ast.Constant) and isinstance(node.value, str): s = node.value
        else: continue
        if not SQL.match(s) or len(s) < 20 or " " not in s.strip(): continue
        if not re.search(r"(?i)\b(from|into|set|values)\b", s): continue
        if re.search(r"(?i)\bsqlite_master\b", s): continue   # the shim answers these itself (pgdb.py)
        s = s.replace('%s', '?').replace('%d', '1')   # python-format templates
        try: t = db._tr(s, has_params=True)
        except Exception as e: print(f"{os.path.relpath(f, ZOO)}:{node.lineno} TRANSLATE {e}"); bad += 1; continue
        i = [0]
        def num(m): i[0] += 1; return f"${i[0]}"
        t = re.sub(r"%s", num, t).replace("%%", "%")
        n += 1
        try: db.raw.execute(f"PREPARE q{n} AS " + t)
        except Exception as e:
            if DYN in str(e) or DYN in t and re.search(r"syntax error at (end of input|or near)", str(e)) and isinstance(node, ast.JoinedStr): dyn += 1; continue
            bad += 1; print(f"{os.path.relpath(f, ZOO)}:{node.lineno} {str(e).splitlines()[0]}  <<{' '.join(s.split())[:110]}>>")
print(f"{n} statements, {bad} failing, {dyn} dynamic (f-string parts unverifiable)")
