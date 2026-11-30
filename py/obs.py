#!/usr/bin/env python3 -I
"""Pipeline observability: runs, metrics, LLM calls and eval scores of the paper/data pipeline in Postgres schema `obs` (needs psycopg: zoo/.venv).
The schema is separate from `live` on purpose: build.sh swaps that one, history must survive.

  python3 -I py/obs.py status                 terminal summary: running, failed, spend vs caps, last evals
  python3 -I py/obs.py run [--step S] [--item I] [--batch B] -- <cmd...>   one run per command (exit code, log path, heartbeat)
  python3 -I py/obs.py backfill               import history from library/, logs/, registry.db (idempotent)
  python3 -I py/obs.py reap                   mark dead runs killed

In code:  import obs
  with obs.run("label", item="2504.02605", version="v3", params={"cmd": "..."}) as r:
      obs.llm("deepseek-v4.1-flash", tokens_in, tokens_out)      # after obs.check_budget(est_usd) before the call
      r.metric("chunks", 147)
  obs.eval_record("search-gold", "bm25", "recall@10", 0.71)
Env: ZOO_OBS_SCHEMA (schema, default obs), OBS_CAP_5H (default 12), OBS_CAP_WEEK (default 30), OBS_PRICE_IN / OBS_PRICE_OUT (USD per 1M tokens, 0.15 / 0.60)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import os, sys, json, time, pgdb, socket, threading, subprocess, glob, re, signal

HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
STEPS = ("fetch", "parse", "label", "resolve", "embed", "ingest", "eval", "import", "extract", "other")
HEARTBEAT_S = 30; DEAD_AFTER_S = 180
SCHEMA = """
create table if not exists runs (id integer primary key, key text unique, batch text, step text not null, item text, version text, params text,
  host text, pid integer, started real, heartbeat real, ended real, status text not null default 'running', error text, log text);
create index if not exists runs_step_item on runs(step, item); create index if not exists runs_started on runs(started);
create table if not exists metrics (run_id integer not null references runs(id) on delete cascade, key text not null, value real, primary key (run_id, key));
create table if not exists llm_calls (id integer primary key, run_id integer references runs(id) on delete cascade, ts real not null, model text,
  tokens_in integer, tokens_out integer, usd real, ok integer default 1);
