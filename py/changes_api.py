"""What changed between builds (GET /api/changes, view #/changes). Called after every build/update:
   .venv/bin/python -I py/changes_api.py snapshot [schema=live] [label]
Per entity (model, dataset, benchmark, result, paper, idea_result) one row hash over its tracked fields is kept in public.change_state (the latest
state only, with those few tracked values so old -> new can be shown); every snapshot appends to public.change_log only the entities that appeared,
disappeared or changed. No copies of the tables. The first snapshot is the baseline and logs nothing. A kind that came back empty is skipped
(a failed build must not log "everything removed"). Read: feed(dsn, days, kind, q)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hashlib, json, psycopg

DDL = """create table if not exists public.change_snap(id serial primary key, taken_at timestamptz not null default now(), label text, baseline boolean not null default false, counts jsonb);
create table if not exists public.change_state(kind text not null, key text not null, hash text not null, vals jsonb not null, name text, url text, link text, primary key(kind, key));
create table if not exists public.change_log(id bigserial primary key, snap_id int not null references public.change_snap(id) on delete cascade, at timestamptz not null default now(), kind text not null, key text not null, name text, change text not null, field text, old text, new text, url text, link text);
create index if not exists change_log_at on public.change_log(at desc)"""

# kind -> (sql giving key, name, url, link, then the tracked fields; tracked field names)
Q = {
 "model": ("select slug, name, coalesce(model_card_url, repo_url), 'model/'||slug, name, params_total, params_active, context_length, release_date, access_type, license_tag, openness_class, status from models",
           "name params_total params_active context_length release_date access_type license_tag openness_class status"),
 "dataset": ("select coalesce(hf_id, name), name, url, 'dataset/'||id, size_tokens, num_rows, license_raw, kind, domain, data_to from datasets",
             "size_tokens num_rows license_raw kind domain data_to"),
 "benchmark": ("select name||'|'||coalesce(version,'')||'|'||coalesce(subset,''), name||coalesce(' '||subset,''), url, 'bench/'||name, category, default_metric, higher_is_better, url, hf_dataset_id from benchmarks",
               "category default_metric higher_is_better url hf_dataset_id"),
 "result": ("select m.slug||'|'||b.name||'|'||coalesce(r.subset,'')||'|'||coalesce(r.metric,'')||'|'||coalesce(s.name,'')||'|'||coalesce(r.harness,'')||'|'||coalesce(r.n_shot::text,'')||'|'||coalesce(r.reasoning_effort,'')||'|'||coalesce(r.variant,'')||'|'||coalesce(r.checkpoint,'')||'|'||coalesce(r.quantization,'')||'|'||coalesce(r.scaffold,''), "
            "m.slug||' · '||b.name||coalesce(' '||r.subset,'')||coalesce(' ('||s.name||')',''), r.url, 'model/'||m.slug, r.value from eval_results r join models m on m.id=r.model_id join benchmarks b on b.id=r.benchmark_id left join sources s on s.id=r.source_id where r.dup_of is null",
            "value"),
 "paper": ("select p.arxiv_id, p.title, p.url, 'paper/'||p.arxiv_id, p.title, p.year, p.venue, p.doi from papers p where p.arxiv_id is not null and (p.id in (select paper_id from model_papers) or p.id in (select paper_id from dataset_papers))",
           "title year venue doi"),
 "idea_result": ("select uid, coalesce(idea_name,idea)||' · '||coalesce(benchmark,'')||' ('||paper||')', 'https://arxiv.org/abs/'||paper, 'idea/'||idea, value_a, value_b, delta from idea_results",
                 "value_a value_b delta"),
}


def _norm(v):
    if isinstance(v, float): return round(v, 6)
    return v


def collect(cur):
    out = {}
    for kind, (sql, fields) in Q.items():
        fs = fields.split(); d = {}
        try: cur.execute(sql); rows = cur.fetchall()
        except Exception as e: print("changes: %s skipped: %s" % (kind, str(e).splitlines()[0])); cur.connection.rollback(); continue
        for r in rows:
            vals = {f: _norm(v) for f, v in zip(fs, r[-len(fs):])}
            if r[0] in d:  # several rows share a key (same result from one source): the sorted values are the state
                for f, v in vals.items():
                    o = d[r[0]][4].get(f); d[r[0]][4][f] = "; ".join(sorted({str(x) for x in (o if isinstance(o, list) else [o]) + [v] if x is not None}))
                continue
            vals = {f: (v if not isinstance(v, str) else v[:300]) for f, v in vals.items()}
            d[r[0]] = (r[1], r[2], r[3], None, vals)
        out[kind] = d
    return out


def hsh(vals): return hashlib.md5(json.dumps(vals, sort_keys=True, default=str).encode()).hexdigest()


def snapshot(dsn, schema="live", label=None):
    with psycopg.connect(dsn, autocommit=False) as c:
        cur = c.cursor(); cur.execute(DDL); c.commit()
        cur.execute('set search_path="%s", public' % schema.replace('"', ""))
        cur.execute("select count(*) from public.change_snap"); first = cur.fetchone()[0] == 0
        new = collect(cur); cur.execute("set search_path=public")
        cur.execute("insert into public.change_snap(label, baseline, counts) values (%s,%s,%s) returning id", (label or schema, first, json.dumps({k: len(v) for k, v in new.items()})))
        sid = cur.fetchone()[0]; log = 0
        for kind, cur_rows in new.items():
            cur.execute("select key, hash, vals, name, url, link from public.change_state where kind=%s", (kind,))
            old = {r[0]: r for r in cur.fetchall()}
            if not cur_rows and old: print("changes: %s came back empty, skipped" % kind); continue
            ins = []; upsert = []; gone = []
            for k, (name, url, link, _, vals) in cur_rows.items():
                h = hsh(vals); o = old.get(k)
                if o is None:
                    upsert.append((kind, k, h, json.dumps(vals, default=str), name, url, link))
                    if not first: ins.append((sid, kind, k, name, "added", None, None, None, url, link))
                elif o[1] != h:
                    upsert.append((kind, k, h, json.dumps(vals, default=str), name, url, link))
                    ov = o[2] if isinstance(o[2], dict) else json.loads(o[2])
                    for f in sorted(set(ov) | set(vals)):
                        if str(ov.get(f)) != str(vals.get(f)): ins.append((sid, kind, k, name, "changed", f, None if ov.get(f) is None else str(ov.get(f)), None if vals.get(f) is None else str(vals.get(f)), url, link))
            for k, o in old.items():
                if k not in cur_rows:
                    gone.append((kind, k))
                    ins.append((sid, kind, k, o[3], "removed", None, None, None, o[4], o[5]))
            if upsert: cur.executemany("insert into public.change_state(kind,key,hash,vals,name,url,link) values (%s,%s,%s,%s,%s,%s,%s) on conflict(kind,key) do update set hash=excluded.hash, vals=excluded.vals, name=excluded.name, url=excluded.url, link=excluded.link", upsert)
            if gone: cur.executemany("delete from public.change_state where kind=%s and key=%s", gone)
            if ins: cur.executemany("insert into public.change_log(snap_id,kind,key,name,change,field,old,new,url,link) values (%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)", ins)
            log += len(ins)
        c.commit()
    print("changes: snapshot %d (%s)%s: %d change rows" % (sid, label or schema, " baseline" if first else "", log))


def feed(dsn, days=7, kind="", q="", change="", limit=3000):
    with psycopg.connect(dsn, autocommit=True) as c:
        cur = c.cursor(); cur.execute("set search_path=public")
        try: cur.execute("select id, taken_at, label, baseline, counts from public.change_snap order by id desc limit 30")
        except Exception: return {"snaps": [], "items": [], "total": 0, "kinds": {}}
        snaps = [{"id": r[0], "at": r[1].isoformat(timespec="seconds"), "label": r[2], "baseline": r[3], "counts": r[4]} for r in cur.fetchall()]
        w, a = ["l.at > now() - make_interval(days => %s)"], [max(1, min(int(days), 365))]
        if kind: w.append("l.kind=%s"); a.append(kind)
        if change: w.append("l.change=%s"); a.append(change)
        if q: w.append("(l.name ilike %s or l.key ilike %s or l.field ilike %s)"); a += ["%" + q + "%"] * 3
        cur.execute("select l.kind, count(*) from public.change_log l where " + " and ".join(w[:1] + [x for x in w[1:] if "kind" not in x]) + " group by 1", [a[0]] + [v for x, v in zip(w[1:], a[1:]) if "kind" not in x])
        kinds = dict(cur.fetchall())
        cur.execute("select l.at, l.kind, l.key, l.name, l.change, l.field, l.old, l.new, l.url, l.link, l.snap_id from public.change_log l where " + " and ".join(w) + " order by l.at desc, l.id limit %s", a + [limit])
        items = [{"at": r[0].isoformat(timespec="seconds"), "kind": r[1], "key": r[2], "name": r[3], "change": r[4], "field": r[5], "old": r[6], "new": r[7], "url": r[8], "link": r[9], "snap": r[10]} for r in cur.fetchall()]
        return {"snaps": snaps, "items": items, "total": sum(kinds.values()), "kinds": kinds}


if __name__ == "__main__":
    dsn = (os.environ.get("ZOO_DB_URL") or "postgresql://rumata@localhost:5433/zoo")
    if len(sys.argv) > 1 and sys.argv[1] == "snapshot": snapshot(dsn, sys.argv[2] if len(sys.argv) > 2 else "live", sys.argv[3] if len(sys.argv) > 3 else None)
    else: print(__doc__)
