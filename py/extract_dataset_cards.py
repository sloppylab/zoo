#!/usr/bin/env python3 -I
"""Pass 2 of dataset enrichment: structured facts from cached HF cards (+ linked parsed papers) via an LLM, every item grounded by a verbatim quote.
  python3 -I py/extract_dataset_cards.py registry.db [--limit N] [--only hf/id,hf/id] [--dry]
Reads library/datasets/<org>__<name>/README.md and, for datasets linked in dataset_papers to a parsed paper (library/arxiv/<yymm>/<id>/parsed/doc.json),
that paper's data-related chunks (data sections, tables). One request per dataset; the raw reply is cached as extract.json next to the card, so a re-run
costs nothing. LLM calls happen ONLY with ZOO_LLM=1 (OpenCode Go, deepseek-v4.1-flash, reasoning low, key OPENCODE_GO_API_KEY from secrets/env,
header x-opencode-session, 4 parallel, backoff on 429, stop at ZOO_LLM_BUDGET dollars, default 3). Without it, only cached replies are applied.
Every item must carry a quote that is found (normalised substring) in the card or paper text it came from; unverified items are dropped.
Applied, never overwriting curated values:
  dataset_components  only when the dataset has none or only the HF-folder ones ("share by bytes on HF"), which are then replaced (source dataset_card_llm)
  pipeline_steps      only when the dataset has no steps from another source
  dataset_relations   parent resolves to a registry dataset (hf_id or name) -> row + field_provenance 'relation:<kind>'; otherwise only counted
  datasets            size_tokens, data_from, data_to (+ data_dates_how 'card: <quote>' / 'paper <arxiv>: <quote>'), languages, domain: only when NULL/empty
Provenance: source 'dataset_card_llm', field_provenance(entity 'datasets', value, raw_value {quote, src}), as py/import_data_provenance.py."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import concurrent.futures as cf, json, os, re, pgdb, sys, threading, time, urllib.error, urllib.request, uuid

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LIB = os.path.join(ROOT, "library")
MODEL, PRICE_IN, PRICE_OUT = "deepseek-v4.1-flash", 0.15, 0.60
STEP_TYPES = ("crawl extract language_id heuristic_filter classifier_filter dedup_exact dedup_fuzzy pii_scrub decontaminate synthetic_gen rewrite mix tokenize").split()
RELS = ("derived_from", "filtered_from", "translation_of", "subset_of", "synthetic_from")


def norm(s): return " ".join(re.sub(r"[^a-z0-9]+", " ", (s or "").lower()).split())
def quote_ok(q, text):
    q = norm(q); return len(q) >= 8 and q in text


# ---------------- sources: card + paper chunks ----------------
def card_text(d):
    t = open(os.path.join(d, "README.md"), encoding="utf-8", errors="replace").read()
    t = re.sub(r"\A---\n.*?\n---\n", lambda m: m.group(0) if len(m.group(0)) < 1500 else m.group(0)[:1500] + "\n---\n", t, flags=re.S)
    return t[:24000]


DATA_SEC = re.compile(r"data|corpus|corpora|dataset|curat|filter|collect|pre-?process|construct|clean|dedup|sourc|compos|mixture|pretrain", re.I)
DATA_KW = re.compile(r"dedup|filter|snapshot|crawl|dump|tokens|\bGB\b|\bTB\b|documents|%|threshold|classifier|common ?crawl|license|collected|translated|synthetic", re.I)


def table_text(c):
    t = c["table"]; rows = [" | ".join(str(x) for x in t["columns"])]
    for r in t["rows"][:60]: rows.append(" | ".join((x["text"] if isinstance(x, dict) else str(x)).strip() for x in r))
    return "\n".join(rows)


def paper_text(arx, names, cap=16000):
    p = os.path.join(LIB, "arxiv", arx.split(".")[0], arx, "parsed", "doc.json")
    if not os.path.exists(p): return ""
    d = json.load(open(p)); sc = []
    keys = [norm(n) for n in names if len(norm(n)) > 3]
    for i, c in enumerate(d["chunks"]):
        txt = table_text(c) if c.get("table") else (c.get("text") or "")
        if not txt: continue
        s = (2 if DATA_SEC.search(c.get("section") or "") else 0) + min(3, len(DATA_KW.findall(txt)) / 3) + (2 if any(k in norm(txt) for k in keys) else 0)
        if c.get("table") and not DATA_KW.search(txt): s -= 2
        if s >= 3: sc.append((s, i, f"[{c['anchor']}] " + txt[:3000]))
    out, n = [], 0
    for s, i, t in sorted(sc, reverse=True):
        if n + len(t) > cap: continue
        out.append((i, t)); n += len(t)
    return "\n\n".join(t for _, t in sorted(out))


# ---------------- LLM ----------------
SYS = f"""You extract structured facts about ONE dataset from its Hugging Face dataset card and, if given, chunks of its paper. Be literal: use ONLY the given texts, never outside knowledge.
Every item needs "quote": a verbatim span (8-40 words, copied exactly, no ellipses) from the text that supports it, and "src": "card" or the arXiv id of the paper chunk it came from.
Omit anything not stated; empty lists / null are fine. Return ONLY JSON:
{{"components": [{{"name": sub-source/subset name, "share_pct": number or null (only if a percentage is stated or directly computable from stated parts of the same unit), "tokens": integer or null, "bytes": integer or null, "rows": integer or null, "quote", "src"}}],
 "steps": [{{"type": one of {'|'.join(STEP_TYPES)}, "tool": short name of tool/method or null, "detail": one short sentence with thresholds/parameters, "docs_in": int or null, "docs_out": int or null, "tokens_in": int or null, "tokens_out": int or null, "quote", "src"}}] (in processing order),
 "lineage": [{{"parent": name of the source dataset(s) this one is derived from, "relation": one of {'|'.join(RELS)}, "quote", "src"}}],
 "size_tokens": {{"value": integer number of tokens in this dataset as stated (convert B/T), "quote", "src"}} or null,
 "data_from": {{"value": "YYYY[-MM[-DD]]", "quote", "src"}} or null, "data_to": same,   -- period of the CONTENT (crawl snapshots, dump or collection dates). NOT upload, release or card-edit dates.
 "languages": {{"value": "comma separated ISO 639-1 codes", "quote", "src"}} or null,
 "domain": {{"value": one of web|code|math|science|books|encyclopedias|biomedical|legal|finance|dialogue|instructions|multilingual|human|exams|other, "quote", "src"}} or null}}"""


class Budget:
    def __init__(self, cap): self.cap, self.i, self.o, self.lock = cap, 0, 0, threading.Lock()
    def add(self, u):
        with self.lock: self.i += u.get("prompt_tokens", 0); self.o += u.get("completion_tokens", 0)
    @property
    def spent(self): return self.i / 1e6 * PRICE_IN + self.o / 1e6 * PRICE_OUT


def llm(user, key, session, budget):
    req = {"model": MODEL, "messages": [{"role": "system", "content": SYS}, {"role": "user", "content": user}], "max_tokens": 8000, "temperature": 0.1, "reasoning_effort": "low"}
    err = None
    for k in range(5):
        try:
            r = urllib.request.urlopen(urllib.request.Request("https://opencode.ai/zen/go/v1/chat/completions", json.dumps(req).encode(),
                {"content-type": "application/json", "authorization": "Bearer " + key, "x-opencode-session": session, "user-agent": "zoo-dataset-extract/0.1"}), timeout=600)
            j = json.load(r); budget.add(j.get("usage", {})); t = j["choices"][0]["message"].get("content") or ""
            if "{" not in t: raise ValueError("no JSON in reply")
            return json.loads(t[t.find("{"): t.rfind("}") + 1]), j.get("usage", {})
        except urllib.error.HTTPError as e:
            err = e; time.sleep(10 * (k + 1) if e.code == 429 else 4)
        except Exception as e:
            err = e; time.sleep(4)
    return {"_error": str(err)[:200]}, {}


# ---------------- verification ----------------
def verify(res, texts):
    """texts: {src: normalised text}. Returns (cleaned, n_ok, n_total)."""
    ok = tot = 0
    def good(it):
        nonlocal ok, tot
        if not isinstance(it, dict): return False
        tot += 1; src = str(it.get("src") or "card"); q = it.get("quote") or ""
        t = texts.get(src) or (texts.get("card") if src == "card" else None) or " ".join(texts.values())
        if quote_ok(q, t): ok += 1; return True
        return False
    out = {}
    for k in ("components", "steps", "lineage"):
        out[k] = [x for x in (res.get(k) or []) if good(x)]
    for k in ("size_tokens", "data_from", "data_to", "languages", "domain"):
        v = res.get(k); out[k] = v if isinstance(v, dict) and v.get("value") not in (None, "") and good(v) else None
    return out, ok, tot


def as_int(x):
    try: return int(float(x)) if x is not None else None
    except (TypeError, ValueError): return None


def main():
    a = sys.argv[1:]; db = pgdb.connect(a[0], timeout=900); db.execute("PRAGMA foreign_keys=OFF")
    opt = lambda f: a[a.index(f) + 1] if f in a else None
    limit = int(opt("--limit") or 10**9); only = set((opt("--only") or "").split(",")) - {""}; dry = "--dry" in a
    live = os.environ.get("ZOO_LLM") == "1"; budget = Budget(float(os.environ.get("ZOO_LLM_BUDGET", "3")))
    key = None
    if live:
        env = dict(l.strip().split("=", 1) for l in open(os.path.join(ROOT, "secrets/env")) if "=" in l and not l.startswith("#")); key = env["OPENCODE_GO_API_KEY"]
    session = str(uuid.uuid4())
    ds = db.execute("SELECT id,name,hf_id FROM datasets WHERE hf_id IS NOT NULL ORDER BY id").fetchall()
    ds = [d for d in ds if (not only or d[2] in only) and os.path.exists(os.path.join(LIB, "datasets", d[2].replace("/", "__"), "README.md"))][:limit]
    jobs = {}
    for did, name, hf in ds:
        d = os.path.join(LIB, "datasets", hf.replace("/", "__")); texts = {"card": card_text(d)}
        for (arx,) in db.execute("SELECT p.arxiv_id FROM dataset_papers dp JOIN papers p ON p.id=dp.paper_id WHERE dp.dataset_id=? AND p.arxiv_id IS NOT NULL", (did,)):
            t = paper_text(arx, [name, hf.split("/")[-1]])
            if t: texts[arx] = t
        jobs[did] = (name, hf, d, texts)

    def prompt(name, hf, texts):
        return f"Dataset: {name} ({hf})\n\n" + "\n\n".join(f"=== SOURCE src={k} ===\n{v}" for k, v in texts.items())

    def work(did):
        name, hf, d, texts = jobs[did]; cp = os.path.join(d, "extract.json"); u = prompt(name, hf, texts)
        import hashlib; sha = hashlib.sha1(u.encode()).hexdigest()
        if os.path.exists(cp):
            c = json.load(open(cp))
            if c.get("sha") == sha and "_error" not in c["reply"]: return did, c
        if not live or budget.spent >= budget.cap:   # no LLM: a cached reply is applied even when the source text changed since (quotes are re-verified against the current text)
            return did, (json.load(open(cp)) if os.path.exists(cp) and "_error" not in json.load(open(cp))["reply"] else None)
        reply, usage = llm(u, key, session, budget)
        c = {"sha": sha, "model": MODEL, "usage": usage, "reply": reply}
        if "_error" not in reply: json.dump(c, open(cp, "w"), ensure_ascii=False)
        return did, c

    with cf.ThreadPoolExecutor(4) as ex: results = dict(ex.map(work, list(jobs)))
    if live: print(f"LLM spend est ${budget.spent:.3f} ({budget.i} in, {budget.o} out tokens)" + ("  BUDGET REACHED" if budget.spent >= budget.cap else ""))
    if dry: return

    # ---- apply ----
    S = db.execute("SELECT id FROM sources WHERE name='dataset_card_llm'").fetchone()
    if not S:
        db.execute("INSERT INTO sources(name,base_url,priority,default_trust_tier,notes) VALUES ('dataset_card_llm','https://huggingface.co',50,'C',"
                   "'Facts extracted by deepseek-v4.1-flash from HF dataset cards and linked papers; verbatim quote verified against the text (py/extract_dataset_cards.py)')")
        S = db.execute("SELECT id FROM sources WHERE name='dataset_card_llm'").fetchone()
    S = S[0]
    # undo our earlier fills so the pass is idempotent
    for did, fld, val in db.execute("SELECT entity_id,field,value FROM field_provenance WHERE entity='datasets' AND source_id=?", (S,)).fetchall():
        if not fld.startswith("relation:"): db.execute(f"UPDATE datasets SET {fld}=NULL WHERE id=? AND {fld}=?", (did, json.loads(val) if isinstance(val, str) else val))
        if fld == "data_from" or fld == "data_to": db.execute("UPDATE datasets SET data_dates_how=NULL WHERE id=? AND data_dates_how LIKE '%:%' AND data_from IS NULL AND data_to IS NULL", (did,))
    for did, p, k in db.execute("SELECT entity_id,value,field FROM field_provenance WHERE entity='datasets' AND source_id=? AND field LIKE 'relation:%'", (S,)).fetchall():
        db.execute("DELETE FROM dataset_relations WHERE child_id=? AND parent_id=? AND relation=?", (did, int(p), k.split(":", 1)[1]))
    db.execute("DELETE FROM field_provenance WHERE entity='datasets' AND source_id=?", (S,))
    db.execute("DELETE FROM dataset_components WHERE source_id=?", (S,)); db.execute("DELETE FROM pipeline_steps WHERE source_id=?", (S,))

    import csv   # seeds/dataset_aliases.csv: parent names as written in cards -> hf:<id> / name:<n> (hand-checked)
    alias = {r["alias"].strip().lower(): r["target"] for r in csv.DictReader(l for l in open(os.path.join(ROOT, "seeds", "dataset_aliases.csv")) if not l.startswith("#"))} \
        if os.path.exists(os.path.join(ROOT, "seeds", "dataset_aliases.csv")) else {}
    def resolve(n):
        n = (n or "").strip()
        if not n: return None
        if n.lower() in alias:
            k, v = alias[n.lower()].split(":", 1)
            r = db.execute("SELECT id FROM datasets WHERE lower(hf_id)=lower(?)" if k == "hf" else "SELECT id FROM datasets WHERE name=?", (v,)).fetchall()
            if len(r) == 1: return r[0][0]
        r = db.execute("SELECT id FROM datasets WHERE lower(hf_id)=lower(?) OR lower(name)=lower(?)", (n, n)).fetchall()
        if not r and "/" not in n:
            r = db.execute("SELECT id FROM datasets WHERE lower(name)=lower(?) OR lower(hf_id) LIKE '%/'||lower(?)", (n, n)).fetchall()
        return r[0][0] if len(r) == 1 else None

    cnt = dict(processed=0, no_cache=0, errors=0, quotes_ok=0, quotes_total=0, components=0, comp_datasets=0, steps=0, step_datasets=0, relations=0, rel_unresolved=0, size_tokens=0,
               data_from=0, data_to=0, languages=0, domain=0)
    def prov(did, fld, val, raw):
        db.execute("INSERT INTO field_provenance(entity,entity_id,field,value,raw_value,source_id,method,confidence,fetched_at) VALUES ('datasets',?,?,?,?,?,'llm',0.6,date('now'))",
                   (did, fld, json.dumps(val), json.dumps(raw, ensure_ascii=False), S))
    def setf(did, fld, it, how=None):
        if not it: return False
        v = it["value"]
        if fld == "size_tokens": v = as_int(v)
        if v in (None, ""): return False
        if not db.execute(f"UPDATE datasets SET {fld}=? WHERE id=? AND ({fld} IS NULL" + ("" if fld == "size_tokens" else f" OR {fld}=''") + ")", (v, did)).rowcount: return False
        prov(did, fld, v, {"quote": it["quote"], "src": it.get("src") or "card"}); cnt[fld] += 1; return True

    for did, c in results.items():
        if c is None: cnt["no_cache"] += 1; continue
        if "_error" in c["reply"]: cnt["errors"] += 1; continue
        name, hf, d, texts = jobs[did]; cnt["processed"] += 1
        res, ok, tot = verify(c["reply"], {k: norm(v) for k, v in texts.items()}); cnt["quotes_ok"] += ok; cnt["quotes_total"] += tot
        # components
        comps = [x for x in res["components"] if x.get("name")]
        have = db.execute("SELECT count(*), sum(note LIKE 'share by bytes on HF%') FROM dataset_components WHERE parent_id=?", (did,)).fetchone()
        if comps and (have[0] == 0 or have[0] == (have[1] or 0)):
            db.execute("DELETE FROM dataset_components WHERE parent_id=?", (did,))
            tot_tok = sum(as_int(x.get("tokens")) or 0 for x in comps)
            for x in comps:
                tok, by, rows = as_int(x.get("tokens")), as_int(x.get("bytes")), as_int(x.get("rows"))
                share = x.get("share_pct")
                try: share = round(float(share), 4) if share is not None else None
                except (TypeError, ValueError): share = None
                if share is None and tok and tot_tok == sum(as_int(y.get("tokens")) or 0 for y in comps) and all(as_int(y.get("tokens")) for y in comps): share = round(100 * tok / tot_tok, 4)
                extra = "; ".join(s for s in (f"{by:,} bytes" if by else "", f"{rows:,} rows" if rows else "") if s)
                src = x.get("src") or "card"
                note = (extra + "; " if extra else "") + f"{'card' if src == 'card' else 'paper ' + src}: \"{x['quote'][:200]}\""
                db.execute("INSERT INTO dataset_components(parent_id,name,tokens,share_pct,note,source_id) VALUES (?,?,?,?,?,?)", (did, x["name"][:120], tok, share, note, S))
                cnt["components"] += 1
            cnt["comp_datasets"] += 1
        # steps
        steps = [x for x in res["steps"] if x.get("type") in STEP_TYPES]
        if steps and not db.execute("SELECT 1 FROM pipeline_steps WHERE dataset_id=? AND source_id IS NOT ?", (did, S)).fetchone():
            for i, x in enumerate(steps, 1):
                src = x.get("src") or "card"
                db.execute("INSERT INTO pipeline_steps(dataset_id,step_order,step_type,tool,params,docs_in,docs_out,tokens_in,tokens_out,source_id,notes) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                           (did, i, x["type"], (x.get("tool") or None) and str(x["tool"])[:120], None, as_int(x.get("docs_in")), as_int(x.get("docs_out")), as_int(x.get("tokens_in")), as_int(x.get("tokens_out")), S,
                            f"{x.get('detail') or ''} ({'card' if src == 'card' else 'paper ' + src}: \"{x['quote'][:200]}\")"))
                cnt["steps"] += 1
            cnt["step_datasets"] += 1
        # lineage
        for x in res["lineage"]:
            rel = x.get("relation")
            if rel not in RELS: continue
            for pn in re.split(r"\s*(?:,|;| and )\s*", str(x.get("parent") or "")):
                pid = resolve(pn)
                if pid is None or pid == did: cnt["rel_unresolved"] += bool(pn.strip()); continue
                if db.execute("INSERT OR IGNORE INTO dataset_relations VALUES (?,?,?)", (did, pid, rel)).rowcount:
                    cnt["relations"] += 1; prov(did, "relation:" + rel, pid, {"quote": x["quote"], "src": x.get("src") or "card", "parent": pn})
        # scalars
        setf(did, "size_tokens", res["size_tokens"])
        dfi, dto = res["data_from"], res["data_to"]
        for fld, it in (("data_from", dfi), ("data_to", dto)):
            if it and not re.fullmatch(r"\d{4}(-\d{2}(-\d{2})?)?", str(it["value"]).strip()): it = None
            if it and setf(did, fld, it):
                src = it.get("src") or "card"; how = f"{'card' if src == 'card' else 'paper ' + src}: {it['quote'][:200]}"
                db.execute("UPDATE datasets SET data_dates_how=? WHERE id=? AND (data_dates_how IS NULL OR data_dates_how='')", (how, did))
        setf(did, "languages", res["languages"]); setf(did, "domain", res["domain"])
    db.commit()
    print("dataset cards:", json.dumps(cnt), f"quote verification {cnt['quotes_ok']}/{cnt['quotes_total']}")


main()
