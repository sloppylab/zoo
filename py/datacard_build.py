#!/usr/bin/env python3 -I
"""Build live.dataset_card + live.dataset_openness (dataset nutrition label, true-OSS audit) in ONE transaction.
Sources, best first: pipeline_steps / dataset_components / dataset_languages / datasets (kind step|component|registry), then Haiku fields grounded by a verbatim
quote (data/datacards/llm.jsonl from py/datacard_extract.py; kind paper|card). A field without a source is simply absent: the UI shows it as unknown.
  .venv/bin/python -I py/datacard_build.py [--dry]"""
import glob, os, sys, json, re
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import psycopg, pgdb
from recipe_api import domain
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OPEN_LIC = re.compile(r"^(apache|mit|bsd|cc0|cc-by-(\d|sa)|cc-by$|cc-by-sa|odc-by|odc-odbl|pddl|cdla-permissive|unlicense|isc|mpl|gpl|lgpl|afl|artistic|zlib|ofl|wtfpl|cc$|cc0)", re.I)
BAD_LIC = re.compile(r"-nc|noncommercial|non-commercial|-nd|research|llama|gemma|proprietary|nvidia|agreement|restricted|gated|terms|openrail|ai2|imagenet|unknown", re.I)
CLOSED_T = re.compile(r"gpt-?[345]|chatgpt|openai/gpt-[345]|claude|gemini|\bo[134]\b|grok|command-r", re.I)
COND_T = re.compile(r"llama|gemma|phi-|nemotron|mixtral|yi-|glm", re.I)
OPEN_T = re.compile(r"qwen|deepseek|gpt-oss|olmo|mistral|smollm|kimi|minimax|falcon|internlm|tulu|hermes", re.I)
FIELDS = ["tokens", "languages", "domains", "dates", "cc_dumps", "dedup", "filter_heuristic", "filter_classifier", "pii", "toxicity", "synthetic", "decontam", "license_data", "license_code"]
def lic_state(spdx, raw):
    s = (spdx or raw or "").strip().lower()
    if not s: return "unknown", None
    if re.search(r"mixed|per-source|per source|subsets|plus|follows|,", s): return "partial", "mixed per source: " + s[:80]
    if BAD_LIC.search(s): return "closed", s
    if OPEN_LIC.search(s): return "open", s
    return "unknown", s
def teacher_state(text):
    if not text: return None
    if CLOSED_T.search(text): return "closed"
    if COND_T.search(text) and not OPEN_T.search(text): return "partial"
    if OPEN_T.search(text): return "open"
    return "unknown"
