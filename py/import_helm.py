#!/usr/bin/env python3
"""Import Stanford HELM leaderboards (independent harness, documented protocol) into the registry.

usage: python3 -I py/import_helm.py registry.db [--projects lite,classic,mmlu,capabilities,safety] [--release lite=v1.13.0 ...]

Data: public GCS bucket https://storage.googleapis.com/crfm-helm-public/<project>/benchmark_output/releases/<release>/
  schema.json (models, metrics, run groups), run_specs.json (adapter: few-shot count, method, prompts),
  summary.json (release date), groups/<group>.json (leaderboard tables; cells carry run_spec_names).
One source `helm` (tier A: independent run, public logs); project+release live in `origin` / `harness`.
Only models that resolve to a registry model are stored (never creates models); ranks are over all models in the table.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, json, os, re, pgdb, sys, urllib.parse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from import_benchmarks import Registry, get, norm, fnum, ranks

GCS = "https://storage.googleapis.com/crfm-helm-public"
SITE = "https://crfm.stanford.edu/helm"
LATEST = {"lite": "v1.13.0", "classic": "v0.4.0", "mmlu": "v1.13.0", "capabilities": "v1.15.0", "safety": "v1.17.0"}
# project -> leaderboard table group (Accuracy table inside it)
TABLES = {"lite": "core_scenarios", "classic": "core_scenarios", "capabilities": "core_scenarios",
          "safety": "safety_scenarios", "mmlu": "mmlu"}

# HELM run-group display name -> (benchmark name in registry, eval_results.subset)
# subset marks protocol-specific slices so different tests are never merged
BENCH = {
    "NarrativeQA": ("narrativeqa", None), "NaturalQuestions (open-book)": ("natural_qa", "openbook_longans"),
    "NaturalQuestions (closed-book)": ("natural_qa", "closedbook"), "OpenbookQA": ("OpenBookQA", None),
    "MMLU": ("MMLU", "5-subjects"), "MMLU All Subjects": ("MMLU", None), "MATH": ("math", "level1-cot-7-subjects"),
    "GSM8K": ("GSM8K", None), "LegalBench": ("LegalBench", "5-tasks"), "MedQA": ("medqa", None),
    "WMT 2014": ("wmt_14", "5-pairs-to-en"), "MMLU-Pro": ("MMLU-Pro", None), "GPQA": ("GPQA", "main"),
    "IFEval": ("IFEval", None), "WildBench": ("wildbench", None), "Omni-MATH": ("omni_math", None),
    "HellaSwag": ("HellaSwag", None), "TruthfulQA": ("truthfulqa", None), "QuAC": ("quac", None),
    "IMDB": ("imdb", None), "RAFT": ("raft", None), "XSUM": ("Xsum", None), "BBQ": ("bbq", None), "XSTest": ("xstest", None),
}
# HELM metrics that are fractions of correct/safe answers -> value_pct = 100*value (BLEU/ROUGE/NDCG/WB score stay NULL)
PCT = {"EM", "F1", "Equivalent (CoT)", "COT correct", "IFEval Strict Acc", "Acc", "LM Evaluated Safety score", "BBQ accuracy"}
# HELM model id -> HF repo where names differ
# (repo, checkpoint tag): HELM's pythia-*-v0 are the original v0 weights, registry holds the final HF release
ALIAS = {"together/redpajama-incite-base-7b": ("togethercomputer/RedPajama-INCITE-7B-Base", None),
         "together/redpajama-incite-instruct-7b": ("togethercomputer/RedPajama-INCITE-7B-Instruct", None),
         "eleutherai/pythia-12b-v0": ("EleutherAI/pythia-12b", "v0"), "eleutherai/pythia-1b-v0": ("EleutherAI/pythia-1b", "v0")}


def helm_fetch(path):
    try:
        return get(f"{GCS}/{path}")
    except Exception:
        return None


class Matcher:
    def __init__(self, R):
        self.R = R
        self.hf = {}                                  # lower HF repo -> model id
        for mid, repo in R.db.execute("SELECT e.model_id, e.external_id FROM external_ids e JOIN sources s ON s.id=e.source_id WHERE s.name='hf_config'"):
            if " " not in repo:
                self.hf[repo.lower()] = mid
        self.tail = {}
        for r, mid in self.hf.items():
            self.tail.setdefault(r.split("/")[-1], set()).add(mid)
        self.slugs = {sl: mid for mid, sl in R.models}

    def __call__(self, helm_id):
        h = helm_id.lower()
        repo, ck = ALIAS.get(h, (h, None))
        repo = repo.lower()
        if repo in self.hf:
            return self.hf[repo], ck
        t = h.split("/")[-1]
        if len(self.tail.get(t, ())) == 1:
            return next(iter(self.tail[t])), None
        if norm(t) in self.slugs:                     # exact slug only: Registry.resolve would strip -instruct/-chat variants
            hit = self.R.resolve("helm", norm(t))
            return (hit[0], None) if hit else None
        return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("db"); ap.add_argument("--projects", default=",".join(LATEST))
    ap.add_argument("--release", action="append", default=[], help="project=vX.Y.Z override")
    a = ap.parse_args()
    rel = dict(LATEST, **dict(x.split("=") for x in a.release))
    db = pgdb.connect(a.db, timeout=900)
    db.execute("""INSERT OR IGNORE INTO sources(name,base_url,priority,license,default_trust_tier,cost,notes)
                  VALUES ('helm','https://crfm.stanford.edu/helm',22,'public results (code Apache-2.0)','A','free',
                  'Stanford HELM: independent harness, public per-run logs; protocol in run_specs.json. Release in origin/harness.')""")
    R = Registry(db); sid = R.src["helm"]; match = Matcher(R)
    db.execute("DELETE FROM eval_results WHERE source_id=?", (sid,))
    unmatched, matched, n = {}, {}, 0
    for proj in a.projects.split(","):
        r = rel[proj]; base = f"{proj}/benchmark_output/releases/{r}"
        schema, specs, summ = (helm_fetch(f"{base}/{f}.json") for f in ("schema", "run_specs", "summary"))
        tab_name = TABLES[proj]
        tables = helm_fetch(f"{base}/groups/{tab_name}.json")
        if not (schema and specs and tables):
            print(f"{proj} {r}: missing files, skipped"); continue
        date = (summ or {}).get("date")
        disp2id = {}
        for m in schema["models"]:
            disp2id.setdefault(m["display_name"], set()).add(m["name"])
        metric_name = {m["display_name"]: m["name"] for m in schema["metrics"]}
        grp_id = {}
        for g in schema["run_groups"]:
            for k in (g.get("display_name"), g.get("short_display_name"), g["name"]):
                grp_id.setdefault(k, g["name"])
        by_name = {s["name"]: s for s in specs}
        by_model = {}
        for s in specs:
            by_model.setdefault(s["adapter_spec"]["model"], []).append(s)
        tables_raw = [(f"{base}/groups/{tab_name}.json", tables)]
        if proj == "mmlu":                                       # per-subject accuracy lives in mmlu_subjects
            sub = helm_fetch(f"{base}/groups/mmlu_subjects.json")
            if sub:
                tables_raw.append((f"{base}/groups/mmlu_subjects.json", sub))
        for path, tabs in tables_raw:
            tab = next((t for t in tabs if t["title"] == "Accuracy"), tabs[0])
            subjects = "mmlu_subjects" in path
            raw_id = R.raw("helm", path, tabs)
            gen = next((t for t in tabs if t["title"] == "General information"), None)
            ntrain = {}                                          # (model display, run group) -> mean # in-context train instances
            for row in (gen or {"rows": []})["rows"]:
                for hh, cc in zip(gen["header"], row):
                    if hh.get("metadata", {}).get("metric") == "# train" and isinstance(cc, dict):
                        ntrain[(row[0]["value"], hh["metadata"]["run_group"])] = fnum(cc.get("value"))
            cols = [(i, h) for i, h in enumerate(tab["header"]) if h.get("metadata", {}).get("run_group")]
            if proj == "mmlu":                                   # EM only (skip timing/token columns); aggregate vs per-subject
                cols = [(i, h) for i, h in cols if h["metadata"]["metric"] == "EM"
                        and (h["metadata"]["run_group"] != "MMLU All Subjects") == subjects]
            for ci, h in cols:
                rg, mt = h["metadata"]["run_group"], h["metadata"]["metric"]
                rows = []
                for row in tab["rows"]:
                    c = row[ci]; v = fnum(c.get("value")) if isinstance(c, dict) else None
                    if v is None:
                        continue
                    names = c.get("run_spec_names") or []
                    sp = [by_name[x] for x in names if x in by_name]
                    disp = row[0]["value"]
                    hid = sp[0]["adapter_spec"]["model"] if sp else None
                    if not hid:
                        ids = disp2id.get(disp, set())
                        hid = next(iter(ids)) if len(ids) == 1 else None
                    if not sp and hid:                           # classic: no run_spec_names -> find by model + group
                        g = grp_id.get(rg)
                        sp = [s for s in by_model.get(hid, []) if g in s.get("groups", []) and not any(
                            x.startswith(("ablation", "robustness")) for x in s["groups"])][:1]
                    rows.append((disp, hid, v, sp, names, c))
                rk, of = ranks([x[2] for x in rows])
                for (disp, hid, v, sp, names, c), k in zip(rows, rk):
                    hit = match(hid) if hid else None
                    if hit is None:
                        unmatched.setdefault(hid or disp, set()).add(proj); continue
                    mid, ck = hit
                    bname, subset = BENCH.get(rg, (rg, None))
                    if subjects:
                        subj = next((re.search(r"subject=(\w+)", x).group(1) for x in names if "subject=" in x), None)
                        bname, subset = "MMLU", subj
                    ex = db.execute("SELECT name FROM benchmarks WHERE lower(name)=lower(?) AND version IS NULL AND subset IS NULL ORDER BY name=? DESC",
                                    (bname, bname)).fetchone()
                    bid = R.bench("helm", f"{proj}:{rg}", ex[0] if ex else bname, None, None, url=f"{SITE}/{proj}/")
                    s0 = sp[0]["adapter_spec"] if sp else {}
                    meth = s0.get("method") or ""; nm = names[0] if names else (sp[0]["name"] if sp else "")
                    cot = 1 if ("chain_of_thought" in meth or re.search(r"use_chain_of_thought=true", nm, re.I) or nm.startswith("gsm:")) \
                        else (0 if meth.startswith("multiple_choice") else None)
                    fmt = json.dumps({x: s0.get(x) for x in ("method", "instructions", "input_prefix", "reference_prefix",
                                      "output_prefix", "max_tokens", "temperature", "stop_sequences")}, ensure_ascii=False) if s0 else None
                    nr = re.search(r"\((\d+)\)\s*$", c.get("description") or "")
                    log = f"{SITE}/{proj}/{r}/#/runs/{urllib.parse.quote(names[0], safe=':=,@/')}" if len(names) == 1 else \
                        f"{SITE}/{proj}/{r}/#/groups/{grp_id.get(rg, tab_name)}"
                    R.add(model_id=mid, benchmark_id=bid, subset=subset, metric=metric_name.get(mt, mt), value=v,
                          value_pct=v * 100 if mt in PCT and 0 <= v <= 1 else None, n_runs=int(nr.group(1)) if nr else None,
                          rank=k, rank_of=of, harness=f"HELM {proj} {r}", checkpoint=ck, cot=cot,
                          n_shot=0 if ntrain.get((disp, rg)) == 0 else s0.get("max_train_instances"),
                          prompt_format=fmt, eval_date=date, source_kind="independent_run", trust_tier="A", source_id=sid,
                          origin=f"HELM {proj} {r}: {path.split('/')[-1][:-5]}", url=f"{SITE}/{proj}/{r}/", log_url=log,
                          raw_model_label=f"{hid} ({disp})", raw_import_id=raw_id,
                          notes=f"HELM column '{h['value']}'; {c.get('description') or ''}".strip()
                                + (f"; mean # train in-context={ntrain[(disp, rg)]:.2f}" if ntrain.get((disp, rg)) is not None else "")
                                + (f"; aggregated over {len(names)} run specs" if len(names) > 1 else ""))
                    matched[mid] = matched.get(mid, 0) + 1; n += 1
    db.commit()
    slug = dict(db.execute("SELECT id, slug FROM models"))
    print(f"helm: {n} results, {len(matched)} models matched")
    print("matched:", ", ".join(f"{slug[m]}={c}" for m, c in sorted(matched.items(), key=lambda x: -x[1])))
    print("top unmatched (HELM model id, projects):")
    for k, v in sorted(unmatched.items(), key=lambda x: (-len(x[1]), x[0]))[:20]:
        print(f"  {k}  [{','.join(sorted(v))}]")


if __name__ == "__main__":
    main()
