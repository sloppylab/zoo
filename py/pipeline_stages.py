"""Stage map of the paper pipeline for #/pipeline. STAGES is the declarative spec: add a dict there and it appears on the page
(`after` = upstream stage ids, drawn as arrows; `probe` = name of a function in PROBES that returns the live numbers).
Probe result keys (all optional): done, pending, failed, total, last (epoch), version, running (bool), progress (0-1), eta (s), note, quality [[label,text]].
Link specs ["route", {params}] are turned into hash links by the page. Read-only; no LLM calls; stdlib (+ pgdb)."""
import os, re, json, glob, time, subprocess

STAGES = [
    dict(id="index", name="Index", what="arXiv metadata (CS, stat.ML) into the papers table: title, abstract, categories.", inp="Kaggle arXiv dump / Atom API", out="papers rows",
         tool="zoo paper discover --source arxiv", after=[], probe="index", done_link=["papers", {}]),
    dict(id="counts", name="Citations", what="OpenAlex citation counts, FWCI and percentile per paper.", inp="papers with arXiv id", out="citations, fwci, cite_pct",
         tool="zoo paper counts", after=["index"], probe="counts", done_link=["papers", {"sort": "total"}]),
    dict(id="link", name="Link", what="Tie papers to models, datasets and benchmarks; linked papers get priority for download.", inp="papers + registry links", out="fetch_tier = linked",
         tool="zoo paper load", after=["index"], probe="link", done_link=["papers", {"have": "linked"}]),
    dict(id="fetch", name="Fetch", what="Download LaTeX source and PDF of the linked papers into library/.", inp="linked papers (priority order)", out="library/arxiv/*/source.tar.gz, paper.pdf",
         tool="zoo paper fetch --bulk", after=["link"], probe="fetch", step="fetch", done_link=["papers", {"have": "f", "sort": "new"}]),
    dict(id="parse", name="Parse", what="LaTeX to chunks (paragraphs), tables and section roles.", inp="source.tar.gz", out="parsed/doc.json",
         tool="zoo paper parse", after=["fetch"], probe="parse", step="parse", audit="Parse", done_link=["papers", {"have": "p", "sort": "new"}]),
    dict(id="load", name="Load", what="Parsed chunks into the database for search and reading.", inp="parsed/doc.json", out="paper_chunks rows",
         tool="zoo paper load", after=["parse"], probe="load", done_link=["papers", {"have": "p"}]),
    dict(id="label", name="Label", what="LLM writes concepts and claims for every chunk (labels cached, nothing merged yet).", inp="chunks", out="extract/paragraphs.v3.json.raw.json",
         tool="LABEL_ONLY=1 scripts/pilot/label_v3.py", after=["parse"], probe="label", step="label", llm=True, audit="Label", done_link=["papers", {"have": "l", "sort": "new"}]),
    dict(id="resolve", name="Resolve", what="Link each concept to the same idea in other papers: e5 shortlist, then an LLM judge.", inp="labels + idea registry", out="paragraphs.v3.json, ideas_registry",
         tool="REUSE=1 scripts/pilot/label_v3.py", after=["label"], probe="resolve", step="resolve", llm=True, audit="Link", done_link=["papers", {"have": "l"}]),
    dict(id="search_embed", name="Search embeddings", what="e5-small vectors of title + abstract for meaning search (needs only abstracts).", inp="papers.title + abstract", out="data/search_index/vec.*.npy",
         tool="scripts/search_embed.py run priority", after=["index"], probe="search_embed", step="embed", done_link=["papers", {}]),
    dict(id="idea_embed", name="Idea embeddings", what="e5 vectors of idea names and claims, used by the Resolve shortlist.", inp="ideas, claims", out="scripts/pilot/emb_cache.npz",
         tool="scripts/pilot/label_v3.py (cache)", after=["label"], probe="idea_embed"),
    dict(id="quality", name="Quality", what="Evals (search gold, linking gold) and audits of parse, label, link.", inp="gold sets, audit samples", out="obs.db evals, tests/audit/REPORT.md",
         tool="scripts/eval_search.py, scripts/pilot/eval_linking.py, scripts/audit/", after=["parse", "label", "resolve", "search_embed"], probe="quality", step="eval"),
]

AUDIT_RE = re.compile(r"^\|\s*(Parse|Label|Link)\b[^|]*\|\s*(\d+)\s*\|\s*(\d+) = (\d+)% \((\d+)-(\d+)\)\s*\|\s*(\d+) = (\d+)% \((\d+)-(\d+)\)")


