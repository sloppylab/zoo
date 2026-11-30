#!/usr/bin/env python3
"""Load contamination / corpus overlap / repetition evidence into live (schema/overlap.sql): library/arxiv/*/*/extract/{contam,overlap,repeat}.v1.json + seeds/repeat_evidence.csv.
Names are resolved to registry ids (benchmarks, datasets, models); unresolved ones keep their label. One transaction, full reload.
usage: .venv/bin/python -I scripts/load_overlap.py"""
import csv, glob, hashlib, json, os, re, sys
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb
LIB = os.environ.get("ZOO_LIBRARY") or os.path.join(ZOO, "library")
def key(s): return re.sub(r"[^a-z0-9]+", "", (s or "").lower())
def uid(*a): return hashlib.md5("|".join(str(x) for x in a).encode()).hexdigest()[:16]
class Res:
    def __init__(s, db):
        s.b = {}; s.d = {}; s.m = {}; s.dl = {}; s.ml = {}
        merged = {r[0]: r[1] for r in db.execute("select id, merged_into from benchmarks where merged_into is not null")}
        for r in db.execute("select id, name, catalog_tier from benchmarks"):
            if r[2] in ("curated", "merged"): s.b.setdefault(key(r[1]), merged.get(r[0], r[0]))
        for r in db.execute("select alias, benchmark_id from benchmark_aliases"): s.b.setdefault(key(r[0]), merged.get(r[1], r[1]))
        for r in db.execute("select id, name, hf_id from datasets"): s.d.setdefault(key(r[1]), r[0]); (r[2] and s.d.setdefault(key(r[2].split("/")[-1]), r[0]))
        for r in db.execute("select id, name, slug from models"): s.m.setdefault(key(r[1]), r[0]); s.m.setdefault(key(r[2]), r[0])
        for r in db.execute("select p.arxiv_id, dp.dataset_id from dataset_papers dp join papers p on p.id=dp.paper_id"): s.dl.setdefault(r[0], set()).add(r[1])
        for r in db.execute("select p.arxiv_id, mp.model_id from model_papers mp join papers p on p.id=mp.paper_id"): s.ml.setdefault(r[0], set()).add(r[1])
        s.dn = {r[0]: key(r[1]) for r in db.execute("select id, name from datasets")}; s.mn = {r[0]: key(r[1]) for r in db.execute("select id, name from models")}
    def bench(s, lab):
        k = key(lab); return s.b.get(k) if k else None
    def dataset(s, lab, paper):
        k = key(lab)
        if not k: return None
        if k in s.d: return s.d[k]
        for i in s.dl.get(paper, ()):
            n = s.dn[i]
            if len(k) >= 4 and (k in n or n in k) and min(len(k), len(n)) >= 4: return i
        return None
    def model(s, lab, paper):
        k = key(lab)
        if not k: return None
        if k in s.m: return s.m[k]
        for i in s.ml.get(paper, ()):
            n = s.mn[i]
            if len(k) >= 4 and (k in n or n in k): return i
        return None
def files(kind):
    for f in sorted(glob.glob(os.path.join(LIB, "arxiv", "*", "*", "extract", kind + ".v1.json"))):
        o = json.load(open(f)); yield o["paper"], o["items"]
