#!/usr/bin/env python3 -I
"""Fill dataset metadata for every dataset with an hf_id from small HF JSON (no dataset files). Re-runnable; fills only NULL fields, never overwrites curated values.
  python3 -I py/import_hf_datasets.py registry.db [--refresh] [--limit N] [--no-fetch]
Per dataset, cached under library/datasets/<org>__<name>/ (library/ is a symlink to ~/backups/loppylab/zoo/library, gitignored):
  api.json     huggingface.co/api/datasets/<id>?full=true  (cardData, tags)         -> datasets (license_raw, languages, size_category, task_categories,
               gated, created/modified, downloads, likes), dataset_tags, dataset_papers (arxiv: tags -> papers rows like import_meta.py), dataset_relations
               (cardData.source_datasets that resolve to a registry hf_id, relation derived_from), datasets.domain
  tree.json    .../tree/main?recursive=true (paged, capped at 20k entries)        -> dataset_components (top-level folders by bytes, see components())
  size.json    datasets-server.huggingface.co/size?dataset=<id>                    -> dataset_splits (only for datasets that have none), num_rows/num_bytes
  README.md    raw card text, kept for the LLM extraction pass (pass 2); also card_text when empty
Run after apply_dataset_fixes.py (hf_ids final) and before import_languages.py (which parses datasets.languages into dataset_languages)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import datetime, json, os, re, pgdb, sys, time, urllib.parse, urllib.request, urllib.error
from concurrent.futures import ThreadPoolExecutor
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LIB = os.path.join(os.environ.get("ZOO_LIBRARY", os.path.join(ROOT, "library")), "datasets")
REFRESH, NOFETCH = "--refresh" in sys.argv, "--no-fetch" in sys.argv
LIMIT = int(sys.argv[sys.argv.index("--limit") + 1]) if "--limit" in sys.argv else None
ONLY = sys.argv[sys.argv.index("--only") + 1].lower() if "--only" in sys.argv else None   # one hf_id
TREE_CAP = 20000

def token():
    if os.environ.get("HF_TOKEN"): return os.environ["HF_TOKEN"]
    try:
        for l in open(os.path.join(ROOT, "secrets", "env")):
            if l.startswith("HF_TOKEN="): return l.split("=", 1)[1].strip().strip("'\"")
    except OSError: pass
TOK = token()

def http(url, hf=True, raw=False):
    """-> (status, body bytes, headers). Backoff on 429/5xx; 4xx other than 429 returns the status."""
    h = {"User-Agent": "zoo-registry"}
    if TOK and hf: h["Authorization"] = "Bearer " + TOK
    for i in range(6):
        try:
            r = urllib.request.urlopen(urllib.request.Request(url, headers=h), timeout=60)
            return r.status, r.read(), r.headers
        except urllib.error.HTTPError as e:
            if e.code == 429 or e.code >= 500:
                time.sleep(min(60, float(e.headers.get("Retry-After") or 2 ** (i + 1)))); continue
            return e.code, b"", e.headers
        except Exception:
            time.sleep(2 ** (i + 1))
    return 0, b"", {}

def cdir(h): return os.path.join(LIB, h.replace("/", "__"))

def fetch(h):
    d = cdir(h); os.makedirs(d, exist_ok=True)
    def need(n): return REFRESH or not os.path.exists(os.path.join(d, n))
    def save(n, b): open(os.path.join(d, n), "wb").write(b)
    q = urllib.parse.quote(h, safe="/")
    if need("api.json"):
        s, b, _ = http(f"https://huggingface.co/api/datasets/{q}?full=true")
        save("api.json", b if s == 200 else json.dumps({"_status": s}).encode())
    try: api = json.load(open(os.path.join(d, "api.json")))
    except Exception: return
    if "_status" in api: return
    if need("tree.json"):
        ents, url, s = [], f"https://huggingface.co/api/datasets/{q}/tree/main?recursive=true", 200
        while url and len(ents) < TREE_CAP:
            s, b, hd = http(url)
            if s != 200: break
            ents += [{"path": e["path"], "type": e["type"], "size": (e.get("lfs") or {}).get("size", e.get("size", 0))} for e in json.loads(b)]
            m = re.search(r'<([^>]+)>;\s*rel="next"', hd.get("Link") or "") if hd else None
            url = m.group(1) if m else None
        save("tree.json", json.dumps({"status": s, "truncated": bool(url), "entries": ents}).encode())
    if need("size.json"):
        s, b, _ = http("https://datasets-server.huggingface.co/size?dataset=" + urllib.parse.quote(h, safe=""))
        save("size.json", b if s == 200 else json.dumps({"_status": s}).encode())
    if need("README.md"):
        s, b, _ = http(f"https://huggingface.co/datasets/{q}/raw/main/README.md")
        save("README.md", b if s == 200 else b"")

def load(h, n):
    try: return json.load(open(os.path.join(cdir(h), n)))
    except Exception: return None

DATA_EXT = re.compile(r"\.(parquet|jsonl?|json\.gz|jsonl\.gz|gz|zst|zstd|bz2|xz|arrow|csv|tsv|txt|tar|zip|mp3|wav|flac|png|jpe?g|webp|mp4|npy|bin|pt|safetensors|h5|feather|ndjson|lz4|7z)$", re.I)
SPLITS = {"train", "test", "dev", "val", "valid", "validation", "eval", "default", "data", "raw", "all", "full", "main"}

def components(tree):
    """Share of the data bytes per top-level folder of the repo (descending through a single wrapper folder). Rule, all must hold:
    tree complete; >=2 folders after dropping split/wrapper names; <=200 folders; >=90% of data bytes inside folders. -> [(name, bytes)] or []"""
    if not tree or tree.get("status") != 200 or tree.get("truncated"): return []
    files = [(e["path"].split("/"), e["size"] or 0) for e in tree["entries"] if e["type"] == "file" and DATA_EXT.search(e["path"])]
    if not files: return []
    depth = 0
    while depth < 2:
        tops = {p[depth] for p, _ in files if len(p) > depth + 1}
        if len(tops) == 1 and all(len(p) > depth + 1 for p, _ in files) and next(iter(tops)).lower() in SPLITS: depth += 1
        else: break
    total = sum(s for _, s in files); g = {}
    for p, s in files:
        if len(p) > depth + 1: g[p[depth]] = g.get(p[depth], 0) + s
    inside = sum(g.values())
    g = {k: v for k, v in g.items() if k.lower() not in SPLITS and v > 0}
    if len(g) < 2 or len(g) > 200 or not total or inside / total < 0.9: return []
    return sorted(g.items(), key=lambda kv: -kv[1])

DOMKEY = [("code", re.compile(r"\b(code|coder|stack|programming|github|software|swe)\b|starcoder", re.I)), ("math", re.compile(r"\bmath|\bgsm|proof|theorem", re.I)),
          ("science", re.compile(r"\bpeS2o|arxiv|scientific|academic|papers\b", re.I)), ("web", re.compile(r"\bweb\b|common ?crawl|fineweb|dclm|\bcc\b|crawl", re.I)),
          ("books", re.compile(r"\bbooks?\b|gutenberg", re.I))]
def domain(hf_id, tags, tc, nlang):
    name = hf_id.replace("/", " ")
    for k, rx in DOMKEY:
        if rx.search(name): return k
    t = {x.lower() for x in tags} | {x.split(":", 1)[-1].lower() for x in tags}
    for k in ("code", "math"):
        if k in t or any(x in tc for x in (k, "text-to-sql" if k == "code" else "-")): return k
    return "multilingual" if nlang >= 10 else None

MON = {m: i + 1 for i, m in enumerate("january february march april may june july august september october november december".split())}
RX_CC = re.compile(r"CC-MAIN-(20[012]\d)-(\d{2})")
RX_8 = re.compile(r"(?<!\d)(20[012]\d)(0[1-9]|1[0-2])([0-2]\d|3[01])(?!\d)")
RX_YM = re.compile(r"(?<![\d.])(20[012]\d)[-_](0[1-9]|1[0-2])(?![\d])")
RX_ARX = re.compile(r"(?<!\d)(\d{2})(0[1-9]|1[0-2])(?!\d)")
RX_CARD = re.compile(r"\b(?:collected|crawled|scraped|gathered|dumps?|snapshot|cut-?off|(?:up )?(?:to|until|through)|as of)\b[^.\n]{0,50}?"
                     r"(?:\b(" + "|".join(MON) + r")\s+(?:\d{1,2},?\s+)?(20[012]\d)|(?<![\d-])(20[012]\d)-(0[1-9]|1[0-2])(?:-(\d\d))?(?![\d-]))", re.I)
TODAY = datetime.date.today().isoformat()

def data_dates(h, api, tree, readme):
    """latest/earliest content date from what is already fetched: CC-MAIN-YYYY-WW ids, 8-digit dump dates, YYYY-MM in config/folder names, arxiv yymm
    folders, and a card sentence ('collected until <Month YYYY>'). -> (from, to, how) or None. No LLM."""
    cd = api.get("cardData") or {}
    names = []
    for c in cd.get("configs") or []:
        if isinstance(c, dict):
            names.append(str(c.get("config_name", "")))
            for df in c.get("data_files") or []: names.append(json.dumps(df))
    paths = [e["path"] for e in (tree or {}).get("entries", [])[:20000]]
    def scan(items, where):
        txt = "\n".join(items); ds = []
        for y, wk in RX_CC.findall(txt):
            try: ds.append(datetime.date.fromisocalendar(int(y), int(wk), 1).isoformat()[:10])
            except ValueError: pass
        if ds: return ds, f"CC snapshot names in {where}"
        ds = [f"{y}-{m}-{d}" for y, m, d in RX_8.findall(txt)]
        if ds: return ds, f"dump dates (YYYYMMDD) in {where}"
        ds = [f"{y}-{m}" for y, m in RX_YM.findall(txt)]
        if ds: return ds, f"YYYY-MM in {where}"
        if "arxiv" in h.lower():
            ds = [f"20{y}-{m}" for y, m in RX_ARX.findall(txt) if 7 <= int(y) <= 26]
            if ds: return ds, f"arxiv yymm in {where}"
        return [], None
    for items, where in ((names, "config names"), (paths, "folder/file names")):
        ds, how = scan(items, where); ds = [d for d in ds if d <= TODAY]
        if ds: return min(ds), max(ds), how
    best = None
    for m in RX_CARD.finditer(readme or ""):
        d = f"{m.group(2)}-{MON[m.group(1).lower()]:02d}" if m.group(1) else (f"{m.group(3)}-{m.group(4)}" + (f"-{m.group(5)}" if m.group(5) else ""))
        if d <= TODAY[:7] + "-99" and (best is None or d > best[0]): best = (d, m.group(0)[:60].replace("\n", " "))
    return (None, best[0], "card: " + best[1]) if best else None

def w(db, fn):
    """short write transaction, retried on 'database is locked'"""
    for i in range(30):
        try: fn(); db.commit(); return
        except pgdb.OperationalError as e:
            db.rollback()
            if "locked" not in str(e): raise
            time.sleep(1 + i)
    raise RuntimeError("database stayed locked")

def main():
    db = pgdb.connect(sys.argv[1], timeout=120)
    db.execute("PRAGMA busy_timeout=120000")
    rows = db.execute("SELECT id, hf_id FROM datasets WHERE hf_id LIKE '%/%' AND hf_id NOT LIKE '% %' ORDER BY id").fetchall()
    if ONLY: rows = [r for r in rows if r[1].lower() == ONLY]
    if LIMIT: rows = rows[:LIMIT]
    if not NOFETCH:
        with ThreadPoolExecutor(4) as ex: list(ex.map(fetch, [h for _, h in rows]))
    byhf = {h.lower(): i for i, h in db.execute("SELECT id, hf_id FROM datasets WHERE hf_id IS NOT NULL")}
    src = db.execute("SELECT id FROM sources WHERE name='hf_dataset'").fetchone()
    if not src:
        w(db, lambda: db.execute("INSERT INTO sources(name,base_url,priority,default_trust_tier,notes) VALUES ('hf_dataset','https://huggingface.co/api/datasets',5,'C','')")); src = db.execute("SELECT id FROM sources WHERE name='hf_dataset'").fetchone()
    have = {r[1] for r in db.execute("PRAGMA table_info(datasets)")}
    for c in ("data_from", "data_to", "data_dates_how"):
        if c not in have: w(db, lambda c=c: db.execute(f"ALTER TABLE datasets ADD COLUMN {c} TEXT"))
    SRC = src[0]; st = dict(missing=0, gated_no_meta=0, readme=0, readme_bytes=0, rel_unresolved=0, rel=0, papers_new=0, papers_link=0, comp_sets=0, split_sets=0, domain=0)
    for did, h in rows:
        api = load(h, "api.json")
        if not api or "_status" in api: st["missing"] += 1; continue
        cd = api.get("cardData") or {}; tags = api.get("tags") or []
        tv = lambda p: ",".join(t.split(":", 1)[1] for t in tags if t.startswith(p + ":")) or None
        readme = ""
        try: readme = open(os.path.join(cdir(h), "README.md"), encoding="utf8", errors="replace").read()
        except OSError: pass
        if readme: st["readme"] += 1; st["readme_bytes"] += len(readme.encode())
        size, tree = load(h, "size.json"), load(h, "tree.json")
        nlang = len(tv("language").split(",")) if tv("language") else 0
        tc = (tv("task_categories") or "")
        dom = domain(h, tags, tc, nlang)
        lic = tv("license")
        def txn():
            c = db.execute("""UPDATE datasets SET created=coalesce(created,?), modified=coalesce(modified,?), downloads=coalesce(downloads,?), likes=coalesce(likes,?),
                gated=coalesce(gated,?), license_raw=coalesce(license_raw,?), languages=coalesce(languages,?), size_category=coalesce(size_category,?),
                task_categories=coalesce(task_categories,?), card_text=coalesce(card_text,?), domain=coalesce(domain,?),
                fetch_status=coalesce(fetch_status,'ok'), url=coalesce(url,?) WHERE id=?""",
                ((api.get("createdAt") or "")[:10] or None, (api.get("lastModified") or "")[:10] or None, api.get("downloads"), api.get("likes"),
                 int(bool(api.get("gated"))), lic, tv("language"), tv("size_categories"), tc or None, readme[:60000] or None, dom,
                 "https://huggingface.co/datasets/" + h, did))
            if dom: st["domain"] += 1
            dd = data_dates(h, api, tree, readme)
            if dd: db.execute("UPDATE datasets SET data_from=?, data_to=?, data_dates_how=? WHERE id=? AND (data_dates_how IS NULL OR data_dates_how LIKE 'CC snapshot%' OR data_dates_how LIKE 'dump dates%' OR data_dates_how LIKE 'YYYY-MM%' OR data_dates_how LIKE 'arxiv yymm%' OR data_dates_how LIKE 'card:%')", (*dd, did))
            if lic: # license FK only when empty
                db.execute("INSERT OR IGNORE INTO licenses(spdx_id,name) VALUES (?,?)", (lic.split(",")[0], lic.split(",")[0]))
                db.execute("UPDATE datasets SET license_id=(SELECT id FROM licenses WHERE spdx_id=?) WHERE id=? AND license_id IS NULL", (lic.split(",")[0], did))
            for t in tags:
                if t.startswith("arxiv:"):
                    ax = t[6:]
                    st["papers_new"] += db.execute("INSERT OR IGNORE INTO papers(title,arxiv_id,url) VALUES (?,?,?)", ("arXiv:" + ax, ax, "https://arxiv.org/abs/" + ax)).rowcount
                    st["papers_link"] += db.execute("INSERT OR IGNORE INTO dataset_papers VALUES (?,(SELECT id FROM papers WHERE arxiv_id=?))", (did, ax)).rowcount
                elif ":" in t and not t.startswith(("license:", "region:")):
                    db.execute("INSERT OR IGNORE INTO dataset_tags VALUES (?,?)", (did, t))
            sd = cd.get("source_datasets") or []
            for s in ([sd] if isinstance(sd, str) else sd):
                p = byhf.get(str(s).lower().strip()) if isinstance(s, str) and "/" in s else None
                if p and p != did: st["rel"] += db.execute("INSERT OR IGNORE INTO dataset_relations VALUES (?,?,'derived_from')", (did, p)).rowcount
                elif isinstance(s, str) and "/" in s: st["rel_unresolved"] += 1
            if size and isinstance(size.get("size"), dict) and not db.execute("SELECT 1 FROM dataset_splits WHERE dataset_id=?", (did,)).fetchone():
                sp = size["size"].get("splits") or []
                for s in sp:
                    db.execute("INSERT OR IGNORE INTO dataset_splits VALUES (?,?,?,?,?)", (did, s["config"], s["split"], s.get("num_rows"), s.get("num_bytes_original_files") or s.get("num_bytes_parquet_files")))
                if sp: st["split_sets"] += 1
                ds = size["size"].get("dataset") or {}
                db.execute("UPDATE datasets SET num_rows=coalesce(num_rows,?), num_bytes=coalesce(num_bytes,?) WHERE id=?", (ds.get("num_rows"), ds.get("num_bytes_original_files") or ds.get("num_bytes_parquet_files"), did))
            mine = f"note LIKE 'share by bytes on HF%' AND source_id={SRC}"
            if not db.execute(f"SELECT 1 FROM dataset_components WHERE parent_id=? AND NOT ({mine})", (did,)).fetchone():
                db.execute(f"DELETE FROM dataset_components WHERE parent_id=? AND {mine}", (did,))
                comp = components(tree); tot = sum(b for _, b in comp)
                for n, b in comp:
                    db.execute("INSERT INTO dataset_components(parent_id,name,share_pct,note,source_id) VALUES (?,?,?,?,?)",
                               (did, n, round(100.0 * b / tot, 2), f"share by bytes on HF: {b} bytes of {tot} in top-level folders", SRC))
                st["comp_sets"] += bool(comp)
        w(db, txn)
    print("import_hf_datasets:", len(rows), "datasets;", json.dumps(st))
main()
