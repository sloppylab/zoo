#!/usr/bin/env python3 -I
"""Natural languages per model, three kinds of evidence kept apart (docs/LANGUAGES.md). Offline, idempotent, rebuilds its own tables.
  python3 -I py/import_languages.py registry.db [--report]
claimed   HF model card `language` (raw_imports '<repo>#model_info'), plus field_provenance rows (entity models or model_params, field languages,
          method paper|prose) once the paper extraction writes them
trained   datasets.languages (parsed, seeds/dataset_languages.csv overrides) of the model's training datasets
measured  multilingual benchmark results (v_eval_pick) via seeds/bench_languages.csv
Run after apply_dataset_fixes.py and apply_bench_identity.py (it reads datasets, v_eval_pick)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys, os, re, csv, json
from collections import defaultdict
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TRAIN_ROLES = ("pretrain", "midtrain", "anneal", "sft", "preference", "rl")   # not eval, not 'referenced' (README mention only)
MUL = "mul"

def read_csv(name):
    with open(os.path.join(ROOT, "seeds", name), newline="", encoding="utf-8") as f: return list(csv.DictReader(f))

class Resolver:
    """free text -> language code. Whole tokens only ('it' is Italian in a list, never inside a sentence)."""
    SCRIPT = re.compile(r"^([A-Za-z]{2,3})[_-](?:[A-Z][a-z]{3}|[A-Za-z]{2}|\d{3})(?:[_-][A-Za-z0-9]+)?$")
    def __init__(self, rows):
        self.codes = {r["code"] for r in rows}; self.k = {}; self.extra = set()
        for r in rows:   # exact code > iso3 > name > alias; first writer wins within a tier
            for key in (r["code"], r["iso3"], r["name"]): self.k.setdefault(key.lower(), r["code"])
        for r in rows:
            for a in filter(None, (r["aliases"] or "").split("|")): self.k.setdefault(a.lower(), r["code"])
    def one(self, tok):
        t = tok.strip().strip(".").strip()
        if not t: return None
        c = self.k.get(t.lower())
        if c: return c
        m = self.SCRIPT.match(t)           # zho_Hans, pt-BR, sr_Cyrl
        if m: return self.k.get(m.group(1).lower())
        if re.match(r"^[a-z]{3}$", t) and t not in ("und", "zxx", "mis", "mul"): return self.unknown(t)   # a valid ISO 639-3 code we hold no name for
        return None
    def unknown(self, t):
        self.extra.add(t); self.k[t] = t; return t

NOISE = re.compile(r"\b(mostly|mainly|partly|small|subsets?|only|also|part|amounts?|listed|card|paper|lists?|target)\b", re.I)
CODEISH = re.compile(r"code|programming|python|bash|rust|\bgo\b|c\+\+|\bc\b|sql|multi-site|math", re.I)

def parse(text, rz):
    """-> ({code: (share, n)}, [unresolved tokens]). 'code' / programming languages are dropped, 'N languages' becomes mul with n."""
    out, bad = {}, []
    def add(c, share=None, n=None):
        old = out.get(c, (None, None)); out[c] = (share if share is not None else old[0], n if n is not None else old[1])
    for tok in re.split(r"[,;/+()]|\band\b|&", text):
        tok = tok.strip()
        if not tok: continue
        if "incl." in tok:
            head, _, rest = tok.partition("incl."); tok = head
            for w in rest.split():
                c = rz.one(w)
                if c: add(c)
        share = None
        m = re.search(r"~?\s*(\d+(?:\.\d+)?)\s*%", tok)
        if m: share = float(m.group(1)) / 100; tok = (tok[:m.start()] + tok[m.end():]).strip()
        if CODEISH.search(tok) and not re.match(r"^\d+\s+(target\s+)?languages", tok, re.I): continue
        if re.match(r"^\d+\s+codes?$", tok, re.I): continue
        m = re.match(r"^~?(\d+)\s+(?:target\s+)?languages?\b", tok, re.I)
        if m: add(MUL, n=int(m.group(1))); continue
        m = re.search(r"(\d+)\s+languages", tok, re.I)
        if m: add(MUL, n=int(m.group(1))); tok = (tok[:m.start()] + tok[m.end():])
        c = rz.one(tok) or rz.one(NOISE.sub("", tok).strip())
        if c: add(c, share)
        elif tok.strip() and NOISE.sub("", tok).strip() and not re.search(r"languages?$|non-|^und$|\bmore\b", tok): bad.append(tok)
    return out, bad

def main():
    path = sys.argv[1]; report = "--report" in sys.argv
    db = pgdb.connect(path, timeout=60); db.row_factory = pgdb.Row
    cols = [r[1] for r in db.execute("pragma table_info(model_languages)")]
    if cols and "evidence" not in cols: db.execute("drop table model_languages")   # the empty pre-2026-11 placeholder
    db.executescript(open(os.path.join(ROOT, "sql", "schema_lang.sql"), encoding="utf-8").read())
    langs = read_csv("languages.csv"); rz = Resolver(langs)
    db.execute("begin")
    for t in ("model_languages", "dataset_languages", "benchmark_languages", "languages"): db.execute("delete from " + t)
    langs_rows = len(langs)
    db.executemany("insert into languages values (?,?,?,?,?,?)", [(r["code"], r["name"], r["iso3"], r["family"] or None, r["script"] or None, r["aliases"] or None) for r in langs])
    stats = {}; unresolved = defaultdict(list)

    # ---- datasets
    fixes = {}
    for r in read_csv("dataset_languages.csv"):
        fixes[r["dataset"].strip()] = r
    ds_langs = {}
    for d in db.execute("select id,name,hf_id,languages from datasets"):
        fx = fixes.get(d["name"]) or fixes.get(d["hf_id"] or "\0")
        if fx:
            parsed, src = {}, "seed"
            for part in filter(None, (fx["languages"] or "").split("|")):
                code, _, sh = part.partition(":")
                m = re.match(r"^mul(?:=(\d+))?$", code)
                if m: parsed[MUL] = (None, int(m.group(1)) if m.group(1) else None); continue
                if code not in rz.codes: unresolved["seed:" + d["name"]].append(code); continue
                parsed[code] = (float(sh) if sh else None, None)
        elif d["languages"] and d["languages"].strip():
            parsed, bad = parse(d["languages"], rz); src = "parsed"
            if bad: unresolved[d["name"]] += bad
            if not parsed and not bad: pass
        else: continue
        ds_langs[d["id"]] = parsed
        raw = (fx["languages"] if fx else d["languages"])[:300]
        for c, (sh, n) in parsed.items(): db.execute("insert into dataset_languages values (?,?,?,?,?,?)", (d["id"], c, sh, n, raw, src))
    stats["datasets with languages"] = len(ds_langs)

    # ---- trained
    for r in db.execute("select model_id,dataset_id,role from model_datasets where role in (%s)" % ",".join("?" * len(TRAIN_ROLES)), TRAIN_ROLES).fetchall():
        for c, (sh, n) in ds_langs.get(r["dataset_id"], {}).items():
            db.execute("insert or ignore into model_languages(model_id,lang,evidence,source,ref,role,n,raw) values (?,?,?,?,?,?,?,?)",
                       (r["model_id"], c, "trained", "dataset", str(r["dataset_id"]), r["role"], n, None if sh is None else "%d%% of the dataset" % round(sh * 100)))

    # ---- claimed: HF card
    for r in db.execute("""select distinct e.model_id, r.external_id, r.payload, r.id from raw_imports r join external_ids e on e.external_id||'#model_info'=r.external_id
                           order by r.id"""):
        repo = r["external_id"][:-len("#model_info")]
        try: j = json.loads(r["payload"])
        except Exception: continue
        card = j.get("cardData") if isinstance(j, dict) else None
        l = card.get("language") if isinstance(card, dict) else None
        if isinstance(l, str): l = [l]
        if not isinstance(l, list): continue
        for x in l:
            if not isinstance(x, str): continue
            c = rz.one(x)
            if c: db.execute("insert or replace into model_languages(model_id,lang,evidence,source,ref,raw,url) values (?,?,?,?,?,?,?)",
                             (r["model_id"], c, "claimed", "hf_card", repo, x, "https://huggingface.co/" + repo))
            elif x.lower() not in ("code", "und", "zxx"): unresolved["card:" + repo].append(x)

    # ---- claimed: model card prose / paper (written by paper extraction into field_provenance: method paper|prose, field languages)
    # value: JSON list of codes or names | {"langs": [...], "n": 119, "quote": "..."} | string. Sources are not trusted to be clean.
    for r in db.execute("""select id,entity_id,value,raw_value,method from field_provenance where entity in ('models','model_params') and field='languages'
                           and method in ('paper','prose','model_card') and value is not null"""):
        try: v = json.loads(r["value"])
        except Exception: v = r["value"]
        quote = None; n = None
        if isinstance(v, dict): quote, n, v = v.get("quote"), v.get("n"), v.get("langs") or v.get("languages") or []
        elif isinstance(v, (int, float)) and not isinstance(v, bool): n, v = int(v), []   # paper rule: "supports 119 languages"
        if quote is None and r["raw_value"]:   # paper loader: raw_value = {"anchor","quote",...}
            try: quote = (json.loads(r["raw_value"]) or {}).get("quote")
            except Exception: pass
        items = [v] if isinstance(v, str) else v if isinstance(v, list) else []
        src = "paper" if r["method"] == "paper" else "prose"
        for x in items:
            if not isinstance(x, str): continue
            got, bad = parse(x, rz)
            for c, (sh, nn) in got.items():
                db.execute("insert or replace into model_languages(model_id,lang,evidence,source,ref,n,raw) values (?,?,?,?,?,?,?)",
                           (r["entity_id"], c, "claimed", src, str(r["id"]), nn or (n if c == MUL else None), quote or x))
            if bad: unresolved["fp:%s" % r["id"]] += bad
        if isinstance(n, int) and not any(isinstance(x, str) and parse(x, rz)[0].get(MUL) for x in items):
            db.execute("insert or replace into model_languages(model_id,lang,evidence,source,ref,n,raw) values (?,?,?,?,?,?,?)", (r["entity_id"], MUL, "claimed", src, str(r["id"]), n, quote))

    # ---- measured
    names = defaultdict(set)
    for b in db.execute("select id,name,coalesce(merged_into,id) ident from benchmarks"): names[b["name"]].add(b["ident"]); names[b["name"]].add(b["id"])
    for cfg in read_csv("bench_languages.csv"):
        ids = names.get(cfg["benchmark"])
        if not ids: unresolved["bench"].append(cfg["benchmark"]); continue
        n = int(cfg["n_langs"]) if cfg["n_langs"] else None
        fixed = [c for c in (cfg["langs"] or "").split("|") if c]
        for c in fixed:
            if c not in rz.codes: unresolved["bench:" + cfg["benchmark"]].append(c)
            else:
                for i in ids: db.execute("insert or ignore into benchmark_languages values (?,?,?,?)", (i, c, n if c == MUL else None, cfg["note"] or None))
        rows = db.execute("""select p.eval_id,p.model_id,p.subset,p.effort,p.checkpoint,p.variant,p.harness,p.n_shot,p.cot,p.tools,p.value_pct,p.source_kind,p.trust_tier,
                                    (select url from eval_results where id=p.eval_id) url, b.name bname
                             from v_eval_pick p join benchmarks b on b.id=p.bench_id where p.bench_id in (%s) and b.name=?""" % ",".join(map(str, ids)), (cfg["benchmark"],)).fetchall()
        if not rows:   # identity row carries another name: take the rows of any id with this name
            rows = db.execute("""select p.eval_id,p.model_id,p.subset,p.effort,p.checkpoint,p.variant,p.harness,p.n_shot,p.cot,p.tools,p.value_pct,p.source_kind,p.trust_tier,
                                        (select url from eval_results where id=p.eval_id) url, ? bname from v_eval_pick p where p.bench_id in (%s)""" % ",".join(map(str, ids)), (cfg["benchmark"],)).fetchall()
        # (model, lang) -> condition -> [(value, eval_id, url, subset, kind)]
        g = defaultdict(lambda: defaultdict(list))
        if cfg["mode"] == "fixed":
            has_overall = defaultdict(bool)
            for r in rows:
                if r["subset"] is None: has_overall[r["model_id"]] = True
            for r in rows:
                if has_overall[r["model_id"]] and r["subset"] is not None: continue
                cond = (r["effort"], r["checkpoint"], r["variant"], r["harness"], r["n_shot"], r["cot"], r["tools"])
                for c in fixed: g[(r["model_id"], c)][cond].append(r)
        else:
            pre = cfg["prefix"] or ""
            for r in rows:
                s = r["subset"]
                if not s or not s.startswith(pre): continue
                nm = s[len(pre):].replace("_", " ")
                c = rz.one(nm)
                if not c:
                    if not re.match(r"^(gap|average|mother|contains)", nm): unresolved["subset:" + cfg["benchmark"]].append(s)
                    continue
                cond = (r["effort"], r["checkpoint"], r["variant"], r["harness"], r["n_shot"], r["cot"], r["tools"])
                g[(r["model_id"], c)][cond].append(r)
                for i in ids: db.execute("insert or ignore into benchmark_languages values (?,?,?,?)", (i, c, None, cfg["note"] or None))
        for (mid, c), conds in g.items():
            best = None
            for cond, rs in conds.items():
                v = sum(x["value_pct"] for x in rs) / len(rs)
                if best is None or v > best[0]: best = (v, cond, rs)
            v, cond, rs = best
            first = min(rs, key=lambda x: x["eval_id"])
            desc = "%s, tier %s%s%s" % (first["source_kind"], first["trust_tier"], "" if cond[0] == "default" else ", effort " + str(cond[0]), ", mean of %d subsets" % len(rs) if len(rs) > 1 else "")
            db.execute("insert or replace into model_languages(model_id,lang,evidence,source,ref,value,n,raw,url,eval_id) values (?,?,?,?,?,?,?,?,?,?)",
                       (mid, c, "measured", "benchmark", cfg["benchmark"], round(v, 2), n if c == MUL else None, desc, first["url"], first["eval_id"]))
    for c in sorted(rz.extra): db.execute("insert or ignore into languages(code,name,iso3) values (?,?,?)", (c, c, c))   # no name: the UI asks Intl.DisplayNames
    db.commit()
    for k, q in (("claimed", "evidence='claimed'"), ("trained", "evidence='trained'"), ("measured", "evidence='measured'")):
        a, b, c = db.execute("select count(distinct model_id), count(distinct lang), count(*) from model_languages where " + q).fetchone()
        stats["models with %s languages" % k] = "%d (%d distinct languages incl. mul, %d rows)" % (a, b, c)
    print("languages: " + "; ".join("%s: %s" % kv for kv in stats.items()))
    if unresolved:
        print("unresolved tokens (add a seed fix or an alias):", sum(len(v) for v in unresolved.values()))
        if report:
            for k, v in sorted(unresolved.items()): print("  %s: %s" % (k, ", ".join(dict.fromkeys(v))[:200]))

if __name__ == "__main__": main()
