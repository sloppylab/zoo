"""JSON for the sync page (#/sync): GET /api/sync. One answer to "is everything we pull from outside up to date, and how complete is what we hold?".
sources: py/sources.py status() plus when each is next due; tick: the 10-minute launchd runner (scripts/sources.sh due); coverage: real X-of-N bars from the live DB."""
import os, sys, time, glob
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, obs, sources
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TICK_S = 600


def _one(db, sql):
    r = db.execute(sql).fetchone(); return int(r[0] or 0)


def coverage(db):
    """(label, have, of, where, link). `of` is the set the number should reach, so a bar at 100% means nothing is missing."""
    n_all = _one(db, "select count(*) from models"); n_open = _one(db, "select count(*) from models where access_type<>'api_only'")
    n_ds = _one(db, "select count(*) from datasets")
    cut = time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(time.time() - 7200))
    rows = [
        ("HF stats refreshed in the last 2 h", _one(db, f"select count(*) from models where access_type<>'api_only' and extra->'hf_stats'->>'fetched' >= '{cut}'"), n_open, "open-weights models", "models"),
        ("Parameter count known", _one(db, "select count(*) from models where params_total is not null and access_type<>'api_only'"), n_open, "open-weights models (closed ones publish none)", "models"),
        ("Active parameters known (MoE-aware)", _one(db, "select count(*) from models where params_active is not null and access_type<>'api_only'"), n_open, "open-weights models", "models"),
        ("Openness graded", _one(db, "select count(*) from models where openness_class is not null"), n_all, "all models", "models"),
        ("Licence recorded", _one(db, "select count(*) from models where license_tag is not null"), n_open, "open-weights models", "models"),
        ("Release date", _one(db, "select count(*) from models where release_date is not null"), n_all, "all models", "models"),
        ("Knowledge cutoff", _one(db, "select count(*) from models where knowledge_cutoff is not null"), n_all, "all models", "models"),
        ("Benchmark results", _one(db, "select count(distinct model_id) from eval_results"), n_all, "all models", "bench"),
        ("Architecture specs (hidden size)", _one(db, "select count(distinct model_id) from model_params where key='hidden_size'"), n_open, "open-weights models", "specs"),
        ("Datasets with a licence", _one(db, "select count(*) from datasets where license_id is not null"), n_ds, "all datasets", "datasets"),
        ("Datasets with languages", _one(db, "select count(*) from datasets where languages is not null"), n_ds, "all datasets", "datasets"),
    ]
    return [dict(label=a, have=b, of=c, where=d, view=e) for a, b, c, d, e in rows]


def candidates():
    p = os.path.join(ROOT, "seeds", "models", "hf_candidates.txt")
    try: return [l.strip() for l in open(p) if l.strip()]
    except OSError: return []


def tick():
    fs = glob.glob(os.path.join(ROOT, "logs", "sources-due-*.log")); last = max((os.path.getmtime(f) for f in fs), default=None)
    return dict(every_s=TICK_S, last=last)


def summary():
    now = time.time(); db = pgdb.connect(autocommit=True); c = obs.connect()
    src = sources.status(c, now)
    for r in src:
        iv = sources.INTERVAL_S[r["cadence"]]; r["interval"] = iv
        r["due_in"] = None if r["age"] is None else iv - r["age"]
    cand = candidates()
    return dict(now=now, sources=src, fresh_pct=sources.fresh_pct(src), tick=tick(), coverage=coverage(db),
                models=dict(total=_one(db, "select count(*) from models"), open=_one(db, "select count(*) from models where access_type<>'api_only'"),
                            api=_one(db, "select count(*) from models where access_type='api_only'")),
                candidates=dict(n=len(cand), sample=cand[-12:][::-1]))