def audits(root):
    out = {}
    try:
        for ln in open(os.path.join(root, "tests/audit/REPORT.md"), errors="replace"):
            m = AUDIT_RE.match(ln)
            if m and m.group(1) not in out:
                g = m.groups(); out[g[0]] = "audit n=%s: %s%% wrong (CI %s-%s), %s%% wrong or partly (CI %s-%s)" % (g[1], g[3], g[4], g[5], g[7], g[8], g[9])
    except OSError: pass
    return out


def scan_library(root):
    """One pass over library/arxiv: counts per stage and the parser versions."""
    r = dict(fetched=0, parsed=0, labelled=0, resolved=0, raw_only=[], parsed_only=[], versions={}, last_fetch=0, last_parse=0)
    for st in glob.glob(os.path.join(root, "library", "arxiv", "*", "*", "status.json")):
        d = os.path.dirname(st)
        try: s = json.load(open(st))
        except Exception: s = {}
        f = s.get("fetched") or {}
        has_f = bool(f.get("source.tar.gz") or f.get("paper.pdf"))
        r["fetched"] += has_f; r["last_fetch"] = max([r["last_fetch"]] + [v for k, v in f.items() if k in ("source.tar.gz", "paper.pdf") and isinstance(v, (int, float))])
        p = os.path.isfile(os.path.join(d, "parsed", "doc.json")); r["parsed"] += p
        v = (s.get("parsed") or {}).get("version")
        if p and v: r["versions"][v] = r["versions"].get(v, 0) + 1
        if p:
            try: r["last_parse"] = max(r["last_parse"], os.path.getmtime(os.path.join(d, "parsed", "doc.json")))
            except OSError: pass
        raw = os.path.isfile(os.path.join(d, "extract", "paragraphs.v3.json.raw.json")); res = os.path.isfile(os.path.join(d, "extract", "paragraphs.v3.json"))
        r["labelled"] += raw or res; r["resolved"] += res
        if p and not (raw or res): r["parsed_only"].append(os.path.basename(d))
        if raw and not res: r["raw_only"].append(os.path.basename(d))
    return r


def search_index(root):
    d = os.path.join(root, "data", "search_index"); done = 0; mt = []
    for f in sorted(glob.glob(os.path.join(d, "ids.[0-8]*.npy"))):   # ids.9xx = scratch benchmark chunks
        try: done += (os.path.getsize(f) - 128) // 8; mt.append(os.path.getmtime(f))
        except OSError: pass
    try: tot = int(open(os.path.join(d, "priority_count.txt")).read().strip())
    except Exception: tot = None
    return done, tot, mt


def job_alive(pattern):
    try: return bool(subprocess.run(["pgrep", "-f", pattern], capture_output=True, text=True, timeout=3).stdout.split())
    except Exception: return False


