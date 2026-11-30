"""Stage map of the paper pipeline for #/pipeline. STAGES is the declarative spec: add a dict there and it appears on the page
(`after` = upstream stage ids, drawn as arrows; `probe` = name of a function in PROBES that returns the live numbers).
Probe result keys (all optional): done, pending, failed, total, last (epoch), version, running (bool), progress (0-1), eta (s), note, quality [[label,text]].
Link specs ["route", {params}] are turned into hash links by the page. Read-only; no LLM calls; stdlib (+ pgdb)."""
import os, re, json, glob, time, subprocess

STAGES = [
    dict(id="sources", name="Sources", what="Connectors that pull fresh data from every outside source (OpenRouter, leaderboards, HF, arXiv, OpenAlex): hourly, daily, weekly; each run recorded.", inp="outside websites and APIs", out="rows in live.*",
         tool="py/sources.py (scripts/sources.sh, scripts/update.sh)", after=[], probe="sources", step="import", done_link=["pipeline", {"step": "import"}]),
    dict(id="index", name="Index", what="arXiv metadata (CS, stat.ML) into the papers table: title, abstract, categories.", inp="Kaggle arXiv dump / Atom API", out="papers rows",
         tool="zoo paper discover --source arxiv", after=[], probe="index", done_link=["papers", {}]),
    dict(id="ingest_new", name="Ingest new", what="Daily: new arXiv CS/stat.ML papers and HF daily upvotes into papers, vectors for them, then the what's-new ranking (#/new).", inp="arXiv API listing, HF daily papers", out="papers rows, vectors, reports/new_feed.json",
         tool="scripts/daily_new.sh", after=["index"], probe="ingest_new", step="ingest", done_link=["new", {}]),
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
    dict(id="extract", name="Extract facts", what="Claude Haiku (subscription) reads model tech reports, dataset papers and benchmark papers: specs, training data, eval tables. Every value keeps a verbatim quote verified against the chunk or table row; unverified values are dropped. Loaded as one more source (field_provenance, model_datasets, dataset_components, eval_results; source 'paper').", inp="parsed/doc.json of linked papers", out="extract/{specs,data,evals}.haiku.*.json, catalogue rows",
         tool="scripts/extract_facts.sh (zoo paper extract; zoo paper load)", after=["parse", "link"], probe="extract", step="extract", llm=True, audit="Extract", done_link=["papers", {"have": "p"}]),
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
    try:
        import sources as _src
        sr = _src.status(c, now); nf_ = sum(r["status"] in ("fresh", "running") for r in sr)
        P["sources"] = dict(done=nf_, pending=len(sr) - nf_, total=len(sr), last=max([r["last_ok"] for r in sr if r["last_ok"]] or [0]) or None,
                            note="%d of %d sources fresh (%.0f%%); %d failing" % (nf_, len(sr), 100 * nf_ / len(sr), sum(r["status"] == "failing" for r in sr)))
    except Exception as e: P["sources"] = dict(note="sources unavailable: %s" % e)
    tot, nc, na, nl = q1("select count(*), count(*) filter (where citations_at is not null), count(*) filter (where arxiv_id is not null), count(*) filter (where fetch_tier='linked') from papers") or (None,) * 4
    lastc = q1("select max(citations_at) from papers"); lastc = lastc[0] if lastc else None
    chunk_p = (q1("select count(distinct paper_id) from paper_chunks") or (None,))[0]
    P["index"] = dict(done=tot, note="%s with an arXiv id" % ("{:,}".format(na) if na else "?"))
    nf = os.path.join(root, "reports", "new_feed.json"); nfd = {}
    try: nfd = json.load(open(nf))
    except Exception: pass
    P["ingest_new"] = dict(done=nfd.get("n"), last=os.path.getmtime(nf) if nfd else None, note=("window %s to %s; %s with vectors; %s builder-cited papers give the author track record" % (nfd.get("since"), nfd.get("until"), nfd.get("with_vec"), nfd.get("builder_cited"))) if nfd else "feed not built yet: run scripts/daily_new.sh")
    P["counts"] = dict(done=nc, pending=(na - nc) if na is not None and nc is not None else None, last=_ts(lastc), note="re-asked after 7 days")
    P["link"] = dict(done=nl, note="the rest is count_only (metadata and citations, no download)")
    P["fetch"] = dict(done=L["fetched"], pending=max(0, (nl or 0) - L["fetched"]), last=L["last_fetch"] or None, note="pending = linked papers not yet in library/")
    vers = ", ".join("%s x%d" % kv for kv in sorted(L["versions"].items())) or None
    P["parse"] = dict(done=L["parsed"], pending=max(0, L["fetched"] - L["parsed"]), last=L["last_parse"] or None, version=vers)
    P["load"] = dict(done=chunk_p, pending=max(0, L["parsed"] - (chunk_p or 0)), note="papers whose chunks are in paper_chunks")
    P["extract"] = _extract_probe(root, q1)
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


def _extract_probe(root, q1):
    """Haiku extraction files per paper (library/arxiv/*/*/extract/<pass>.haiku.*.json) against the target set (scripts/extract_targets.py)."""
    done = set(); items = ver = 0; last = 0
    for f in glob.glob(os.path.join(root, "library", "arxiv", "*", "*", "extract", "*.haiku.*.json")):
        try: j = json.load(open(f))
        except Exception: continue
        if j.get("complete"): done.add(j["paper"]); items += (j.get("stats") or {}).get("verified", 0); last = max(last, j.get("run_at_unix") or 0)
    tg = 0
    try:
        r = q1("select count(distinct p.arxiv_id) from papers p where p.arxiv_id is not null and (p.id in (select paper_id from model_papers where role in ('tech_report','introduces')) or p.id in (select paper_id from dataset_papers) or p.id in (select paper_id from paper_links where target_kind='benchmark' and role='introduces'))")
        tg = r[0] if r else 0
    except Exception: pass
    return dict(done=len(done), total=tg or None, pending=max(0, (tg or 0) - len(done)) if tg else None, last=last or None, version="haiku, passes specs/data/evals",
                running=job_alive("zoo paper extract"), note="papers with a complete Haiku file; %s verified values; target = tech reports, dataset papers and benchmark papers (parsed ones are extracted)" % "{:,}".format(items))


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


# ---- stage metric pages (#/stage/<id>): declarative spec; values are computed by py/stage_metrics.py FUNCS[fn].
# kind: good = output is correct (precision, audits, gold sets); right = output is what we need (coverage, recall, end-task success).
# dir up = higher is better (green if v >= green, amber if >= amber); down = lower is better. Fractions are 0-1. green None = information only.
def M(id, kind, name, defn, how, fn, green=None, amber=None, dir="up", fmt="pct"):
    return dict(id=id, kind=kind, name=name, defn=defn, how=how, fn=fn, green=green, amber=amber, dir=dir, fmt=fmt)

STAGES_BY_ID = {s["id"]: s for s in STAGES}

LOOKS = {
    "sources": "Every source is younger than 1.5 times its cadence (hourly 2.5 h, daily 36 h, weekly 10.5 days) and its last run succeeded.",
    "ingest_new": "The newest papers are at most 3 days old (the arXiv API lags about 2), have vectors, and the week's top list names real signals, not noise.",
    "index": "Every arXiv CS / stat.ML paper of the last years is present once, with an abstract, and the newest paper is days old.",
    "counts": "Every paper we care about has a citation count that is less than a month old.",
    "link": "Papers that a model, dataset or benchmark card points to are all marked linked and carry an arXiv id.",
    "fetch": "Every linked paper has its LaTeX source in library/; PDF-only is the exception; failures say why.",
    "parse": "Chunks read like the paper: every table present, no holes where references were, sections have the right role. One parser version for the whole library.",
    "load": "The database holds exactly the chunks of parsed/doc.json for every parsed paper.",
    "extract": "Every model tech report, dataset paper and benchmark paper gives its training datasets, token counts, cutoff, architecture specs and result tables, each with a quote that can be found in the paper; the catalogue shows them beside the other sources, and where they differ the difference is visible.",
    "label": "Claims are findings that the text states, with verified quotes and an honest basis; no finding is missed; cost per paper stays small.",
    "resolve": "The same idea in two papers is one concept; one idea in one paper is one concept (not five variants); the graph links papers.",
    "search_embed": "A query in other words finds the right papers: gold queries rank their papers in the top 10, every priority paper has a vector, answers come in well under a second.",
    "idea_embed": "Related ideas are close, unrelated ones are far apart, so the shortlist finds the partner without flooding the judge.",
    "quality": "The product claims (disagreements, both-sided evidence) hold up in an audit that is fresh.",
}

METRICS = {
 "sources": [
  M("src_fresh", "right", "Sources fresh", "Share of connectors whose last success is younger than 1.5 times their cadence; stale or failing sources show on #/pipeline Sources.", "fresh or running sources / all sources (py/sources.py status)", "src_fresh", .9, .7)],
 "index": [
  M("idx_cov", "right", "Coverage vs arXiv listing", "Share of the papers arXiv lists for CS per month that we hold; a gap means whole months are invisible.", "not measured: arXiv listing totals vs papers per month", "idx_coverage", .98, .9),
  M("idx_abs", "good", "Missing abstracts", "Share of papers without an abstract; they cannot be searched or embedded.", "papers.abstract null or empty", "idx_missing_abstract", .001, .01, "down"),
  M("idx_dup", "good", "Duplicate ids", "Papers stored twice under one arXiv id would double count citations and ideas.", "count(arxiv_id) - count(distinct arxiv_id)", "idx_dupes", 0, 0, "down", "int"),
  M("idx_fresh", "right", "Freshness lag", "Days between today and the newest paper date; stale means the nightly import broke.", "today - max(papers.published)", "idx_fresh", 7, 21, "down", "days")],
 "counts": [
  M("c_cov", "right", "Coverage of linked papers", "Share of papers tied to a model, dataset or benchmark that have a citation count.", "papers fetch_tier=linked with citations_at", "c_cov", .98, .9),
  M("c_lab", "right", "Coverage of labelled papers", "Share of papers we have labelled that have a citation count (importance ranking needs it).", "library v3 labels joined to papers.citations", "c_label_cov", .98, .9),
  M("c_stale", "right", "Staleness", "Share of linked papers whose count is older than 30 days.", "papers.citations_at < now - 30 d", "c_stale", .1, .3, "down"),
  M("c_match", "good", "Id match rate", "Of papers asked, the share OpenAlex matched by id and returned a count for.", "citations_at set and citations not null", "c_match", .9, .75)],
 "link": [M("l_ax", "right", "Linked papers with an arXiv id", "Linked papers without an arXiv id can never be fetched.", "fetch_tier=linked and arxiv_id not null", "l_arxiv", .95, .8)],
 "fetch": [
  M("f_ok", "right", "Success rate", "Share of linked papers already tried that have a source or PDF in library/ (untried ones are pending, not failures).", "linked papers vs library status.json", "f_success", .95, .8),
  M("f_tex", "right", "LaTeX available", "Share of fetched papers with LaTeX source; PDF-only papers parse badly or not at all.", "status.json fetched source.tar.gz", "f_latex", .85, .7),
  M("f_fail", "good", "Failed fetch runs", "Share of fetch runs that ended in error, with the reasons.", "obs runs step=fetch status error/killed", "f_fail", .02, .1, "down")],
 "parse": [
  M("p_tab", "right", "Table recall", "Table chunks per tabular environment in the LaTeX source; a lost table is a lost result.", "source.tar.gz tabular envs vs doc.json table chunks (current parser)", "p_table_recall", .9, .75),
  M("p_dang", "good", "Dangling references", "Chunks per paper where a Figure/Table reference left a hole in the text.", "regex on doc.json chunks", "p_dangling", 1, 5, "down", "num"),
  M("p_oth", "right", "'other' role share", "Share of paragraphs whose section got no real role; roles steer the labelling.", "doc.json chunk roles", "p_other", .1, .25, "down"),
  M("p_txt", "good", "Text and table fidelity (audit)", "Audited parse items with nothing wrong or partly wrong in text or table.", "tests/audit verdicts_sonnet.jsonl stage parse", "p_text", .8, .6),
  M("p_role", "good", "Role accuracy (audit)", "Audited parse items whose section role is right.", "tests/audit verdicts, error types role_*", "p_role", .9, .8),
  M("p_old", "right", "Papers needing re-parse", "Share of parsed papers on an older parser version than the newest.", "doc.json version", "p_reparse", 0, .2, "down")],
 "load": [M("ld_eq", "good", "DB chunks equal doc.json", "Papers whose chunk count in the database equals the parsed document; a mismatch means search and reading disagree.", "paper_chunks count vs doc.json", "load_match", 1, .98)],
 "extract": [
  M("ex_prec", "good", "Value precision (audit)", "Sampled extracted values (seeded, 40) judged correct against the quote and the table header: right model, benchmark, setting, number.", "tests/audit/extract_audit.json (scripts/extract_audit_sample.py <n> <seed>; read by a Sonnet reviewer)", "ex_precision", .9, .8),
  M("ex_ver", "good", "Quotes verified", "Share of extracted items whose verbatim quote is found in the chunk or table row it names (the rest is dropped, never loaded).", "stats.verified / stats.items of the haiku files", "ex_verified", .98, .9),
  M("ex_vpp", "right", "Values per paper", "Median verified values per extracted paper (specs + datasets + results).", "haiku extract files", "ex_values_per_paper", 20, 5, "up", "num"),
  M("ex_load", "right", "Loaded into the catalogue", "Share of verified eval results that matched a registry model and benchmark (the rest cannot be shown).", "eval_results source paper vs verified results", "ex_loaded", .5, .25),
  M("ex_gm", "right", "Models with training data", "Coverage gain: models with a training dataset (model_datasets), now vs before the stage (tests/audit/extract_coverage_before.json).", "model_datasets roles pretrain..anneal", "ex_gain_train", None, None),
  M("ex_gc", "right", "Models with a knowledge cutoff", "Coverage gain: models with any knowledge_cutoff value from any source.", "field_provenance models/knowledge_cutoff", "ex_gain_cutoff", None, None),
  M("ex_ge", "right", "Models with eval results", "Coverage gain: models with at least one eval result.", "eval_results", "ex_gain_evals", None, None),
  M("ex_gs", "right", "Models with architecture specs", "Coverage gain: models with hidden size or layer count from any source.", "field_provenance model_params", "ex_gain_arch", None, None),
  M("ex_gd", "right", "Datasets with composition", "Coverage gain: datasets with dataset_components rows.", "dataset_components", "ex_gain_comp", None, None)],
 "label": [
  M("lb_prec", "good", "Claim precision (audit)", "Audited label items without a claim defect (not-a-finding, wrong direction, overclaim).", "audit verdicts stage label", "lab_claim_prec", .9, .75),
  M("lb_miss", "right", "No missed claims (audit)", "Of long chunks with no claim, the share where nothing important was missed.", "audit: 8 long no-claim chunks", "lab_missed", .95, .85),
  M("lb_q", "good", "Quotes verified", "Share of chunk summary quotes found verbatim in the chunk.", "paragraphs.v3.json stats.summary_quote_ok / labelled", "lab_quotes", .95, .85),
  M("lb_al", "good", "Aligned chunks", "Share of labels that belong to the chunk they sit on.", "stats.aligned / labelled", "lab_aligned", .98, .9),
  M("lb_keep", "good", "Claims kept after checks", "Share of claims the model wrote that pass quote and shape checks.", "stats.claims_kept / claims_in", "lab_kept", .9, .75),
  M("lb_basis", "good", "Basis correct (audit)", "Audited items whose basis (measured, anecdote, claimed) matches the text.", "audit error types basis/overclaim", "lab_basis", .95, .85),
  M("lb_usd", "right", "Cost per paper", "Median list-price dollars per paper (label + resolve).", "usage in paragraphs.v3.json", "lab_cost", .1, .25, "down", "usd"),
  M("lb_ch", "right", "Chunks per paper", "Median chunks sent to the LLM per paper; cost scales with it.", "stats.chunks", "lab_chunks", 150, 300, "down", "num")],
 "resolve": [
  M("r_sl", "right", "Shortlist recall", "Share of true same-idea pairs the e5 shortlist hands to the judge.", "not measured: gold_pairs rank of partner", "r_shortlist", .95, .85),
  M("r_jp", "good", "Judge precision", "Pairs the judge calls same that are the same (gold).", "not measured: judge on tests/ideas/gold_pairs.csv", "r_judge_precision", .9, .8),
  M("r_jr", "right", "Judge recall", "True same pairs the judge calls same (it downgrades to parent/child on qualifier words).", "not measured", "r_judge_recall", .8, .6),
  M("r_mp", "good", "Merge precision (gold)", "Merged concept pairs in the registry that are truly the same.", "obs evals linking-gold registry-merge same-precision", "r_merge_precision", .9, .8),
  M("r_mr", "right", "Merge recall (gold)", "True same pairs that ended as one concept.", "obs evals linking-gold same-recall", "r_merge_recall", .8, .6),
  M("r_lp", "good", "Link precision (audit)", "Audited merged/near pairs judged not wrong.", "audit verdicts stage link", "r_link_audit", .95, .85),
  M("r_pp", "right", "Concepts per paper", "Median distinct concepts per paper; too many means variants of one idea.", "v3 labels", "r_per_paper", 40, 80, "down", "num"),
  M("r_nd", "right", "Near-duplicate concepts in one paper", "Share of a paper's concepts that are lexical variants of another concept of the same paper (fragmentation).", "slug token Jaccard within a paper", "r_neardup", .1, .25, "down"),
  M("r_dep", "right", "Parent-chain depth", "Longest parent chain; deep chains are over-splitting.", "ideas_registry.json parent", "r_depth", 4, 7, "down", "num"),
  M("r_x", "right", "Cross-paper concepts", "Share of concepts that occur in 2+ papers: the graph only exists through these.", "v3 labels slug -> papers", "r_cross", .3, .15),
  M("r_xr", "right", "Cross-paper concepts, rolled up", "Same share when a broader concept counts the papers of its narrower concepts.", "v3 labels + parent links", "r_cross_rolled", .4, .2),
  M("r_one", "right", "Single-paper concepts", "Share of concepts in one paper only (complement of the above).", "v3 labels", "r_single", None, None, "down"),
  M("r_kn", "right", "Known end-task", "SWE-CoWork 2611.20218 and TheAgentCompany 2412.14161 must share a concept (simulated colleagues).", "v3 labels of both papers", "r_known", 1, 1, "up", "text")],
 "search_embed": [
  M("s_r10", "right", "Recall@10 (gold)", "Share of expected papers in the top 10 for the gold queries.", "obs evals search-gold hybrid recall@10; tests/search/gold.csv", "s_recall", .6, .4),
  M("s_mrr", "right", "MRR (gold)", "Mean reciprocal rank of the first expected paper.", "obs evals search-gold hybrid mrr", "s_mrr", .6, .4),
  M("s_end", "right", "End-task: 'Digital workers'", "Reciprocal rank of SWE-CoWork for the owner's failing query (1 = first).", "scripts/stage_probe.py", "s_endtask", .1, .033),
  M("s_cov", "right", "Index coverage", "Priority papers that have a vector.", "data/search_index vs priority_count.txt", "s_cov", .98, .8),
  M("s_lat", "right", "Query latency", "Seconds for one semantic query with a warm worker.", "scripts/stage_probe.py", "s_latency", .3, 1, "down", "sec")],
 "idea_embed": [
  M("ie_con", "good", "Unrelated-pair similarity", "Mean cosine of random concept pairs; high values mean no contrast, so thresholds fail.", "emb_cache.npz vs registry texts", "ie_contrast", .75, .85, "down", "num"),
  M("ie_sl", "right", "Shortlist recall @k", "Share of gold same pairs whose partner is in the top k neighbours.", "not measured", "ie_shortlist", .95, .85)],
 "quality": [
  M("q_dis", "good", "Disagree-flag precision", "Flagged disagreements that are real disagreements (audit).", "audit stage disagree", "q_disagree", .8, .5),
  M("q_both", "right", "Ideas with evidence on both sides", "Of concepts with claims in 2+ papers, those with a positive and a negative claim.", "v3 claims direction", "q_both", None, None),
  M("q_fr", "right", "Audit freshness", "Days since the last audit report.", "tests/audit/REPORT.md date", "q_fresh", 14, 45, "down", "days")],
}