def main():
    dry = "--dry" in sys.argv
    c = pgdb.connect("file:%s?mode=ro" % pgdb.DSN, uri=True); c.row_factory = pgdb.Row
    R = lambda sql: [dict(r) for r in c.execute(sql)]
    D = {r["id"]: r for r in R("select d.id, d.name, d.hf_id, d.url, d.kind, d.domain, d.size_tokens, d.languages, d.gated, d.data_from, d.data_to, d.data_dates_how, d.license_raw, l.spdx_id lic, l.osi_approved, l.commercial_use from datasets d left join licenses l on l.id = d.license_id")}
    steps = {}
    for r in R("select ps.id, ps.dataset_id, ps.step_type, ps.tool, ps.url, ps.notes, ps.step_order from pipeline_steps ps where ps.dataset_id is not null order by ps.step_order"): steps.setdefault(r["dataset_id"], []).append(r)
    langs = {}
    for r in R("select dataset_id, lang, share from dataset_languages order by share desc nulls last"): langs.setdefault(r["dataset_id"], []).append(r)
    comps = {}
    for r in R("select dc.parent_id, dc.name, dc.child_id, dc.tokens, dc.share_pct, dc.note from dataset_components dc"): comps.setdefault(r["parent_id"], []).append(r)
    llm = {}
    if os.path.exists(os.path.join(ROOT, "data/datacards/llm.jsonl")):
        for l in open(os.path.join(ROOT, "data/datacards/llm.jsonl")):
            r = json.loads(l)
            if "error" not in r: llm[r["id"]] = r
    rev = {}   # Opus review of the Haiku values (data/datacards/review_opus_*.jsonl): ok keeps, partly/wrong use the corrected value
    for fn in sorted(glob.glob(os.path.join(ROOT, "data/datacards/review_opus_*.jsonl"))):
        for l in open(fn):
            try: x = json.loads(l); rev[(int(x["id"]), x["field"])] = x
            except (ValueError, KeyError): pass
    papers = {}
    for r in R("select dp.dataset_id, p.arxiv_id from dataset_papers dp join papers p on p.id = dp.paper_id where p.arxiv_id is not null"): papers.setdefault(r["dataset_id"], []).append(r["arxiv_id"].split("v")[0])
    cards, open_rows = [], []
    for did, d in D.items():
        out = {}
        def put(f, value, kind, ref=None, anchor=None, ev=None, ex="sql", num=None):
            if f not in out and value not in (None, ""): out[f] = (did, f, str(value)[:400], num, kind, ref, anchor, (ev or "")[:300] or None, ex)
        durl = d["url"] or ("https://huggingface.co/datasets/" + d["hf_id"] if d["hf_id"] else None)
        st = steps.get(did, []); L = llm.get(did, {}).get("fields", {})
        def llm_put(f):
            v = L.get(f)
            if not v: return
            val, q, ex = v["value"], v["quote"], "haiku"
            x = rev.get((did, f))
            if x:
                ex = "opus"
                if x.get("verdict") in ("partly", "wrong"):
                    fx = (x.get("value_fixed") or "").strip()
                    if not fx or fx.lower().startswith("unknown"): return   # the reviewer found no support: show unknown
                    val, q = fx, (x.get("quote") or q)
            w = v["where"]; m = re.match(r"\[?paper ([\d.]+)#?(.*?)\]?$", w)
            if m: put(f, val, "paper", "https://arxiv.org/abs/" + m.group(1), m.group(2) or None, q, ex)
            else: put(f, val, "card", durl, None, q, ex)
        tok = d["size_tokens"]
        if tok: put("tokens", "{:,}".format(tok), "registry", durl, None, None, "sql", float(tok))
        elif did in comps and sum(x["tokens"] or 0 for x in comps[did]): t = sum(x["tokens"] or 0 for x in comps[did]); put("tokens", "{:,} (sum of components)".format(t), "component", "#/mix/%d" % did, None, None, "sql", float(t))
        if langs.get(did): put("languages", ", ".join("%s %.0f%%" % (x["lang"], 100 * x["share"]) if x["share"] is not None and x["share"] <= 1 else ("%s %.0f%%" % (x["lang"], x["share"]) if x["share"] else x["lang"]) for x in langs[did][:6]), "registry", durl)
        elif d["languages"]: put("languages", d["languages"], "registry", durl)
        else: llm_put("languages")
        if comps.get(did):
            tot = sum(x["share_pct"] or 0 for x in comps[did]); bydom = {}
            for x in comps[did]:
                dm = domain(x["name"]); cat = (x["note"] or "").split(";")[0].lower()
                for k, v in (("math", "math"), ("code", "code"), ("python", "code"), ("thinking", "reasoning"), ("qa", "synthetic"), ("instruction", "synthetic"), ("pdfs", "science"), ("web", "web")):
                    if cat.startswith(k): dm = v; break
                bydom[dm] = bydom.get(dm, 0) + (x["share_pct"] or 0)
            if tot > 0 and set(bydom) != {"other"}: put("domains", json.dumps([{"d": k, "pct": round(100 * v / tot, 1)} for k, v in sorted(bydom.items(), key=lambda kv: -kv[1])]), "component", "#/mix/%d" % did)
        if "domains" not in out and d["domain"] and d["domain"] != "other": put("domains", json.dumps([{"d": d["domain"], "pct": 100.0}]), "registry", durl)
        if d["data_to"] or d["data_from"]: put("dates", " – ".join(x for x in ((d["data_from"] or "?")[:10], (d["data_to"] or "?")[:10])), "registry", durl, None, d["data_dates_how"])
        llm_put("cc_dumps")
        def stp(f, types):
            S = [s for s in st if s["step_type"] in types]
            if not S: return False
            v = "; ".join(dict.fromkeys(((s["tool"] or s["step_type"].replace("_", " ")) + ((": " + s["notes"][:90]) if s["notes"] and not s["tool"] else "")) for s in S))[:300]
            s = S[0]; put(f, v, "step", s["url"] or durl, str(s["id"]), s["notes"]); return True
        stp("dedup", ("dedup_exact", "dedup_fuzzy")) or llm_put("dedup")
        stp("filter_heuristic", ("heuristic_filter",)) or llm_put("filter_heuristic")
        stp("filter_classifier", ("classifier_filter",)) or llm_put("filter_classifier")
        stp("pii", ("pii_scrub",)) or llm_put("pii")
        llm_put("toxicity"); stp("decontam", ("decontaminate",)) or llm_put("decontam")
        # synthetic: share from components, generator from steps, else the grounded LLM value
        syn_steps = [s for s in st if s["step_type"] == "synthetic_gen"]; syn_pct = None
        if "domains" in out:
            for x in json.loads(out["domains"][2]):
                if x["d"] == "synthetic": syn_pct = x["pct"]
        teachers = "; ".join(dict.fromkeys(s["tool"] for s in syn_steps if s["tool"]))
        if syn_steps: put("synthetic", (("%.0f%% synthetic; " % syn_pct) if syn_pct is not None else "yes (share not stated); ") + ("generator: " + teachers if teachers else "generator not named"), "step", syn_steps[0]["url"] or durl, str(syn_steps[0]["id"]), syn_steps[0]["notes"], num=syn_pct)
        elif syn_pct is not None: put("synthetic", "%.0f%% synthetic (by component)" % syn_pct, "component", "#/mix/%d" % did, num=syn_pct)
        else: llm_put("synthetic")
        lv, lwhy = lic_state(d["lic"], d["license_raw"])
        if d["lic"] or d["license_raw"]: put("license_data", d["lic"] or d["license_raw"], "registry", durl)
        else: llm_put("license_data")
        if not re.search(r"not stated|no licen|unspecified|unknown", (L.get("license_code") or {}).get("value", ""), re.I): llm_put("license_code")  # Sonnet audit: "Licence not stated" contradicted a card licence
        cards += list(out.values())
        # ---- true-OSS audit ----
        reasons = []
        def R_(c_, s, why): reasons.append({"c": c_, "s": s, "why": why})
        if (d["kind"] or "").startswith("eval") or d["kind"] == "tokenizer":
            open_rows.append((did, "unknown", "unknown", "unknown", "unknown", "unknown", "not_training", False, json.dumps([{"c": "kind", "s": "unknown", "why": "eval/tokenizer data is not training data"}]))); continue
        data_s = "closed" if d["gated"] else ("open" if d["hf_id"] else "unknown")
        R_("data", data_s, "gated: access needs an agreement" if d["gated"] else ("downloadable from Hugging Face: " + d["hf_id"] if d["hf_id"] else "no public download recorded"))
        if lv == "unknown" and "license_data" in out and out["license_data"][8] == "haiku":
            lv, lwhy = lic_state(None, out["license_data"][2])
        R_("licence", lv, lwhy or "no licence recorded")
        code_s, code_why = "unknown", "no statement about released pipeline code found"
        if "license_code" in out:
            v = out["license_code"][2]; lv2, _ = lic_state(None, v)
            if re.search(r"github|gitlab|huggingface|released|open", v, re.I) and lv2 != "closed": code_s, code_why = ("open" if lv2 == "open" else "partial"), v
            elif lv2 == "closed": code_s, code_why = "closed", v
            else: code_s, code_why = "partial", v
        R_("pipeline code", code_s, code_why)
        n_steps = len(st) + (1 if comps.get(did) else 0)
        rec_s = "open" if len(st) >= 2 else ("partial" if st or comps.get(did) or papers.get(did) else "unknown")
        R_("recipe", rec_s, "%d processing steps and %d components documented%s" % (len(st), len(comps.get(did, [])), "; paper " + papers[did][0] if papers.get(did) else ""))
        tt = teacher_state(teachers) or (teacher_state(out["synthetic"][2]) if "synthetic" in out and out["synthetic"][8] == "haiku" else None)
        if syn_steps or "synthetic" in out and (out["synthetic"][4] != "component"):
            R_("generator model", tt or "unknown", ("generated with " + teachers) if teachers else "synthetic, generator not named")
            teacher_s = tt or "unknown"
        else: teacher_s = "open"; R_("generator model", "open", "no model-generated data recorded")
        if code_s == "unknown" and rec_s == "open" and False: pass
        usable = data_s != "closed" and lv in ("open", "partial") and teacher_s in ("open", "unknown", "partial") and data_s == "open"
        if data_s == "open" and lv == "open" and code_s == "open" and rec_s in ("open", "partial") and teacher_s == "open": tier = "true_open"
        elif usable and lv == "open": tier = "open_data"
        elif data_s == "closed" or lv == "closed" or teacher_s == "closed": tier = "restricted"; usable = False
        elif usable: tier = "open_data"
        else: tier = "unknown"
        open_rows.append((did, data_s, lv, code_s, rec_s, teacher_s, tier, bool(usable), json.dumps(reasons)))
    print("card rows", len(cards), "datasets", len(D), "openness", len(open_rows))
    from collections import Counter
    print(Counter(r[6] for r in open_rows), Counter(c_[1] for c_ in cards))
    if dry: return
    ddl = open(os.path.join(ROOT, "schema/pg_datacard.sql")).read()
    with psycopg.connect(pgdb.DSN, options="-c search_path=" + os.environ.get("ZOO_SCHEMA", "live")) as cn:
        with cn.transaction():
            cn.execute("set local lock_timeout = '5s'"); cn.execute(ddl)  # create-if-not-exists + delete: never an exclusive lock on datasets (other agents read it)
            cn.execute("delete from dataset_card"); cn.execute("delete from dataset_openness")
            with cn.cursor() as cur:
                cur.executemany("insert into dataset_card values (%s,%s,%s,%s,%s,%s,%s,%s,%s)", cards)
                cur.executemany("insert into dataset_openness values (%s,%s,%s,%s,%s,%s,%s,%s,%s)", open_rows)
    print("loaded")
if __name__ == "__main__": main()
