#!/usr/bin/env python3 -I
"""Sonnet audit of 40 random label values (stratified over fields): is the value correct and fully supported by the cited source text?
Reads live.dataset_card rows extracted by Haiku (+ a few step/registry rows), rebuilds the source context, asks Sonnet; writes data/datacards/verify.json
and obs eval 'datacard-label'. Max 2 concurrent claude -p.  .venv/bin/python -I py/datacard_verify.py [N=40]"""
import os, sys, json, random
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, obs, datacard_extract as X
from concurrent.futures import ThreadPoolExecutor
ROOT = X.ROOT
def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 40
    c = X._c(); random.seed(2026)
    rows = [dict(r) for r in c.execute("select k.dataset_id, d.name, k.field, k.value, k.kind, k.evidence, k.source_ref, k.extractor from dataset_card k join datasets d on d.id = k.dataset_id where k.extractor = 'haiku'")]
    by = {}
    for r in rows: by.setdefault(r["field"], []).append(r)
    pick = []
    fields = sorted(by)
    while len(pick) < min(n - 5, len(rows)):
        for f in fields:
            if by[f] and len(pick) < n - 5: pick.append(by[f].pop(random.randrange(len(by[f]))))
    sq = [dict(r) for r in c.execute("select k.dataset_id, d.name, k.field, k.value, k.kind, k.evidence, k.source_ref, k.extractor from dataset_card k join datasets d on d.id = k.dataset_id where k.extractor = 'sql' and k.field in ('dedup','filter_classifier','synthetic','languages','license_data') order by random() limit 5")]
    pick += sq
    def chk(r):
        ctx = X.context(c, r["dataset_id"])[0]
        p = ("You audit a dataset nutrition label. Dataset: %s. Field: %s. Label value: %r. Cited quote: %r.\nSource excerpts (paper chunks and HF card) for the dataset:\n%s\n\n"
             "Judge ONLY from the excerpts. Reply with one JSON object: {\"verdict\": \"correct\"|\"partly\"|\"wrong\"|\"cannot_tell\", \"why\": \"<=25 words\"}. correct = value is accurately stated by the source; partly = true but overstated/incomplete/mislabelled field; wrong = contradicted or unsupported."
             % (r["name"], r["field"], r["value"], r["evidence"], ctx[:9000]))
        try: j = X.parse(X.ask("sonnet", p))
        except Exception as e: j = {"verdict": "error", "why": str(e)[:80]}
        return dict(r, **j)
    with obs.run("eval", item="datacard-label") as run, ThreadPoolExecutor(2) as ex: out = list(ex.map(chk, pick))
    from collections import Counter
    cn = Counter(o.get("verdict") for o in out); print(cn)
    ok = sum(1 for o in out if o.get("verdict") == "correct"); dec = sum(1 for o in out if o.get("verdict") in ("correct", "partly", "wrong"))
    json.dump(out, open(os.path.join(ROOT, "data/datacards/verify.json"), "w"), ensure_ascii=False, indent=1)
    try: obs.eval_record("datacard-label", "sonnet-audit", "correct_rate", ok / max(1, dec), detail=json.dumps(cn))
    except Exception as e: print("obs", e)
    print("correct %d/%d decided of %d" % (ok, dec, len(out)))
if __name__ == "__main__": main()