def load(db=None):
    db = db or pgdb.connect(); R = Res(db)
    for st in open(os.path.join(ZOO, "schema", "overlap.sql")).read().split(";"):
        if st.strip(): db.execute(st)
    for t in ("contam_evidence", "corpus_source", "corpus_overlap", "repeat_evidence"): db.execute("delete from " + t)
    n = {}; ck = os.path.join(ZOO, "data", "overlap", "contam_check.json"); chk = json.load(open(ck)) if os.path.exists(ck) else {}
    for ax, its in files("contam"):
        for it in its:
            u = uid(ax, it["anchor"], it.get("benchmark"), it.get("subject"), it["kind"]); sk = it.get("subject_kind"); ds = R.dataset(it.get("subject"), ax) if sk != "model" else None; md = R.model(it.get("subject"), ax) if sk == "model" else None
            if ds is None and md is None and sk != "model": md = None
            db.execute("insert into contam_evidence (uid,paper,anchor,benchmark_label,benchmark_id,subject_label,subject_kind,dataset_id,model_id,kind,value,unit,method,quote,check_by,check_ok,check_note) values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) on conflict do nothing",
                       (u, ax, it["anchor"], it.get("benchmark"), R.bench(it.get("benchmark")), it.get("subject"), sk, ds, md, it["kind"], it.get("value"), it.get("unit"), it.get("method"), it["quote"], "sonnet" if u in chk else None, ({"correct": 1, "partly": 2, "wrong": 0}.get(chk[u]["verdict"]) if u in chk else None), chk[u]["note"] if u in chk else None)); n["contam"] = n.get("contam", 0) + 1
    for ax, its in files("overlap"):
        for it in its:
            if it["kind"] == "source":
                sd = R.dataset(it.get("source_name"), ax) if it.get("source") == "other_corpus" else None
                db.execute("insert into corpus_source (uid,paper,anchor,dataset_label,dataset_id,source,source_name,source_dataset_id,relation,detail,n_dumps,first,last,quote) values (?,?,?,?,?,?,?,?,?,?,?,?,?,?) on conflict do nothing",
                           (uid(ax, it["anchor"], it.get("corpus"), it.get("source"), it.get("source_name")), ax, it["anchor"], it.get("corpus") or "?", R.dataset(it.get("corpus"), ax), it.get("source") or "other", it.get("source_name"), sd, it.get("relation"), it.get("detail"), it.get("n_dumps"), str(it.get("first") or "") or None, str(it.get("last") or "") or None, it["quote"])); n["source"] = n.get("source", 0) + 1
            else:
                if not (R.dataset(it.get("a"), ax) or R.dataset(it.get("b"), ax)): continue   # not about a registry corpus
                db.execute("insert into corpus_overlap (uid,paper,anchor,a_label,a_id,b_label,b_id,pct,what,method,quote) values (?,?,?,?,?,?,?,?,?,?,?) on conflict do nothing",
                           (uid(ax, it["anchor"], it.get("a"), it.get("b")), ax, it["anchor"], it.get("a") or "?", R.dataset(it.get("a"), ax), it.get("b") or "?", R.dataset(it.get("b"), ax), it.get("pct"), it.get("what"), it.get("method"), it["quote"])); n["overlap"] = n.get("overlap", 0) + 1
    cols = "kind epochs unique_tokens total_tokens data model_params metric value baseline_value effect claim quote".split()
    for ax, its in files("repeat"):
        for it in its:
            db.execute("insert into repeat_evidence (uid,paper,anchor,%s,origin) values (%s) on conflict do nothing" % (",".join(cols), ",".join("?" * (len(cols) + 4))),
                       [uid(ax, it["anchor"], it["quote"]), ax, it["anchor"]] + [it.get(c) for c in cols] + ["haiku"]); n["repeat"] = n.get("repeat", 0) + 1
    sp = os.path.join(ZOO, "seeds", "repeat_evidence.csv")
    if os.path.exists(sp):
        for r in csv.DictReader(open(sp, encoding="utf-8")):
            f = lambda c: float(r[c]) if r.get(c) not in (None, "") else None
            db.execute("insert into repeat_evidence (uid,paper,anchor,kind,epochs,unique_tokens,total_tokens,data,model_params,metric,value,baseline_value,effect,claim,quote,url,origin) values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) on conflict do nothing",
                       (uid(r["paper"], r["quote"]), r["paper"], r.get("anchor") or None, r["kind"], f("epochs"), f("unique_tokens"), f("total_tokens"), r.get("data") or None, f("model_params"), r.get("metric") or None, f("value"), f("baseline_value"), r.get("effect") or None, r.get("claim") or None, r["quote"], r.get("url") or None, "seed")); n["repeat"] = n.get("repeat", 0) + 1
    db.commit(); return n
if __name__ == "__main__": print(load())
