#!/usr/bin/env python3
"""Run methods + descriptive metadata for benchmarks from the harness repos themselves.
usage: python3 -I py/import_bench_harness.py registry.db <zipdir> [--inspect-pkg PATH]
  <zipdir> contains unpacked lm-evaluation-harness-main/, opencompass-main/, helm-main/  (curl -L codeload.github.com/<repo>/zip/refs/heads/main)
Fills benchmark_run_methods (harness, task id, dataset path, metrics, n_shot, url), benchmark_links (paper/homepage), benchmark_info
(description, arxiv, n_items) and, for inspect_evals, benchmark_specs details. Idempotent."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glob, json, os, re, pgdb, sys, urllib.request, concurrent.futures as cf
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from import_bench_meta import taxonomy

db = pgdb.connect(sys.argv[1]); db.execute("PRAGMA foreign_keys=ON")
Z = sys.argv[2]
INSPECT = next((a for a in sys.argv if a.startswith("--inspect-pkg=")), "--inspect-pkg=runs/.venv/lib/python3.14/site-packages/inspect_evals").split("=", 1)[1]
SRC = {n: i for i, n in db.execute("select id,name from sources")}
ARX = re.compile(r"arxiv\.org/(?:abs|pdf)/(\d{4}\.\d{4,5})")
alias = {}
for sid_name in ("bc_lm_eval", "bc_inspect", "bc_helm", "bc_opencompass", "bc_bigbench"):
    for a, b in db.execute("select alias,benchmark_id from benchmark_aliases where source_id=?", (SRC[sid_name],)): alias[(sid_name, a)] = b

def method(bid, harness, task, **kw):
    cols = ["benchmark_id", "harness", "task_id"] + list(kw)
    db.execute(f"INSERT OR REPLACE INTO benchmark_run_methods({','.join(cols)}) VALUES ({','.join('?'*len(cols))})", [bid, harness, task] + list(kw.values()))
def link(bid, kind, url, label, src):
    if url: db.execute("INSERT OR IGNORE INTO benchmark_links VALUES (?,?,?,?,?)", (bid, kind, url, label, SRC[src]))
def info(bid, src, description=None, arxiv=None, n_items=None, tax_blob=None, year=None):
    db.execute("INSERT OR IGNORE INTO benchmark_info(benchmark_id,info_source,updated_at) VALUES (?,?,date('now'))", (bid, src))
    db.execute("""UPDATE benchmark_info SET description=coalesce(description,?), arxiv_id=coalesce(arxiv_id,?), n_items=coalesce(n_items,?),
                  taxonomy=coalesce(taxonomy,?), year=coalesce(year,?), info_source=CASE WHEN info_source IS NULL THEN ? ELSE info_source END WHERE benchmark_id=?""",
               (description, arxiv, n_items, taxonomy(tax_blob) if tax_blob else None, year, src, bid))
    if arxiv: link(bid, "paper", f"https://arxiv.org/abs/{arxiv}", "arXiv", {"inspect_evals": "bc_inspect", "lm_eval_readme": "bc_lm_eval", "opencompass": "bc_opencompass", "helm": "bc_helm", "bigbench": "bc_bigbench"}[src])
clean = lambda t: re.sub(r"\s+", " ", t or "").strip()

# ---------- inspect_evals ----------
import yaml
GROUP = {"Knowledge": "knowledge", "Reasoning": "reasoning", "Mathematics": "math", "Coding": "coding", "Safeguards": "safety", "Agents": "agentic", "Assistants": "agentic",
         "Cybersecurity": "safety", "Multimodal": "multimodal_vision", "Scientific": "science", "Bias": "safety", "Personality": "safety", "Writing": "generation_quality"}
n = 0
for y in sorted(glob.glob(os.path.join(INSPECT, "*", "eval.yaml"))):
    d = os.path.basename(os.path.dirname(y)); bid = alias.get(("bc_inspect", d))
    if not bid: continue
    try: e = yaml.safe_load(open(y))
    except Exception: continue
    arx = (ARX.search(e.get("arxiv") or "") or [None, None])[1]
    tax = GROUP.get(e.get("group")) or None
    tasks = e.get("tasks") or [{"name": d}]
    ns = [t.get("dataset_samples") for t in tasks if t.get("dataset_samples")]
    for t in tasks:
        hb = t.get("human_baseline")
        method(bid, "inspect_evals", f"inspect_evals/{t['name']}", url=f"https://github.com/UkGovernmentBEIS/inspect_evals/tree/main/src/inspect_evals/{d}",
               config_path=f"inspect_evals/{d}/eval.yaml", needs_judge=None, source_id=SRC["bc_inspect"],
               notes=(f"title={e.get('title')}; version={e.get('version')}; group={e.get('group')}" + (f"; human_baseline={hb.get('metric')}:{hb.get('score')}" if isinstance(hb, dict) else "")))
    info(bid, "inspect_evals", clean(e.get("description"))[:600], arx, ns[0] if len(ns) == 1 else None, d + " " + (e.get("title") or ""))
    if tax: db.execute("UPDATE benchmark_info SET taxonomy=? WHERE benchmark_id=? AND info_source='inspect_evals'", (tax, bid))
    for a in e.get("external_assets") or []:
        if isinstance(a, dict) and a.get("source"): link(bid, "dataset", a["source"], a.get("type"), "bc_inspect")
    if e.get("arxiv"): link(bid, "paper", e["arxiv"], "paper", "bc_inspect")
    n += 1
print("inspect_evals cards:", n)

# ---------- lm-eval-harness ----------
root = glob.glob(os.path.join(Z, "lm", "lm-evaluation-harness-*", "lm_eval", "tasks"))[0]; n = 0
for fam in sorted(os.listdir(root)):
    p = os.path.join(root, fam); bid = alias.get(("bc_lm_eval", fam))
    if not bid or not os.path.isdir(p): continue
    ymls = glob.glob(os.path.join(p, "**", "*.yaml"), recursive=True)
    tasks, dpaths, otypes, metrics, shots = [], [], set(), set(), set()
    for f in ymls:
        t = open(f, errors="replace").read()
        m = re.search(r"^task:\s*([^\n#]+)", t, re.M)
        if m: tasks.append(m.group(1).strip().strip("'\""))
        for k, acc in (("dataset_path", dpaths),):
            m = re.search(rf"^{k}:\s*([^\n#]+)", t, re.M)
            if m: acc.append(m.group(1).strip().strip("'\""))
        m = re.search(r"^output_type:\s*(\w+)", t, re.M); otypes.add(m.group(1)) if m else None
        metrics.update(re.findall(r"-\s*metric:\s*(\w+)", t))
        m = re.search(r"^num_fewshot:\s*(\d+)", t, re.M); shots.add(int(m.group(1))) if m else None
    rd = ""
    rf = os.path.join(p, "README.md")
    if os.path.isfile(rf): rd = open(rf, errors="replace").read()
    arx = (ARX.search(rd) or [None, None])[1]
    hp = re.search(r"Homepage:\s*(https?://\S+)", rd); title = re.search(r"^#\s+(.+)", rd, re.M)
    abst = re.search(r"Abstract:\s*(.+?)(?:\n\s*\n|\Z)", rd, re.S) or re.search(r"\n\n([A-Z][^\n#`]{80,}?)(?:\n\n|\Z)", rd, re.S)
    desc = clean(abst.group(1))[:600] if abst else None
    method(bid, "lm-eval", fam, url=f"https://github.com/EleutherAI/lm-evaluation-harness/tree/main/lm_eval/tasks/{fam}", config_path=f"lm_eval/tasks/{fam}",
           n_shot=min(shots) if len(shots) == 1 else None, metrics=",".join(sorted(metrics))[:200] or None, output_type=",".join(sorted(otypes)) or None,
           dataset_path=dpaths[0] if dpaths else None, source_id=SRC["bc_lm_eval"], notes=f"{len(set(tasks))} task configs; e.g. {', '.join(sorted(set(tasks))[:4])}")
    info(bid, "lm_eval_readme", desc, arx, None, fam + " " + (title.group(1) if title else "") + " " + (desc or "")[:200])
    if hp: link(bid, "homepage", hp.group(1).rstrip(".,)"), "homepage", "bc_lm_eval")
    if dpaths and "/" in dpaths[0]: link(bid, "dataset", f"https://huggingface.co/datasets/{dpaths[0]}", "HF (lm-eval)", "bc_lm_eval")
    n += 1
print("lm-eval cards:", n)

# ---------- OpenCompass ----------
root = glob.glob(os.path.join(Z, "oc", "opencompass-*", "opencompass", "configs", "datasets"))[0]; n = 0
for ds in sorted(os.listdir(root)):
    p = os.path.join(root, ds); bid = alias.get(("bc_opencompass", ds))
    if not bid or not os.path.isdir(p): continue
    paths, evals, abbrs = set(), set(), set()
    for f in glob.glob(os.path.join(p, "*.py")):
        t = open(f, errors="replace").read()
        paths.update(re.findall(r"path\s*=\s*['\"]([^'\"]+)['\"]", t)); evals.update(re.findall(r"evaluator\s*=\s*dict\(type=(\w+)", t)); abbrs.update(re.findall(r"abbr\s*=\s*['\"]([^'\"]+)['\"]", t))
    pp = sorted(paths)
    method(bid, "opencompass", ds, url=f"https://github.com/open-compass/opencompass/tree/main/opencompass/configs/datasets/{ds}", config_path=f"opencompass/configs/datasets/{ds}",
           metrics=",".join(sorted(evals))[:200] or None, dataset_path=pp[0] if pp else None, source_id=SRC["bc_opencompass"], notes=f"abbr: {', '.join(sorted(abbrs)[:4])}")
    info(bid, "opencompass", None, None, None, ds)
    n += 1
print("opencompass cards:", n)

# ---------- HELM ----------
root = glob.glob(os.path.join(Z, "helm", "helm-*", "src", "helm", "benchmark", "scenarios"))[0]; n = 0
for f in sorted(glob.glob(os.path.join(root, "*_scenario.py"))):
    nm = os.path.basename(f)[:-len("_scenario.py")]; bid = alias.get(("bc_helm", nm))
    if not bid: continue
    t = open(f, errors="replace").read()
    doc = re.search(r'class \w+\(Scenario\):\s*(?:\"\"\"|\'\'\')(.+?)(?:\"\"\"|\'\'\')', t, re.S)
    desc = clean(doc.group(1))[:600] if doc else None
    arx = (ARX.search(t) or [None, None])[1]
    method(bid, "helm", nm, url=f"https://github.com/stanford-crfm/helm/blob/main/src/helm/benchmark/scenarios/{nm}_scenario.py", config_path=f"src/helm/benchmark/scenarios/{nm}_scenario.py", source_id=SRC["bc_helm"])
    info(bid, "helm", desc, arx, None, nm + " " + (desc or "")[:200]); n += 1
print("helm cards:", n)

# ---------- BIG-bench (task.json over raw GitHub) ----------
names = [(a, b) for (s, a), b in alias.items() if s == "bc_bigbench"]
def fetch(a):
    for fn in ("task.json",):
        try: return a, json.loads(urllib.request.urlopen(f"https://raw.githubusercontent.com/google/BIG-bench/main/bigbench/benchmark_tasks/{a}/{fn}", timeout=30).read())
        except Exception: pass
    return a, None
n = 0
with cf.ThreadPoolExecutor(12) as ex:
    for a, j in ex.map(lambda x: fetch(x[0]), names):
        bid = alias[("bc_bigbench", a)]
        method(bid, "bigbench", a, url=f"https://github.com/google/BIG-bench/tree/main/bigbench/benchmark_tasks/{a}", source_id=SRC["bc_bigbench"],
               metrics=",".join(j.get("metrics", []))[:200] if j else None, notes=("preferred_score=%s" % j.get("preferred_score")) if j else "no task.json (programmatic task)")
        if j:
            info(bid, "bigbench", clean(j.get("description"))[:600], None, len(j["examples"]) if isinstance(j.get("examples"), list) else None, a + " " + " ".join(j.get("keywords", [])) + " " + (j.get("description") or "")[:200]); n += 1
print("bigbench cards:", n)
db.commit()
for q in ("select harness,count(*) from benchmark_run_methods group by 1", "select count(*) from benchmark_info", "select count(*) from benchmark_links", "select kind,count(*) from benchmark_links group by 1"):
    print(q.split("from")[1].strip()[:40], db.execute(q).fetchall())
