"""Pilot: label every chunk of one parsed paper (type, summary, ideas, entities, evidence, intra-paper links). OpenCode Go, deepseek-v4.1-flash.
usage: python3 -I label.py <zoo dir> <arxiv id> <out.json>"""
import json, os, sys, uuid, urllib.request, csv, time, concurrent.futures as cf
ZOO, AX, OUT = sys.argv[1:4]
env = dict(l.strip().split("=", 1) for l in open(os.path.join(ZOO, "secrets/env")) if "=" in l and not l.startswith("#"))
KEY = env["OPENCODE_GO_API_KEY"]; SESSION = str(uuid.uuid4())
d = json.load(open(os.path.join(ZOO, "library/arxiv", AX.split(".")[0], AX, "parsed/doc.json")))
ideas = [r["slug"] + " (" + r["name"] + ")" for r in csv.DictReader(open(os.path.join(ZOO, "seeds/ideas.csv")))]
ideas += [r["value"] + " (" + r["title"] + ")" for r in csv.DictReader(open(os.path.join(ZOO, "seeds/arch_concepts.csv")))]
TYPES = "motivation|background|related_work|contribution|method|design_choice|hyperparameter|data|infrastructure|experiment_setup|result|ablation|finding|comparison|limitation|future_work|safety|other"
SYS = f"""You annotate a research paper chunk by chunk so a reader can navigate it as a graph of ideas.
For EVERY chunk given (anchor in brackets), return one object. Output ONLY a JSON object: {{"chunks":[...]}}.
Object fields:
- "anchor": as given.
- "type": one of {TYPES}.
- "summary": plain language, <= 20 words, what this chunk says (for a non-expert).
- "ideas": [{{"slug": kebab-case id, reuse a KNOWN IDEA slug when it is the same idea, else a new short one, "name": short name, "rel": proposes|uses|adopts_from|compares|evidence_for|evidence_against|replaces|motivates|mentions}}]. Only ideas really discussed, not every word.
- "entities": [{{"kind": model|dataset|benchmark|hardware|software, "name": ...}}].
- "evidence": only if the chunk reports a measured number: [{{"claim": short, "metric": ..., "value": number or string, "baseline": what it is compared to or null, "delta": number or null, "scale": model size / tokens / compute if stated, "idea": slug it supports or refutes}}].
- "links": [{{"to": anchor of another chunk in this paper, "rel": supports|details|explains|motivated_by|contradicts|uses_result_of}}] for real dependencies only (a result supporting a design choice, a table detailing a paragraph).
- "weight": 0 boilerplate, 1 minor, 2 useful, 3 key point of the paper.
KNOWN IDEAS (slug (name)): {"; ".join(ideas)}"""
def call(batch):
    body = "\n\n".join(f"[{c['anchor']}] ({c['kind']}, section: {c.get('section') or '-'})\n{c['text']}" for c in batch)
    req = {"model": "deepseek-v4.1-flash", "messages": [{"role": "system", "content": SYS}, {"role": "user", "content": f"Paper: {d['title']}\nAll anchors in the paper: {', '.join(c['anchor'] for c in d['chunks'])}\n\nChunks:\n\n{body}"}],
           "max_tokens": 32000, "temperature": 0.1}
    for attempt in range(3):
        try:
            r = urllib.request.urlopen(urllib.request.Request("https://opencode.ai/zen/go/v1/chat/completions", json.dumps(req).encode(),
                {"content-type": "application/json", "authorization": "Bearer " + KEY, "x-opencode-session": SESSION, "user-agent": "zoo-paper-extract/0.1"}), timeout=600)
            j = json.load(r); txt = j["choices"][0]["message"]["content"]
            txt = txt[txt.find("{"): txt.rfind("}") + 1]
            return json.loads(txt)["chunks"], j.get("usage", {})
        except Exception as e:
            err = e; time.sleep(5)
    raise err
chunks = [c for c in d["chunks"]]
batches, cur, n = [], [], 0
for c in chunks:
    if cur and n + len(c["text"]) > 14000: batches.append(cur); cur, n = [], 0
    cur.append(c); n += len(c["text"])
if cur: batches.append(cur)
print(len(chunks), "chunks in", len(batches), "requests", flush=True)
out, usage = {}, []
with cf.ThreadPoolExecutor(4) as ex:
    for res, u in ex.map(call, batches):
        usage.append(u)
        for o in res: out[o.get("anchor")] = o
cites = {}
bib = {b["key"]: b for b in d["bib"]}
for ci in d["cites"]: cites.setdefault(ci["anchor"], []).append({"key": ci["key"], "arxiv": bib.get(ci["key"], {}).get("arxiv_id"), "title": bib.get(ci["key"], {}).get("title")})
res = {"paper": AX, "title": d["title"], "chunks": [dict(c, label=out.get(c["anchor"]), cites=cites.get(c["anchor"], [])) for c in chunks],
       "usage": usage, "missing": [c["anchor"] for c in chunks if c["anchor"] not in out]}
json.dump(res, open(OUT, "w"), indent=1)
tok = sum(u.get("prompt_tokens", 0) for u in usage), sum(u.get("completion_tokens", 0) for u in usage)
cost = sum((u.get("cost") or 0) for u in usage)
print("labelled", len(out), "missing", len(res["missing"]), "tokens in/out", tok, "cost", cost)
