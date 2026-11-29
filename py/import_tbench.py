#!/usr/bin/env python3
"""Import the Terminal-Bench leaderboard (tbench.ai) into registry.db as source 'terminal-bench-leaderboard'.

usage: python3 -I py/import_tbench.py registry.db [--html saved_page.html]

The page embeds the leaderboard as dehydrated React-Query JSON inside Next.js flight chunks
(self.__next_f.push). Each row is an (agent harness, model, reasoning effort) triple: kept as its own
eval_results row with harness set. Tier B, source_kind leaderboard. The site shows no 'verified' flag
-> verified stays NULL. Only rows whose model label resolves to an existing registry model are stored;
rank/rank_of are the site's own (rank among all rows on the board). Idempotent: this source's rows are
deleted and re-inserted. Conventions copied from import_benchmarks.py.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, hashlib, json, re, pgdb, urllib.request

SRC = "terminal-bench-leaderboard"
URL = "https://www.tbench.ai/leaderboard/terminal-bench/2.0"
UA = {"User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36"}
EFFORTS = {"none", "minimal", "low", "medium", "high", "xhigh", "max", "unknown", "default"}
VARIANTS = {"base", "instruct", "thinking", "non-thinking", "chat", "fp8", "bf16"}
# leaderboard spelling -> registry slug spelling
LABEL_FIX = {"inkling-small-2": "inkling-2-small", "inkling-mini-2": "inkling-2-mini"}


def norm(label):
    s = re.sub(r"[()\[\],]", " ", label.lower().strip())
    s = re.sub(r"[\s_/]+", "-", s)
    return re.sub(r"-+", "-", s).strip("-")


class Registry:
    def __init__(self, db):
        self.db = db
        self.slugs = {sl: mid for mid, sl in db.execute("SELECT id, slug FROM models")}
        self.release = {i: d for i, d in db.execute("SELECT id, release_date FROM models WHERE release_date IS NOT NULL")}
        self.sid = db.execute("SELECT id FROM sources WHERE name=?", (SRC,)).fetchone()[0]

    def resolve(self, label, effort=None):
        n = norm(label)
        n = LABEL_FIX.get(n, n)
        if not any(n.startswith(sl) for sl in self.slugs):
            n = re.sub(r"^([a-z]+)-(\d)", r"\1\2", n)
        core, ck, eff, var = [], None, effort, None
        for tok in n.split("-"):
            if tok.isdigit() and len(tok) in (4, 8):
                ck = tok[-4:]
            elif tok in EFFORTS:
                eff = eff or tok
            elif tok in VARIANTS:
                var = tok
            else:
                core.append(tok)
        core = "-".join(core)
        mid = None
        if ck and f"{core}-{ck}" in self.slugs:
            mid, ck = self.slugs[f"{core}-{ck}"], None
        elif core in self.slugs:
            mid = self.slugs[core]
            rel = self.release.get(mid)
            if ck and rel and ck == rel[5:7] + rel[8:10]:
                ck = None
        if mid is None:
            return None
        alias = f"{label}_{effort}" if effort else label
        self.db.execute("INSERT OR REPLACE INTO model_aliases VALUES (?,?,?,?,?,?)", (self.sid, alias, mid, ck, eff, var))
        return mid, ck, eff, var

    def bench(self, alias, name, version=None, subset=None, **meta):
        row = self.db.execute("SELECT id FROM benchmarks WHERE name=? AND version IS ? AND subset IS ?", (name, version, subset)).fetchone()
        if not row:
            cols = ["name", "version", "subset"] + list(meta)
            self.db.execute(f"INSERT INTO benchmarks({','.join(cols)}) VALUES ({','.join('?'*len(cols))})",
                            [name, version, subset] + list(meta.values()))
            row = self.db.execute("SELECT last_insert_rowid()").fetchone()
        self.db.execute("INSERT OR REPLACE INTO benchmark_aliases VALUES (?,?,?)", (self.sid, alias, row[0]))
        return row[0]

    def raw(self, ext_id, payload):
        body = payload if isinstance(payload, str) else json.dumps(payload, sort_keys=True)
        h = hashlib.sha256(body.encode()).hexdigest()
        self.db.execute("INSERT OR IGNORE INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES (?,?,?,?)",
                        (self.sid, ext_id, body, h))
        return self.db.execute("SELECT id FROM raw_imports WHERE payload_sha256=? AND source_id=?", (h, self.sid)).fetchone()[0]


def load_board(html):
    chunks = re.findall(r'self\.__next_f\.push\(\[1,"((?:[^"\\]|\\.)*)"\]\)', html)
    t = "".join(json.loads('"' + c + '"') for c in chunks)
    i = t.index('"leaderboard":{')
    board, _ = json.JSONDecoder().raw_decode(t[i + len('"leaderboard":'):])
    j = t.index('"rows":[', i)
    rows, _ = json.JSONDecoder().raw_decode(t[j + len('"rows":'):])
    return board, rows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("db"); ap.add_argument("--html")
    a = ap.parse_args()
    html = open(a.html, encoding="utf-8").read() if a.html else \
        urllib.request.urlopen(urllib.request.Request(URL, headers=UA), timeout=120).read().decode("utf-8")
    board, rows = load_board(html)
    db = pgdb.connect(a.db, timeout=900)
    db.execute("""INSERT OR IGNORE INTO sources(name, base_url, priority, license, default_trust_tier, cost, notes)
                  VALUES (?,?,?,?,?,?,?)""",
               (SRC, "https://www.tbench.ai/leaderboard", 28, None, "B", "free",
                "Terminal-Bench official leaderboard; rows are (agent harness, model, effort) pairs; no verified flag shown"))
    R = Registry(db)
    db.execute("DELETE FROM eval_results WHERE source_id=?", (R.sid,))
    db.execute("DELETE FROM raw_imports WHERE source_id=?", (R.sid,))
    m = re.search(r"(\d+(?:\.\d+)*)", board["title"])
    version = m.group(1)                                          # "Terminal-Bench 4.1" -> 4.1
    raw_id = R.raw(f"leaderboard/{board['name']}", {"leaderboard": {k: board[k] for k in ("id", "name", "title", "description", "updated_at")}, "rows": rows})
    bid = R.bench(f"terminal-bench/{board['name']}", "Terminal-Bench", version, None, default_metric="accuracy (%)",
                  category="agentic", scale=100, url=URL)
    of = len(rows); n = 0; matched = set(); unmatched = []
    for r in rows:
        md, mt = r["metadata"], r["metrics"]
        label, agent = md["model_display"]["label"], md["agent_display"]["label"]
        hit = R.resolve(label, md.get("reasoning_effort"))
        if not hit:
            unmatched.append(label); continue
        mid, ck, eff, var = hit; matched.add(mid)
        nt = mt.get("n_trials") or r.get("n_trials")
        ci = mt.get("accuracy_ci95_half_width")
        extra = {k: mt[k] for k in ("successes", "pass_at_2", "pass_at_3", "pass_at_4", "pass_at_5", "avg_trial_duration_sec") if k in mt}
        db.execute("""INSERT INTO eval_results(model_id,benchmark_id,metric,value,value_pct,stderr,ci95,n_runs,rank,rank_of,
                        checkpoint,variant,reasoning_effort,harness,mean_output_tokens,mean_cost_usd,eval_date,source_kind,
                        trust_tier,verified,source_id,origin,url,raw_model_label,notes,raw_import_id)
                      VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
                   (mid, bid, "accuracy (%)", mt["accuracy"], mt["accuracy"], ci / 1.96 if ci is not None else None, ci, nt,
                    r["rank"], of, ck, var, eff, agent,
                    mt["output_tokens"] / nt if mt.get("output_tokens") and nt else None,
                    mt["total_cost_usd"] / nt if mt.get("total_cost_usd") is not None and nt else None,
                    md.get("date"), "leaderboard", "B", None, R.sid, f"Terminal-Bench leaderboard ({board['title']})",
                    URL, label, f"agent={agent}; trials={nt}; " + json.dumps(extra, sort_keys=True), raw_id))
        n += 1
    db.commit()
    print(f"{SRC}: {n} results from {of} rows, {len(matched)} models; unmatched: {sorted(set(unmatched))}")


if __name__ == "__main__":
    main()
