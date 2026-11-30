"""JSON for the pipeline page (#/pipeline): summary() for /api/obs and one_run() for /api/obs/run?id=. Reads data/obs.db (py/obs.py); stdlib only."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import os, json, time, glob, threading, pgdb
import obs, pipeline_stages

QUALITY = {"parse": ["chunks", "tables", "other_share"], "label": ["aligned_pct", "quote_ok_pct", "claims_kept_pct"], "resolve": ["judged", "new_ideas", "ideas_kept_pct"]}


_FUNNEL = [0.0, None]


def funnel(root, dbpath):
    if time.time() - _FUNNEL[0] < 60: return _FUNNEL[1]   # walks 4k library dirs + counts 1M papers: at most once a minute
    _FUNNEL[:] = [time.time(), _funnel(root, dbpath)]; return _FUNNEL[1]


def _funnel(root, dbpath):
    f = p = l = r = 0; stuck_l, stuck_r = [], []
    for st in glob.glob(os.path.join(root, "library", "arxiv", "*", "*", "status.json")):
        d = os.path.dirname(st); ax = os.path.basename(d)
        has_f = bool(glob.glob(os.path.join(d, "v*", "source.tar.gz")) or glob.glob(os.path.join(d, "v*", "paper.pdf")))
        has_p = os.path.isfile(os.path.join(d, "parsed", "doc.json")); raw = os.path.isfile(os.path.join(d, "extract", "paragraphs.v3.json.raw.json"))
        res = os.path.isfile(os.path.join(d, "extract", "paragraphs.v3.json"))
        f += has_f; p += has_p; l += raw or res; r += res
        if has_p and not (raw or res): stuck_l.append(ax)
        if raw and not res: stuck_r.append(ax)
    try:
        db = pgdb.connect("file:%s?mode=ro" % dbpath, uri=True); idx = db.execute("select count(*) from papers").fetchone()[0]; db.close()
    except Exception: idx = None
    return {"indexed": idx, "downloaded": f, "parsed": p, "labelled": l, "resolved": r, "parsed_not_labelled": sorted(stuck_l)[:60], "labelled_not_resolved": sorted(stuck_r)[:60]}


def _run_row(r):
    keys = ("id", "batch", "step", "item", "version", "host", "pid", "started", "heartbeat", "ended", "status", "error", "log")
    o = dict(zip(keys, r))
    return o


_STAGES = [0.0, None]; _BUSY = threading.Event()


def summary(root, dbpath, c=None):
    c = c or obs.connect(); obs.reap(c); now = time.time()
    cols = "id,batch,step,item,version,host,pid,started,heartbeat,ended,status,error,log,params"
    def rows(where, args=(), lim=100):
        out = []
        for r in c.execute("select %s from runs where %s order by started desc limit %d" % (cols, where, lim), args):
            o = _run_row(r[:13])
            try: o["cmd"] = json.loads(r[13] or "{}").get("cmd")
            except Exception: o["cmd"] = None
            out.append(o)
        return out
    running = rows("status='running'")
    failed = []
    for o in rows("status in ('error','killed') and ended>?", (now - 14 * 86400,), 200):
        later = c.execute("select 1 from runs where item=? and status='ok' and started>? and (step=? or (?='label' and step='resolve')) limit 1", (o["item"], o["started"], o["step"], o["step"])).fetchone()
        if not later: failed.append(o)
    recent = rows("status in ('ok','error','killed')", (), 400)   # incl. backfilled history: the chip counts cover it too
    b = obs.budget(now, c)
    dd = {}   # per local day, grouped in Python so the SQL stays engine-neutral
    for ts, u in c.execute("select ts, usd from llm_calls where ts>?", (now - 14 * 86400,)):
        d = dd.setdefault(time.strftime("%Y-%m-%d", time.localtime(ts)), {"usd": 0.0, "calls": 0}); d["usd"] += u or 0; d["calls"] += 1
    daily = [{"day": k, "usd": v["usd"], "calls": v["calls"]} for k, v in sorted(dd.items())]
    steps = [{"step": s or "none", "usd": u, "calls": n} for s, u, n in c.execute("select r.step, sum(l.usd), count(*) from llm_calls l left join runs r on r.id=l.run_id where l.ts>? group by 1 order by 2 desc", (now - 7 * 86400,))]
    qual = {}
    for step, keys in QUALITY.items():
        for k in keys:
            sts = {"parse": ("parse",), "label": ("label", "resolve"), "resolve": ("resolve",)}[step]   # label stats are printed by the resolve process
            q = "select r.id, r.item, r.started, r.version, m.value from metrics m join runs r on r.id=m.run_id where m.key=? and m.value is not null and r.item is not null and r.step in (%s) order by r.started" % ",".join("?" * len(sts))
            qual[step + "." + k] = [{"run": i, "ax": it, "ts": ts, "ver": v, "v": val} for i, it, ts, v, val in c.execute(q, (k,) + sts)][-500:]   # latest 500 points per metric keep the page light
    evals = [{"ts": ts, "suite": su, "method": me, "metric": mt, "v": v, "git": g} for ts, su, me, mt, v, g in c.execute("select ts,suite,method,metric,value,git from evals order by ts")]
    runs_n = {s: n for s, n in c.execute("select step, count(*) from runs group by 1")}
    try:
        # catalogue-wide counts scan 1M papers (~8 s): serve the cached copy, rebuild in the background at most every 5 min
        def rebuild():
            try:
                cc = obs.connect(); db = pgdb.connect("file:%s?mode=ro" % dbpath, uri=True)
                _STAGES[:] = [time.time(), pipeline_stages.build(root, db, cc, time.time())]; db.close()
            finally: _BUSY.clear()
        if _STAGES[1] is None:
            _BUSY.set(); rebuild()
        elif time.time() - _STAGES[0] > 300 and not _BUSY.is_set():
            _BUSY.set(); threading.Thread(target=rebuild, daemon=True).start()
        stages = _STAGES[1]
    except Exception as e: stages = {"now": now, "stages": [], "error": str(e)}
    try:
        import sources; srcs = sources.status(c, now)
    except Exception as e: srcs = []
    return {"now": now, "sources": srcs, "budget": b, "funnel": funnel(root, dbpath), "running": running, "failed": failed, "recent": recent, "daily": daily, "by_step": steps,
            "stages": stages, "quality": qual, "quality_keys": QUALITY, "evals": evals, "runs": runs_n}


def one_run(root, rid, c=None):
    c = c or obs.connect(); r = c.execute("select id,batch,step,item,version,params,host,pid,started,heartbeat,ended,status,error,log from runs where id=?", (rid,)).fetchone()
    if not r: return None
    keys = ("id", "batch", "step", "item", "version", "params", "host", "pid", "started", "heartbeat", "ended", "status", "error", "log"); o = dict(zip(keys, r))
    try: o["params"] = json.loads(o["params"] or "{}")
    except Exception: pass
    o["cmd"] = (o["params"] or {}).get("cmd") if isinstance(o["params"], dict) else None
    o["metrics"] = dict(c.execute("select key, value from metrics where run_id=?", (rid,)).fetchall())
    u = c.execute("select count(*), coalesce(sum(tokens_in),0), coalesce(sum(tokens_out),0), coalesce(sum(usd),0), coalesce(sum(1-ok),0) from llm_calls where run_id=?", (rid,)).fetchone()
    o["llm"] = {"calls": u[0], "tokens_in": u[1], "tokens_out": u[2], "usd": u[3], "failed": u[4]}
    lg = o["log"] or ("logs/v3-%s-%s.log" % (o["step"], o["item"]) if o["item"] else None); o["log_tail"] = None
    if lg:
        p = os.path.realpath(os.path.join(root, lg))
        if p.startswith(os.path.realpath(os.path.join(root, "logs")) + os.sep) and os.path.isfile(p):
            o["log"] = lg; o["log_tail"] = "".join(open(p, errors="replace").readlines()[-40:])[-6000:]
    return o