create index if not exists llm_ts on llm_calls(ts);
create table if not exists evals (id integer primary key, ts real not null, suite text not null, method text, metric text not null, value real, git text, detail text);
create index if not exists evals_suite on evals(suite, ts);
"""


class BudgetExceeded(RuntimeError):
    pass


def db_path():
    """The Postgres schema holding the obs tables (env ZOO_OBS_SCHEMA; tests use a throwaway one)."""
    return os.environ.get("ZOO_OBS_SCHEMA") or "obs"


class Store:
    """The only place that knows the database engine. Everything else uses execute(sql, args) with `?` placeholders, commit(), close(),
    and portable SQL (no pragmas, no date functions, no `insert or replace`; see upsert_metric). A Postgres store replaces this class
    (translate ? to %s, run SCHEMA with serial keys) and nothing else in obs.py / obs_api.py changes."""
    def __init__(self, path=None, shared=False):
        self.schema = schema = path or db_path()
        self.db = pgdb.connect(schema=schema, autocommit=True)
        self.db.execute(f'create schema if not exists "{schema}"'); self.db.executescript(SCHEMA)
        self.db.raw.autocommit = False; self.db.autocommit = False

    def execute(self, sql, args=()): return self.db.execute(sql, args)
    def commit(self): self.db.commit()
    def close(self): self.db.close()

    def upsert_metric(self, run_id, key, value):
        self.execute("delete from metrics where run_id=? and key=?", (run_id, key)); self.execute("insert into metrics values (?,?,?)", (run_id, key, value))


def connect(path=None, shared=False):
    return Store(path, shared)


def caps():
    return {"h5": float(os.environ.get("OBS_CAP_5H", 12)), "d7": float(os.environ.get("OBS_CAP_WEEK", 30))}


def price(tin, tout):
    return (tin or 0) * float(os.environ.get("OBS_PRICE_IN", 0.15)) / 1e6 + (tout or 0) * float(os.environ.get("OBS_PRICE_OUT", 0.60)) / 1e6


def pid_alive(pid):
    if not pid: return False
    try: os.kill(pid, 0); return True
    except ProcessLookupError: return False
    except PermissionError: return True
    except OSError: return False


def reap(c=None, now=None):
    """running + heartbeat older than DEAD_AFTER_S + pid gone (same host) -> killed. Returns the ids reaped."""
    c = c or connect(); now = now or time.time(); out = []; me = socket.gethostname()
    for rid, host, pid, hb in c.execute("select id, host, pid, heartbeat from runs where status='running'").fetchall():
        if (hb or 0) < now - DEAD_AFTER_S and (host != me or not pid_alive(pid)):
            c.execute("update runs set status='killed', ended=?, error=coalesce(error,'process vanished without finishing (no heartbeat for >3 min)') where id=?", (hb or now, rid)); out.append(rid)
    c.commit(); return out


CURRENT = None   # the innermost active Run of this process (obs.llm attaches calls to it)


class Run:
    def __init__(self, step, item=None, batch=None, version=None, params=None, log=None, path=None, key=None, heartbeat=True):
        self.c = connect(path, shared=True); self.lock = threading.RLock(); self.path = path; self.step = step; self.prev = None; self._stop = threading.Event(); self._beat = heartbeat
        now = time.time()
        p = dict(params or {}); p.setdefault("cwd", os.getcwd()); p.setdefault("argv", sys.argv)
        cur = self.c.execute("insert into runs(key,batch,step,item,version,params,host,pid,started,heartbeat,status,log) values(?,?,?,?,?,?,?,?,?,?,'running',?)",
                             (key, batch or os.environ.get("OBS_BATCH"), step, item, version, json.dumps(p), socket.gethostname(), os.getpid(), now, now, log or os.environ.get("OBS_LOG")))
        self.c.commit(); self.id = cur.lastrowid
        global CURRENT; self.prev, CURRENT = CURRENT, self
        if self._beat: threading.Thread(target=self._loop, daemon=True).start()

    def _loop(self):
        c = connect(self.path)
        while not self._stop.wait(HEARTBEAT_S):
            try: c.execute("update runs set heartbeat=? where id=? and status='running'", (time.time(), self.id)); c.commit()
            except Exception: pass

    def metric(self, key, value):
        with self.lock: self._metric(key, value)

    def _metric(self, key, value):
        self.c.upsert_metric(self.id, key, None if value is None else float(value)); self.c.commit()

    def metrics(self, d):
        for k, v in d.items():
            if isinstance(v, (int, float)) and not isinstance(v, bool): self.metric(k, v)

    def finish_at_exit(self):
        """For scripts: end the run as ok on normal exit, as error (with the uncaught exception text) otherwise."""
        import atexit
        prev = sys.excepthook
        def hook(et, ev, tb): self._exc = "%s: %s" % (et.__name__, ev); prev(et, ev, tb)
        sys.excepthook = hook
        atexit.register(lambda: self.end("error", getattr(self, "_exc", None) or "exited before finishing") if self._unfinished() else None)

    def _unfinished(self):
        return self.c.execute("select status from runs where id=?", (self.id,)).fetchone()[0] == "running"

    def llm(self, model, tin, tout, ok=True, usd=None, ts=None):
        usd = price(tin, tout) if usd is None else usd
        with self.lock:
            self.c.execute("insert into llm_calls(run_id,ts,model,tokens_in,tokens_out,usd,ok) values (?,?,?,?,?,?,?)",
                           (self.id, ts or time.time(), model, tin, tout, usd, 1 if ok else 0)); self.c.commit()
        return usd

    def end(self, status="ok", error=None):
        self._stop.set(); self.lock.acquire()
        self.c.execute("update runs set status=?, ended=?, heartbeat=?, error=? where id=? and status='running'", (status, time.time(), time.time(), error and str(error)[:2000], self.id)); self.c.commit(); self.lock.release()
        global CURRENT
        if CURRENT is self: CURRENT = self.prev

    def __enter__(self): return self

    def __exit__(self, et, ev, tb):
        if et is None: self.end("ok")
        elif et in (KeyboardInterrupt, SystemExit) and not (et is SystemExit and not ev.code): self.end("killed", repr(ev) or et.__name__)
        elif et is SystemExit: self.end("ok")
        else: self.end("error", "%s: %s" % (et.__name__, ev))
        return False


def run(step, **kw): return Run(step, **kw)


def llm(model, tokens_in, tokens_out, ok=True, usd=None, run_id=None, path=None):
    """Record one LLM call; attaches to the current run (or run_id). Returns usd (list price unless usd given)."""
    usd = price(tokens_in, tokens_out) if usd is None else usd
    if run_id is None and CURRENT is not None: return CURRENT.llm(model, tokens_in, tokens_out, ok, usd)
    c = connect(path); c.execute("insert into llm_calls(run_id,ts,model,tokens_in,tokens_out,usd,ok) values (?,?,?,?,?,?,?)", (run_id, time.time(), model, tokens_in, tokens_out, usd, 1 if ok else 0)); c.commit(); c.close(); return usd


def budget(now=None, c=None):
    """{'h5': usd in the last 5 h, 'd7': usd in the last 7 days, 'caps': {...}} (rolling windows)."""
    c = c or connect(); now = now or time.time()
    q = lambda s: c.execute("select coalesce(sum(usd),0) from llm_calls where ts>? and ts<=?", (now - s, now + 1)).fetchone()[0]
    return {"h5": q(5 * 3600), "d7": q(7 * 86400), "caps": caps()}


def check_budget(est_usd=0.0, now=None, c=None):
    """Raise BudgetExceeded before a call that would cross a cap."""
    b = budget(now, c)
    for k, lab in (("h5", "5 h"), ("d7", "7 days")):
        if b[k] + est_usd > b["caps"][k]: raise BudgetExceeded("LLM spend %.2f + est %.2f USD would exceed the %s cap %.2f USD" % (b[k], est_usd, lab, b["caps"][k]))
    return b


def eval_record(suite, method, metric, value, git=None, detail=None, ts=None, path=None):
    """Record one eval score (search-gold, linking-gold, ...). Three lines for any eval script:  sys.path.insert(0, 'py'); import obs; obs.eval_record(suite, method, metric, value)"""
    if git is None:
        try: git = subprocess.run(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"], capture_output=True, text=True, timeout=5).stdout.strip() or None
        except Exception: git = None
    c = connect(path); c.execute("insert into evals(ts,suite,method,metric,value,git,detail) values (?,?,?,?,?,?,?)",
                                 (ts or time.time(), suite, method, metric, value, git, json.dumps(detail) if detail is not None else None)); c.commit(); c.close()


# ---------------------------------------------------------------- backfill
def _upsert(c, key, step, item, version, started, ended, status, params=None, log=None, error=None, metrics=None, calls=None):
    c.execute("delete from runs where key=?", (key,))
    cur = c.execute("insert into runs(key,step,item,version,params,host,pid,started,heartbeat,ended,status,error,log) values (?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    (key, step, item, version, json.dumps(params or {}), "backfill", None, started, ended, ended, status, error, log)); rid = cur.lastrowid
    for k, v in (metrics or {}).items():
        if v is not None: c.upsert_metric(rid, k, float(v))
    for ts, model, tin, tout, usd in (calls or []):
        c.execute("insert into llm_calls(run_id,ts,model,tokens_in,tokens_out,usd,ok) values (?,?,?,?,?,?,1)", (rid, ts, model, tin, tout, usd))
    return rid


def _pct(a, b): return 100.0 * a / b if b else None


def stat_metrics(s, extra=None):
    m = {k: v for k, v in (s or {}).items() if isinstance(v, (int, float))}
    m.update(aligned_pct=_pct(s.get("aligned", 0), s.get("chunks", 0)), quote_ok_pct=_pct(s.get("summary_quote_ok", 0), s.get("chunks", 0)),
             claims_kept_pct=_pct(s.get("claims_kept", 0), s.get("claims_in", 0)), ideas_kept_pct=_pct(s.get("ideas_kept", 0), s.get("ideas_in", 0)))
    m.update(extra or {}); return m


def backfill(root=ROOT, c=None, log=print):
    c = c or connect(); n = {"fetch": 0, "parse": 0, "label": 0, "resolve": 0, "other": 0}; mt = lambda p: os.stat(p).st_mtime
    lib = os.path.join(root, "library", "arxiv")
    for st in glob.glob(os.path.join(lib, "*", "*", "status.json")):
        d = os.path.dirname(st); ax = os.path.basename(d)
        try: s = json.load(open(st))
        except Exception: continue
        f = s.get("fetched") or {}; ts = f.get("source.tar.gz") or f.get("paper.pdf") or f.get("arxiv")
        if ts and ts > 1e9:
            _upsert(c, "fetch:" + ax, "fetch", ax, None, ts, ts, "ok", {"files": sorted(f)}); n["fetch"] += 1
        p = s.get("parsed")
        if p:
            doc = os.path.join(d, "parsed", "doc.json"); m = {"chunks": p.get("chunks"), "bib": p.get("bib")}; t0 = mt(doc) if os.path.exists(doc) else mt(st)
            if os.path.exists(doc):
                try:
                    cs = json.load(open(doc)).get("chunks", []); m["tables"] = sum(1 for x in cs if x.get("kind") == "table")
                    m["other_share"] = sum(1 for x in cs if x.get("role") == "other") / max(1, len(cs))
                except Exception: pass
            _upsert(c, "parse:" + ax, "parse", ax, p.get("version"), t0, t0, "ok", {"input_sha": p.get("input_sha"), "cmd": "zoo papers parse " + ax}, metrics=m); n["parse"] += 1
        v3 = os.path.join(d, "extract", "paragraphs.v3.json")
        if os.path.exists(v3):
            try: j = json.load(open(v3))
            except Exception: j = None
            if j:
                t1 = mt(v3); calls = []; ts_ = t1
                for u in j.get("usage", []):
                    o = (u.get("opencode") or {}).get("tokens") or {}; tin = u.get("prompt_tokens", 0); tout = u.get("completion_tokens", 0)
                    calls.append((ts_, j.get("model"), tin, tout, price(tin, tout)))
                m = stat_metrics(j.get("stats"), {"new_ideas": j.get("new_ideas"), "judged": j.get("judged"), "claims": j.get("claims"), "missing": len(j.get("missing") or []), "requests": len(calls)})
                _upsert(c, "resolve:" + ax, "resolve", ax, j.get("version", "v3"), t1 - 1, t1, "ok", {"cmd": "REUSE=1 scripts/pilot/label_v3.py . " + ax, "model": j.get("model")}, metrics=m, calls=calls); n["resolve"] += 1
    # label logs (LABEL_ONLY): tokens line; failures show as error runs
    for lg in glob.glob(os.path.join(root, "logs", "v3-label-*.log")) + glob.glob(os.path.join(root, "logs", "v3-resolve-*.log")):
        base = os.path.basename(lg); step = "label" if "-label-" in base else "resolve"; ax = base[len("v3-" + step + "-"):-4]
        if step == "resolve" and os.path.exists(os.path.join(lib, ax.split(".")[0], ax, "extract", "paragraphs.v3.json")):   # the extract file is richer; a stale run made from a log that was still being written is dropped
            c.execute("delete from runs where key=? and status='error'", ("log:" + base,)); continue
        txt = open(lg, errors="replace").read()
        if not txt.strip(): continue
        if time.time() - mt(lg) < DEAD_AFTER_S: continue   # probably still being written; next backfill picks it up
        t1 = mt(lg); m = re.search(r"tokens (\d+) (\d+)\s*$", txt.strip().splitlines()[-1]); calls = []; metrics = {}
        mm = re.search(r"\{.*\} \| new ideas (\d+) judged (\d+)", txt)
        if mm:
            try: metrics = stat_metrics(json.loads(mm.group(0).split(" | ")[0]), {"new_ideas": int(mm.group(1)), "judged": int(mm.group(2))})
            except Exception: pass
        rq = re.search(r"(\d+) chunks, (\d+) requests, (\d+)s", txt)
        if rq: metrics.update(chunks=int(rq.group(1)), requests=int(rq.group(2)), seconds=int(rq.group(3)))
        if m: calls = [(t1, "deepseek-v4.1-flash", int(m.group(1)), int(m.group(2)), price(int(m.group(1)), int(m.group(2))))]
        done = bool(m) or "judged" in txt
        err = None if done else "log ends without a result: " + txt.strip().splitlines()[-1][:300]
        _upsert(c, "log:" + base, step, ax, "v3", t1 - float(metrics.get("seconds", 0)), t1, "ok" if done else "error", {"cmd": ("LABEL_ONLY=1 " if step == "label" else "REUSE=1 ") + "scripts/pilot/label_v3.py . " + ax}, log=os.path.relpath(lg, root), error=err, metrics=metrics, calls=calls); n[step] += 1
    # registry.db extractions (zoo dataset/model-card extraction); meta rows (3.5k atom fetches) are not runs
    dbp = os.path.join(root, "registry.db")
    if os.path.exists(dbp):
        try:
            r = pgdb.connect("file:%s?mode=ro" % dbp, uri=True)
            for i, ax, step, ver, f, at, tok in r.execute("select e.id, p.arxiv_id, e.step, e.version, e.file, e.run_at, e.tokens from extractions e left join papers p on p.id=e.paper_id where e.step!='meta'"):
                if step == "parse": continue   # status.json is the better source
                ts = time.mktime(time.strptime(at[:19].replace("T", " "), "%Y-%m-%d %H:%M:%S")) if at else time.time()
                _upsert(c, "ext:%s" % i, "other", ax, ver, ts, ts, "ok", {"extraction": step, "file": f}, metrics={"tokens": tok}); n["other"] += 1
            r.close()
        except Exception as e: log("extractions: skipped (%s)" % e)
    c.commit(); return n


# ---------------------------------------------------------------- CLI
def ago(t, now=None):
    if not t: return "-"
    s = (now or time.time()) - t
    return "%ds" % s if s < 90 else "%dm" % (s / 60) if s < 5400 else "%.1fh" % (s / 3600) if s < 172800 else "%dd" % (s / 86400)


def status(c=None, out=print):
    c = c or connect(); reap(c); now = time.time(); b = budget(now, c)
    out("spend: 5 h %.2f / %.0f USD   7 days %.2f / %.0f USD" % (b["h5"], b["caps"]["h5"], b["d7"], b["caps"]["d7"]))
    run_ = c.execute("select id,step,item,batch,started,heartbeat from runs where status='running' order by started").fetchall()
    out("running: %d" % len(run_))
    for i, st, it, ba, s, hb in run_: out("  #%d %-8s %-14s %s  started %s ago, heartbeat %s ago" % (i, st, it or "", ba or "", ago(s), ago(hb)))
    bad = c.execute("select id,step,item,status,ended,substr(coalesce(error,''),1,90) from runs where status in ('error','killed') and ended>? order by ended desc limit 15", (now - 7 * 86400,)).fetchall()
    out("failed/killed in 7 days: %d" % len(bad))
    for i, st, it, s, e, er in bad: out("  #%d %-8s %-14s %-6s %s ago  %s" % (i, st, it or "", s, ago(e), er))
    out("last evals:")
    for su, me, mt_, v, ts in c.execute("select distinct on (suite,method,metric) suite,method,metric,value,ts from evals order by suite,method,metric,ts desc"): out("  %-14s %-12s %-12s %.4g  (%s ago)" % (su, me, mt_, v, ago(ts)))
    return b


def cmd_run(args):
    step, item, batch = "other", None, None
    while args and args[0] != "--":
        k = args.pop(0)
        if k == "--step": step = args.pop(0)
        elif k == "--item": item = args.pop(0)
        elif k == "--batch": batch = args.pop(0)
        else: sys.exit("usage: obs.py run [--step S] [--item I] [--batch B] -- cmd...")
    cmd = args[1:] if args and args[0] == "--" else args
    if not cmd: sys.exit("usage: obs.py run [--step S] [--item I] [--batch B] -- cmd...")
    lg = os.environ.get("OBS_LOG")
    r = Run(step, item=item, batch=batch, params={"cmd": " ".join(__import__("shlex").quote(a) for a in cmd), "argv": cmd}, log=lg)
    env = dict(os.environ, OBS_RUN=str(r.id)); p = subprocess.Popen(cmd, env=env)
    def fwd(sig, _f):
        try: p.send_signal(sig)
        except Exception: pass
    for s in (signal.SIGINT, signal.SIGTERM): signal.signal(s, fwd)
    rc = p.wait()
    r.metric("exit_code", rc)
    r.end("ok" if rc == 0 else "killed" if rc < 0 else "error", None if rc == 0 else ("killed by signal %d" % -rc if rc < 0 else "exit code %d" % rc))
    sys.exit(rc if rc >= 0 else 128 - rc)


def main(argv):
    if not argv or argv[0] in ("-h", "--help"): print(__doc__); return 0
    cmd = argv[0]
    if cmd == "status": status(); return 0
    if cmd == "reap": print("reaped", reap()); return 0
    if cmd == "backfill":
        n = backfill(); c = connect(); b = budget(c=c)
        print("backfilled", n, "| runs total", c.execute("select count(*) from runs").fetchone()[0], "| spend 5 h %.2f, 7 days %.2f USD" % (b["h5"], b["d7"]))
        t0 = time.mktime(time.localtime()[:3] + (0, 0, 0, 0, 0, -1)); print("spend today %.2f USD" % c.execute("select coalesce(sum(usd),0) from llm_calls where ts>=?", (t0,)).fetchone()[0]); return 0
    if cmd == "run": return cmd_run(argv[1:])
    print(__doc__); return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