def build(root, db, c, now=None):
    """db: pgdb connection (papers), c: obs connection. Returns {"stages": [...], "now": t}."""
    now = now or time.time(); L = scan_library(root); A = audits(root)
    def q1(sql, a=()):
        try: return db.execute(sql, a).fetchone()
        except Exception: return None
    runs = {}   # step -> dict
    for step, n_ok, n_run, last, last_end in c.execute("select step, sum(case when status='ok' then 1 else 0 end), sum(case when status='running' then 1 else 0 end), max(started), max(coalesce(ended,heartbeat)) from runs group by 1"):
        runs[step] = dict(ok=n_ok or 0, running=n_run or 0, last=last_end or last)
    lastst = {}
    for step, st_ in c.execute("select r.step, r.status from runs r join (select step s, max(id) m from runs where status in ('ok','error','killed') group by 1) x on x.m=r.id"): lastst[step] = st_
    failed = {}
    for step, n in c.execute("select step, count(*) from runs r where status in ('error','killed') and ended>? and not exists (select 1 from runs o where o.item=r.item and o.status='ok' and o.started>r.started and (o.step=r.step or (r.step='label' and o.step='resolve'))) group by 1", (now - 14 * 86400,)): failed[step] = n
    cost = {}
    for step, u, n in c.execute("select r.step, sum(l.usd), count(*) from llm_calls l left join runs r on r.id=l.run_id group by 1"): cost[step] = (u or 0, n)
    cost7 = {step: u or 0 for step, u in c.execute("select r.step, sum(l.usd) from llm_calls l left join runs r on r.id=l.run_id where l.ts>? group by 1", (now - 7 * 86400,))}
    P = {}
    tot, nc, na, nl = q1("select count(*), count(*) filter (where citations_at is not null), count(*) filter (where arxiv_id is not null), count(*) filter (where fetch_tier='linked') from papers") or (None,) * 4
    lastc = q1("select max(citations_at) from papers"); lastc = lastc[0] if lastc else None
    chunk_p = (q1("select count(distinct paper_id) from paper_chunks") or (None,))[0]
    P["index"] = dict(done=tot, note="%s with an arXiv id" % ("{:,}".format(na) if na else "?"))
    P["counts"] = dict(done=nc, pending=(na - nc) if na is not None and nc is not None else None, last=_ts(lastc), note="re-asked after 7 days")
    P["link"] = dict(done=nl, note="the rest is count_only (metadata and citations, no download)")
    P["fetch"] = dict(done=L["fetched"], pending=max(0, (nl or 0) - L["fetched"]), last=L["last_fetch"] or None, note="pending = linked papers not yet in library/")
    vers = ", ".join("%s x%d" % kv for kv in sorted(L["versions"].items())) or None
    P["parse"] = dict(done=L["parsed"], pending=max(0, L["fetched"] - L["parsed"]), last=L["last_parse"] or None, version=vers)
    P["load"] = dict(done=chunk_p, pending=max(0, L["parsed"] - (chunk_p or 0)), note="papers whose chunks are in paper_chunks")
    P["label"] = dict(done=L["labelled"], pending=max(0, L["parsed"] - L["labelled"]), version="prompt v3, deepseek-v4.1-flash", pending_ids=L["parsed_only"][:20])
    P["resolve"] = dict(done=L["resolved"], pending=len(L["raw_only"]), version="v3", pending_ids=L["raw_only"][:20])
    done, ptot, mt = search_index(root); alive = job_alive("search_embed.py run")
    eta = None
    if len(mt) >= 3 and ptot and done < ptot:
        rate = 20000 * (len(mt[-3:]) - 1) / max(1, mt[-1] - mt[-3]); eta = (ptot - done) / rate if rate > 0 else None
    P["search_embed"] = dict(done=done, pending=(ptot - done) if ptot else None, total=ptot, last=mt[-1] if mt else None, running=alive, progress=(done / ptot) if ptot else None, eta=eta if alive else None,
                             version="multilingual-e5-small int8", note="priority set = CS/stat.ML categories; chunks of 20,000 are saved whole")
    ic = os.path.join(root, "scripts", "pilot", "emb_cache.npz"); n = None
    try:
        import numpy; n = int(numpy.load(ic, allow_pickle=True)["k"].shape[0])
    except Exception: pass
    P["idea_embed"] = dict(done=n, last=os.path.getmtime(ic) if os.path.isfile(ic) else None, version="e5-small", note="cache of idea and claim texts" if n else "numpy not available here: count unknown")
    ev = [(su, me, mt_, v, ts) for ts, su, me, mt_, v in c.execute("select ts,suite,method,metric,value from evals order by ts")]
    lastev = {}
    for su, me, mt_, v, ts in ev: lastev[(su, me or "-", mt_)] = (v, ts)
    P["quality"] = dict(done=len(lastev) or None, last=max([t for _, t in lastev.values()], default=None), note="eval series (latest value shown)",
                        quality=[["%s %s %s" % k, "%.3g" % v[0]] for k, v in list(lastev.items())[-6:]])
    out = []
    for s in STAGES:
        o = dict(s); p = P.get(s["probe"], {}); o.update(p); step = s.get("step"); r = runs.get(step, {})
        o["audit"] = A.get(s.get("audit")) if s.get("audit") else None
        if step:
            o["failed"] = failed.get(step, 0); o["last"] = max([x for x in (o.get("last"), r.get("last")) if x] or [0]) or None
            if r.get("running"): o["running"] = True; o["running_n"] = r["running"]
        if s.get("llm"):
            u, nn = cost.get(step, (0, 0)); o["cost"] = dict(usd=u, calls=nn, usd7=cost7.get(step, 0))
        o["status"] = status(o, lastst.get(step), s)
        o["pending_ids"] = p.get("pending_ids")
        o.pop("probe", None); out.append(o)
    return {"now": now, "stages": out}


def _ts(v):
    if v is None: return None
    if isinstance(v, (int, float)): return float(v)
    try: return v.timestamp()
    except Exception:
        try: return time.mktime(time.strptime(str(v)[:19], "%Y-%m-%d %H:%M:%S"))
        except Exception: return None


def status(o, last_status, spec):
    """running > failing (last run of the step failed) > not started (nothing done) > ok (nothing pending) > stalled (work pending, nothing running)."""
    if o.get("running"): return "running"
    if last_status in ("error", "killed") and o.get("failed"): return "failing"
    if not o.get("done"): return "not started"
    if o.get("pending"): return "stalled"
    return "ok"
