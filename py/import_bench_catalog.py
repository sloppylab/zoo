#!/usr/bin/env python3
"""Discover ALL public benchmarks from benchmark-harness indexes and add them to `benchmarks` (+ aliases for provenance).

usage: python3 -I py/import_bench_catalog.py registry.db [--hf-limit 3000]

Sources (free, no key; catalogue entries only - no model results):
  bc_lm_eval     EleutherAI/lm-evaluation-harness  lm_eval/tasks/<family>/
  bc_inspect     UkGovernmentBEIS/inspect_evals    src/inspect_evals/<eval>/
  bc_helm        stanford-crfm/helm                *_scenario.py
  bc_opencompass open-compass/opencompass          opencompass/configs/datasets/<ds>/
  bc_bigbench    google/BIG-bench                  bigbench/benchmark_tasks/<task>/
  bc_hf          Hugging Face datasets tagged `benchmark` (by likes)
Existing benchmarks are matched by normalized name / hf_dataset_id; only genuinely new ones are inserted.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, re, pgdb, sys, time, urllib.request, collections

UA = {"User-Agent": "model-registry-edu"}
GH = "https://api.github.com/repos/%s/git/trees/HEAD?recursive=1"

def get(url, tries=4, headers=False):
    for i in range(tries):
        try:
            r = urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60)
            b = r.read()
            return (b, r.headers) if headers else b
        except Exception:
            time.sleep(2 * (i + 1))
    raise RuntimeError(url)

def tree(repo): return [t["path"] for t in json.loads(get(GH % repo))["tree"]]

def norm(s):
    s = s.lower().split("/")[-1]
    return re.sub(r"[^a-z0-9]", "", s)

CATS = [("math", r"math|aime|gsm|amc|olympiad|arithmetic|algebra|hmmt|minerva"),
        ("coding", r"code|humaneval|mbpp|swe|apps|leetcode|sql|bigcode|cruxeval|livecode|ds1000|kernel"),
        ("agents", r"agent|tau|web|browse|osworld|gaia|tool|terminal|mind2web|cybench|ctf|workarena"),
        ("multimodal", r"vqa|image|video|vision|mm[a-z]|audio|speech|ocr|chart|docvqa|mathvista|vl|visual|asr"),
        ("safety", r"safe|harm|toxic|bias|bbq|jailbreak|truthful|wmdp|sycophan|refus|redteam|moral|ethic|fair"),
        ("long_context", r"long|needle|ruler|babilong|infinite|haystack|scrolls|mrcr"),
        ("language", r"blimp|glue|wmt|translat|flores|summar|xnli|lambada|wikitext|squad|cnn|xsum|ner|pos|belebele|mgsm|multilingual|arabic|chinese|korean|japanese|indic|african|hindi|german|french|spanish|catalan|basque|polish|turkish|russian|vietnam|thai|persian|bangla"),
        ("knowledge", r"mmlu|trivia|natural.?questions|simpleqa|gpqa|agieval|arc|pubmed|medqa|science|sciq|exam|ceval|cmmlu|qa$|hle|knowledge|legal|finance|bio|chem|physics"),
        ("reasoning", r"reason|logic|bbh|hellaswag|winogrande|piqa|commonsense|copa|puzzle|arc.?agi|csqa|strategy|riddle|planning|bigbench|musr|zebra")]
def cat(name):
    n = name.lower()
    for c, rx in CATS:
        if re.search(rx, n): return c
    return None

def main(dbp, hf_limit):
    db = pgdb.connect(dbp); db.execute("PRAGMA foreign_keys=ON")
    existing = {}
    for i, n, h in db.execute("select id,name,hf_dataset_id from benchmarks"):
        existing.setdefault(norm(n), i)
        if h: existing.setdefault(norm(h), i)
    for a, i in db.execute("select alias,benchmark_id from benchmark_aliases"):
        existing.setdefault(norm(a), i)

    entries = collections.defaultdict(list)   # source -> [(name, url, hf_id)]
    lm = tree("EleutherAI/lm-evaluation-harness")
    fam = sorted({p.split("/")[2] for p in lm if p.startswith("lm_eval/tasks/") and p.count("/") >= 3})
    entries["bc_lm_eval"] = [(f, f"https://github.com/EleutherAI/lm-evaluation-harness/tree/main/lm_eval/tasks/{f}", None) for f in fam if f not in ("benchmarks",)]
    ie = tree("UkGovernmentBEIS/inspect_evals")
    d = sorted({p.split("/")[2] for p in ie if p.startswith("src/inspect_evals/") and p.count("/") >= 3 and not p.split("/")[2].startswith("_") and "." not in p.split("/")[2]})
    entries["bc_inspect"] = [(x, f"https://github.com/UkGovernmentBEIS/inspect_evals/tree/main/src/inspect_evals/{x}", None) for x in d if x not in ("utils",)]
    helm = tree("stanford-crfm/helm")
    hs = sorted({re.sub(r"_scenario\.py$", "", p.split("/")[-1]) for p in helm if "scenarios/" in p and p.endswith("_scenario.py")})
    entries["bc_helm"] = [(x, "https://github.com/stanford-crfm/helm/tree/main/src/helm/benchmark/scenarios", None) for x in hs]
    oc = tree("open-compass/opencompass")
    ds = sorted({p.split("/")[3] for p in oc if p.startswith("opencompass/configs/datasets/") and p.count("/") >= 4})
    entries["bc_opencompass"] = [(x, f"https://github.com/open-compass/opencompass/tree/main/opencompass/configs/datasets/{x}", None) for x in ds if x not in ("collections",)]
    bb = tree("google/BIG-bench")
    bt = sorted({p.split("/")[2] for p in bb if p.startswith("bigbench/benchmark_tasks/") and p.count("/") >= 3})
    entries["bc_bigbench"] = [(x, f"https://github.com/google/BIG-bench/tree/main/bigbench/benchmark_tasks/{x}", None) for x in bt]
    # HF datasets tagged benchmark, by likes
    hf, url = [], f"https://huggingface.co/api/datasets?filter=benchmark&limit=1000&sort=likes&direction=-1"
    while url and len(hf) < hf_limit:
        b, h = get(url, headers=True)
        hf += json.loads(b)
        m = re.search(r'<([^>]+)>;\s*rel="next"', h.get("Link", "") or "")
        url = m.group(1) if m else None
    entries["bc_hf"] = [(x["id"], f"https://huggingface.co/datasets/{x['id']}", x["id"]) for x in hf[:hf_limit]]

    for s in entries:
        db.execute("INSERT OR IGNORE INTO sources(name,base_url,priority,default_trust_tier,notes) VALUES (?,?,?,?,?)",
                   (s, entries[s][0][1].rsplit("/tree/", 1)[0] if "/tree/" in entries[s][0][1] else "https://huggingface.co/datasets", 90, None, "benchmark catalogue (no results)"))
    src = dict(db.execute("select name,id from sources"))
    new = matched = 0
    for s, items in entries.items():
        n_new = 0
        for name, u, hid in items:
            k = norm(name)
            if not k: continue
            bid = existing.get(k)
            if bid is None:
                db.execute("INSERT INTO benchmarks(name,url,category,hf_dataset_id) VALUES (?,?,?,?)", (name, u, cat(name), hid))
                bid = db.execute("select last_insert_rowid()").fetchone()[0]
                existing[k] = bid; new += 1; n_new += 1
            else:
                matched += 1
                if hid: db.execute("UPDATE benchmarks SET hf_dataset_id=COALESCE(hf_dataset_id,?) WHERE id=?", (hid, bid))
                db.execute("UPDATE benchmarks SET url=COALESCE(url,?) WHERE id=?", (u, bid))
            db.execute("INSERT OR IGNORE INTO benchmark_aliases VALUES (?,?,?)", (src[s], name, bid))
        print(f"{s}: {len(items)} entries, {n_new} new")
    db.commit()
    print("new benchmarks", new, "matched existing", matched, "total", db.execute("select count(*) from benchmarks").fetchone()[0])

if __name__ == "__main__":
    a = sys.argv
    main(a[1], int(a[a.index("--hf-limit") + 1]) if "--hf-limit" in a else 3000)
