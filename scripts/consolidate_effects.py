#!/usr/bin/env python3
"""Canonical concept names for the effects ledger: maps every distinct change name found by extract_effects.py (idea "c:...") to a registry idea slug
(only when the change IS that idea) or to one shared canonical technique name, so the same technique from different papers lands in one row.
Haiku, batches of 60 names with a lexical shortlist of registry ideas. Output library/_effects_concepts.json {nz(change): {key, name}}, cache library/_effects_concepts.raw.json.
Usage: .venv/bin/python -I scripts/consolidate_effects.py [--workers 3] [--limit N]"""
import sys, os, re, json, glob, argparse, threading
from concurrent.futures import ThreadPoolExecutor
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE); sys.path.insert(0, os.path.join(HERE, "pilot")); sys.path.insert(0, os.path.join(ROOT, "py"))
import extract_results as X
SYS = """You normalise names of research techniques. Input: numbered change names taken from ablation tables of different papers, and a shortlist of registry ideas (slug: name).
For each change output {"i":<n>,"slug":<registry slug or null>,"name":"<canonical name>"}.
slug: only when the change IS that registry idea (same technique, not merely related, not a parent topic, not a specific tuning of a different idea). Otherwise null.
name: the short canonical name the field uses (lowercase except acronyms/proper names, 1-5 words, no numbers of layers/steps/sizes, no paper-private labels), so that the same technique named differently in two papers gets the SAME name, e.g. "QK-norm", "multi-token prediction", "chain-of-thought prompting", "deduplication", "curriculum learning". If the change is a hyperparameter value or a one-off variant, name the technique family it belongs to ("learning rate warmup", "context length", "data mixture ratio").
Output ONLY JSON: {"v":[...]}"""
nz = lambda s: re.sub(r"[^a-z0-9]+", "", str(s or "").lower())
tok = lambda s: {w for w in re.findall(r"[a-z0-9]{3,}", str(s).lower())} - {"the", "and", "with", "for", "model", "models", "based", "using", "training"}


def main():
    ap = argparse.ArgumentParser(); ap.add_argument("--workers", type=int, default=3); ap.add_argument("--limit", type=int); a = ap.parse_args()
    lib = X.lib(); reg = X.registry(); import llm_claude, obs
    names = {}
    for f in glob.glob(os.path.join(lib, "arxiv", "*", "*", "extract", "effects.v1.json")):
        for r in json.load(open(f, encoding="utf-8"))["results"]:
            ch = r.get("concept") or r.get("idea_name") or ""
            if ch: names.setdefault(nz(ch), ch)
    inv = {}
    for s, i in reg.items():
        for w in tok(i["name"] + " " + " ".join(i.get("aliases") or [])): inv.setdefault(w, []).append(s)
    def short(ch):
        sc = {}
        for w in tok(ch):
            for s in inv.get(w, [])[:400]: sc[s] = sc.get(s, 0) + 1 / (1 + len(inv[w]) / 20)
        return [s for s, _ in sorted(sc.items(), key=lambda x: -x[1])[:6]]
    rawf = os.path.join(lib, "_effects_concepts.raw.json"); outf = os.path.join(lib, "_effects_concepts.json")
    cache = json.load(open(rawf)) if os.path.isfile(rawf) else {}
    todo = sorted(names.items())
    if a.limit: todo = todo[:a.limit]
    batches = [todo[b:b + 60] for b in range(0, len(todo), 60)]; lock = threading.Lock()
    run = obs.Run("effects-concepts", item="%d names" % len(todo), version="haiku", heartbeat=True); run.finish_at_exit()
    def one(batch):
        sl = []
        for _k, ch in batch:
            for s in short(ch):
                if s not in sl: sl.append(s)
        prompt = "Registry shortlist:\n" + "\n".join("%s: %s" % (s, reg[s]["name"]) for s in sl) + "\n\nChanges:\n" + "\n".join("%d. %s" % (i, ch) for i, (_k, ch) in enumerate(batch))
        ck = X.sha(SYS, prompt)
        if ck in cache: return batch, cache[ck]
        for _ in range(2):
            try:
                txt, u = llm_claude.chat(SYS, prompt, model="haiku", timeout=300)
                v = json.JSONDecoder().raw_decode(txt[txt.index("{"):])[0]["v"]
                with lock: cache[ck] = v; run.llm("claude-haiku", u.get("prompt_tokens", 0), u.get("completion_tokens", 0), usd=0)
                return batch, v
            except Exception: pass
        return batch, []
    out = json.load(open(outf)) if os.path.isfile(outf) else {}
    with ThreadPoolExecutor(a.workers) as ex:
        for batch, v in ex.map(one, batches):
            for x in v:
                try: k, ch = batch[int(x["i"])]
                except Exception: continue
                s = x.get("slug"); nm = X.ws(x.get("name"))[:60]
                if s and s in reg: out[k] = {"key": s, "name": reg[s]["name"]}
                elif nm: out[k] = {"key": "c:" + nz(nm)[:60], "name": nm}
    json.dump(cache, open(rawf, "w")); json.dump(out, open(outf, "w"), ensure_ascii=False, indent=0)
    n_reg = sum(1 for v in out.values() if not v["key"].startswith("c:"))
    print("names %d mapped %d (to registry %d), distinct keys %d" % (len(names), len(out), n_reg, len({v["key"] for v in out.values()})))
    run.metrics({"names": len(names), "mapped": len(out), "registry": n_reg}); run.end("ok")


if __name__ == "__main__": main()
