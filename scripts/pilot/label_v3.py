"""Pilot v3: label every chunk of one parsed paper with CONCEPTS and CLAIMS, grounded and deduplicated.
usage (mop's classifier venv has onnxruntime + tokenizers + numpy):
  ~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python scripts/pilot/label_v3.py <zoo dir> <arxiv id> [out.json]
Changes vs v2 (label_v2.py):
 - concepts are coarse (the level of a survey heading or glossary entry: "global deduplication", not "per-dump MinHash with 112
   hashes"); paper-specific settings go into the concept's "variant" field instead of minting a new idea;
 - findings are CLAIMS about concepts, not ideas: {about, vs, direction, outcome, conditions, basis, numbers, quote}. Claims about
   the same concept from different papers line up, so agreement and contradiction can be read off (py/ideas_api.py);
 - claim targets (about / vs) are resolved with the same machinery as concepts (registry pick, name match, pairwise LLM judge).
Output library/arxiv/<yymm>/<id>/extract/paragraphs.v3.json; registry scripts/pilot/ideas_registry.json (v2's is kept as
ideas_registry.v2.json)."""
import csv, json, os, re, sys, time, uuid, urllib.request, concurrent.futures as cf
import numpy as np, onnxruntime as ort
from tokenizers import Tokenizer

ZOO, AX = sys.argv[1], sys.argv[2]
OUT = sys.argv[3] if len(sys.argv) > 3 else os.path.join(ZOO, "library/arxiv", AX.split(".")[0], AX, "extract/paragraphs.v3.json")
REG = os.environ.get("REG_PATH") or os.path.join(ZOO, "scripts/pilot/ideas_registry.json")
MATCH_K = int(os.environ.get("MATCH_K", "4")); MATCH_FLOOR = float(os.environ.get("MATCH_FLOOR", "0.85"))   # candidate pre-filter for the pairwise judge (measured on tests/ideas/gold_pairs.csv by eval_linking.py)
LEX_JACCARD = float(os.environ.get("LEX_JACCARD", "0.5"))   # plus every node whose name shares >= this fraction of content words
JUDGE_LOG = os.path.join(ZOO, "scripts/pilot/judge_log.jsonl")   # every pairwise decision, so eval_linking.py can score the judge without calling it
EMB_CACHE = os.path.join(ZOO, "scripts/pilot/emb_cache.npz")
E5 = os.path.expanduser("~/disk/sloppylab/mop/classifiers/v2/emb/e5s")
MODEL = "deepseek-v4.1-flash"
PROMPT_VERSION = "v3.2"   # bump with every SYS change; stored as out["prompt"] so labels from different prompts are never mixed silently

# ---------- embeddings (multilingual-e5-small int8, CPU) ----------
tok = Tokenizer.from_file(f"{E5}/tokenizer.json"); tok.enable_truncation(512); tok.enable_padding(pad_id=1, pad_token="<pad>")
so = ort.SessionOptions(); so.intra_op_num_threads = 8
sess = ort.InferenceSession(f"{E5}/onnx/model_int8.onnx", so, providers=["CPUExecutionProvider"])
INP = [i.name for i in sess.get_inputs()]


import hashlib
_EC = {}   # sha1(prefix+text) -> vector, persisted so every registry entry is embedded once
if os.path.exists(EMB_CACHE):
    _z = np.load(EMB_CACHE); _EC = dict(zip(_z["k"].tolist(), _z["v"]))
def embed(texts, prefix="query: "):
    if not texts: return np.zeros((0, 384), np.float32)
    ks = [hashlib.sha1((prefix + t).encode()).hexdigest() for t in texts]; todo = [i for i, k in enumerate(ks) if k not in _EC]
    if todo:
        for i, v in zip(todo, _embed_raw([texts[i] for i in todo], prefix)): _EC[ks[i]] = v
        np.savez(EMB_CACHE, k=np.array(list(_EC)), v=np.stack(list(_EC.values())))
    return np.stack([_EC[k] for k in ks])
def _embed_raw(texts, prefix):
    enc = [tok.encode(prefix + t) for t in texts]; out = np.zeros((len(texts), 384), np.float32)
    for i in range(0, len(texts), 16):
        b = enc[i:i + 16]; L = max(len(e.ids) for e in b)
        ids = np.ones((len(b), L), np.int64); am = np.zeros((len(b), L), np.int64)
        for r, e in enumerate(b): ids[r, :len(e.ids)] = e.ids; am[r, :len(e.ids)] = 1
        feed = {"input_ids": ids, "attention_mask": am}
        if "token_type_ids" in INP: feed["token_type_ids"] = np.zeros_like(ids)
        h = sess.run(None, feed)[0]; m = am[..., None]; v = (h * m).sum(1) / m.sum(1)
        out[i:i + len(b)] = v / np.linalg.norm(v, axis=1, keepdims=True)
    return out


# ---------- text helpers ----------
def norm(s): return " ".join(re.sub(r"[^a-z0-9]+", " ", (s or "").lower()).split())
def quote_ok(q, text):
    q = norm(q); return len(q) >= 8 and q in norm(text)
def first_ok(fw, text):
    a, b = norm(fw).split()[:4], norm(text).split()[:4]
    return bool(a) and a == b[:len(a)]
SPELL = [("optimisation", "optimization"), ("normalisation", "normalization"), ("regularisation", "regularization"), ("tokeniser", "tokenizer")]
GENERIC = {"model", "models", "method", "methods", "approach", "technique", "techniques", "framework", "algorithm", "strategy"}
def name_key(n):
    n = (n or "").lower()
    for a, b in SPELL: n = n.replace(a, b)
    n = re.sub(r"\([^)]*\)", " ", n)            # drop "(DPO)"
    w = [x for x in norm(n).split() if x not in ("the", "a", "an")]
    while len(w) > 1 and w[-1] in GENERIC: w.pop()   # "mixture of experts model" == "mixture of experts"
    if w and len(w[-1]) > 3 and w[-1].endswith("s") and not w[-1].endswith(("ss", "us", "is")): w[-1] = w[-1][:-1]   # plural
    return " ".join(w)
STOPW = {"the", "a", "an", "of", "for", "and", "in", "to", "with", "via", "by", "on", "based"}
def _stem(t): return t[:-1] if len(t) > 3 and t.endswith("s") and not t.endswith(("ss", "us", "is")) else t
def toks(n):
    """content words of a name: lower-case, spelling unified, plural-free, without stop words and generic words ("model", "method", ...)"""
    n = (n or "").lower()
    for a, b in SPELL: n = n.replace(a, b)
    n = re.sub(r"\([^)]*\)", " ", n)
    return frozenset(_stem(t) for t in norm(n).split() if t not in STOPW and t not in GENERIC)
def match_key(n): return " ".join(sorted(toks(n))) or name_key(n)   # order-free: "human-agent interaction" == "human interaction agent"
def acronym(n):
    m = re.search(r"\(([A-Za-z0-9\-]{2,10})\)", n or "")
    return m.group(1).lower() if m else None

# ---------- idea registry ----------
def load_registry():
    if os.path.exists(REG): return json.load(open(REG))
    R = []
    for r in csv.DictReader(open(os.path.join(ZOO, "seeds/ideas.csv"))):
        R.append({"slug": r["slug"], "name": r["name"], "aliases": [a for a in (r.get("aliases") or "").split("|") if a], "definition": r.get("summary") or "",
                  "parent": r.get("parent_slug") or None, "status": "seed", "papers": []})
    seen = {x["slug"] for x in R}
    names = {name_key(x["name"]) for x in R}
    for r in csv.DictReader(open(os.path.join(ZOO, "seeds/arch_concepts.csv"))):
        s = "arch-" + re.sub(r"[^a-z0-9]+", "-", (r["facet"] + "-" + r["value"]).lower()).strip("-")
        if s in seen or name_key(r["title"]) in names: continue   # same concept already seeded from ideas.csv
        R.append({"slug": s, "name": r["title"], "aliases": [a for a in (r.get("aka") or "").split("|") if a] + [r["value"]], "definition": (r.get("summary") or "")[:300],
                  "parent": None, "status": "seed", "papers": []}); seen.add(s)
    return R
REGISTRY = load_registry()
def rtext(x): return x["name"] + (": " + x["definition"] if x.get("definition") else "")
REMB = embed([rtext(x) for x in REGISTRY])   # symmetric ("query: " on both sides) for idea-to-idea similarity
def reindex():
    global REMB; REMB = embed([rtext(x) for x in REGISTRY])
def by_key():
    K = {}
    for x in REGISTRY:
        for n in [x["name"], x["slug"].replace("-", " ")] + x.get("aliases", []):
            if match_key(n): K.setdefault(match_key(n), x["slug"])
        a = acronym(x["name"])
        if a: K.setdefault(a, x["slug"])
    return K

# ---------- LLM ----------
env = dict(l.strip().split("=", 1) for l in open(os.path.join(ZOO, "secrets/env")) if "=" in l and not l.startswith("#"))
KEY, SESSION = env.get("OPENCODE_GO_API_KEY"), str(uuid.uuid4()); USAGE = []; FAILED = []
sys.path.insert(0, os.path.join(ZOO, "py")); import obs   # pipeline observability: run per paper, LLM spend vs caps (data/obs.db, docs/OBSERVABILITY.md)
RUN = obs.Run("label" if os.environ.get("LABEL_ONLY") or not os.environ.get("REUSE") else "resolve", item=AX, version="v3", batch=os.environ.get("OBS_BATCH"),
              params={"cmd": ("LABEL_ONLY=1 " if os.environ.get("LABEL_ONLY") else "REUSE=1 " if os.environ.get("REUSE") else "") + "scripts/pilot/label_v3.py . " + AX, "model": ("claude-" + os.environ.get("ZOO_CLAUDE_MODEL", "haiku")) if os.environ.get("ZOO_LLM", "claude") == "claude" else MODEL, "reasoning": os.environ.get("REASONING")})
RUN.finish_at_exit()
sys.path.insert(0, os.path.join(ZOO, "scripts/pilot")); import llm_claude
BACKEND = os.environ.get("ZOO_LLM", "claude")   # claude = Claude Code CLI on the subscription (haiku; ZOO_CLAUDE_MODEL=sonnet); opencode = DeepSeek via OpenCode Go
def llm(system, user, max_tokens=16000, **extra):
    if BACKEND == "claude":
        err = None
        for _ in range(3):
            try:
                t, u = llm_claude.chat(system, user); USAGE.append(u); obs.llm("claude-" + u["model"], u["prompt_tokens"], u["completion_tokens"], usd=0)
                if "{" not in t: raise ValueError("no JSON in reply (%d chars)" % len(t))
                return json.loads(t[t.find("{"): t.rfind("}") + 1])
            except Exception as e: err = e; print("  llm retry:", str(e)[:200], flush=True); time.sleep(3)
        print("  llm FAILED:", str(err)[:200], flush=True); FAILED.append(str(err)[:200]); return {}
    req = {"model": MODEL, "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}], "max_tokens": max_tokens, "temperature": 0.1, **extra}
    err = None; obs.check_budget((len(system) + len(user)) / 3.5 * 0.15e-6 + 8000 * 0.6e-6)   # raises BudgetExceeded (not retried) before a call that would cross a cap
    for _ in range(3):
        try:
            r = urllib.request.urlopen(urllib.request.Request("https://opencode.ai/zen/go/v1/chat/completions", json.dumps(req).encode(),
                {"content-type": "application/json", "authorization": "Bearer " + KEY, "x-opencode-session": SESSION, "user-agent": "zoo-paper-extract/0.2"}), timeout=600)
            j = json.load(r); USAGE.append(j.get("usage", {})); u = USAGE[-1]; obs.llm(MODEL, u.get("prompt_tokens", 0), u.get("completion_tokens", 0), usd=(u.get("opencode") or {}).get("list_cost")); t = j["choices"][0]["message"].get("content") or ""
            fin = j["choices"][0].get("finish_reason")
            if "{" not in t: raise ValueError(f"no JSON in reply (finish={fin}, {len(t)} chars, usage={j.get('usage')})")
            return json.loads(t[t.find("{"): t.rfind("}") + 1])
        except Exception as e:
            err = e; print("  llm retry:", str(e)[:200], flush=True); time.sleep(4)
    print("  llm FAILED:", str(err)[:200], flush=True); FAILED.append(str(err)[:200]); return {}

TYPES = "motivation|background|related_work|contribution|method|design_choice|hyperparameter|data|infrastructure|experiment_setup|result|ablation|finding|comparison|limitation|future_work|safety|other"
SYS = f"""You annotate ONE section of a research paper, chunk by chunk, for a knowledge graph of CONCEPTS and CLAIMS.
Be literal: describe only what THIS chunk's text says. Never use outside knowledge about the paper or its authors.
Return ONLY JSON: {{"chunks":[...]}} with one object per chunk given, in the same order:
- "anchor": as given in brackets.
- "first_words": the first 5 words of the chunk text, copied exactly.
- "type": one of {TYPES}.
- "summary": <= 25 words, plain language, ONLY facts stated in this chunk (numbers included when they are the point).
- "quote": a verbatim span (8-30 words) from this chunk that best supports the summary.
- "weight": 0 boilerplate, 1 minor, 2 useful, 3 key point of the whole paper.
- "entities": benchmarks, datasets, models, hardware, software named in the chunk: [{{"kind": benchmark|dataset|model|hardware|software, "name"}}].
- "concepts": at most 3. A CONCEPT is a reusable technique, architecture component, design choice, training / data / alignment /
  evaluation method that another paper could adopt or test. Name it at the level of a survey section or glossary entry
  ("global deduplication", "MinHash deduplication", "grouped-query attention", "compute-optimal scaling"), never with this paper's
  parameters or wording ("MinHash with 112 hashes in 14 buckets" is concept "MinHash deduplication" with that variant).
  NOT concepts: findings or results (those are claims), "a study / ablation of X" (the concept is X), benchmarks, datasets, models,
  hardware, the paper's own numbers, generic words ("evaluation", "performance", "open release").
  Prefer a CANDIDATE slug whenever it is the same concept, even if this paper uses a different variant of it.
  Each: {{"ref": slug from CANDIDATE CONCEPTS or "NEW", "name": canonical name, "definition": one neutral sentence (only when NEW),
    "variant": this paper's specific setting or null,
    "rel": proposes (ONLY if the chunk explicitly claims it is new: "we propose/introduce/present") | uses (an existing method applied; NEVER when the chunk says "we propose/introduce/present/design": that is proposes) | adopts_from (taken from a named
           prior work) | compares | replaces (used instead of an alternative) | mentions,
    "quote": verbatim span from this chunk naming or describing it}}.
- "claims": what the chunk says WORKS or DOES NOT WORK, as reusable statements about concepts. Only claims stated in this chunk:
  measured results, conclusions, and also cited claims ("prior work found ...", basis cited).
  NO claim (return "claims": []) from: future work or hypotheses ("future studies should examine whether ...", "could / may help");
  prompt or instruction templates and text addressed to an agent; definitions of datasets, metrics, tools or methods and method descriptions
  ("the tool can select patches that ..."); background or motivation sentences ("the full benchmark is costly"); logs, tool output, code.
  Such chunks also get no concepts when they only contain tool output, a log line, a prompt placeholder like {{severity_instruction}}, or a code signature.
  A concept must be named or described by the chunk itself, never inferred from neighbouring text.
  GROUNDING: every concept name, "about" and "vs" must be a thing this chunk's own words name or describe; do not add scope, setting or detail
  ("long-horizon", "agentic", a method name) that appears only elsewhere in the paper. A result of a MODEL or SYSTEM is about that model/system's
  approach, never about the evaluation method (judge, benchmark, metric) used to measure it; if the chunk names no reusable approach, give "claims": [].
  If the quote does not contain the claim's subject, the claim is wrong: pick another quote or drop it.
  "basis": a ranking, comparison, agreement or difference this chunk reports from this paper's own experiments is measured even without a digit
  (e.g. "humans and the judge rank X identically", "the model struggles on Y in our runs"); asserted is only for unsupported opinion. Otherwise measured ONLY when the quote itself has a number or a table cell; a qualitative remark about this paper's own runs is asserted;
  anecdotes and single examples are asserted. "direction" is the effect on the "about" concept's outcome ("agents fail to find the root cause"
  is negative about the agent, not positive about root-cause analysis). Do not write "for every / all X" unless every case in the chunk supports it.
  "vs" is the alternative the chunk compares against; it may be a paraphrase of the chunk's wording, but null when the chunk names none. Each:
  {{"claim": one general sentence another paper could confirm or contradict (no "we", no paper name),
    "about": the concept the claim is about (slug from CANDIDATE CONCEPTS, or a concept name; use the same name as in "concepts" when it is there),
    "vs": the alternative concept it is compared against (slug or name), or null,
    "direction": positive (about helps the outcome / beats vs) | negative (hurts / loses to vs) | neutral (no clear effect) | mixed (depends on conditions),
    "outcome": what is affected, short ("downstream accuracy", "training stability", "inference memory", "data retained"),
    "conditions": scale or setting the claim was shown at, or null,
    "basis": measured (numbers or experiments in this paper) | cited (attributed to prior work) | asserted (stated without evidence),
    "numbers": [{{"metric","value","baseline" or null}}] when the chunk gives them, else [],
    "quote": verbatim span from this chunk stating it}}.
- "links": [{{"to": anchor of another chunk of the paper,"rel": supports|details|explains|motivated_by|contradicts|uses_result_of}}] only for explicit references (e.g. "as shown in Table 3", "see Section 3")."""

JUDGE_VERSION = "j2"   # pairwise judge prompt; j1 was the one-line "same | child_of | parent_of | different" prompt (audit 2026-11-29: 18 of 36 disputed gold pairs were true "same" downgraded to parent/child)
JUDGE_SYS = ("For each pair of research ideas decide the relation. Return ONLY JSON {\"r\":[...]} with one word per pair in order.\n"
             "same = one technique, metric or setup. Qualifier words that do not change the technique itself (\"for agents\", \"model-based\", \"empirical\", "
             "\"automated\", \"benchmark\", \"comparison\", \"analysis\", word order, plural, a \"model\"/\"method\" suffix, a vaguer vs a more specific phrasing "
             "of the same thing) mean same.\n"
             "child_of = A is a narrower case of B: it changes a design parameter of B's technique or adds a component or restriction to it. parent_of = A is broader than B in that sense.\n"
             "different = anything else: a method vs its input, output, metric, benchmark or tooling; a tool vs the evaluation that uses it; a method vs the benchmark it produces; sibling alternatives; ideas that only share a topic or words.\n"
             "Examples: \"sandboxed code execution\" / \"sandboxed code execution for agents\" = same; \"Few-shot evaluation\" / \"few-shot benchmark evaluation\" = same; "
             "\"reinforcement learning for reasoning\" / \"reinforcement learning for reasoning elicitation\" = same; \"reward modeling\" / \"model-based reward modeling\" = same; "
             "\"user simulator\" / \"human-in-the-loop agent evaluation\" = different (a tool vs the evaluation that uses it); "
             "\"PR-based task collection\" / \"repository-level issue resolution benchmark\" = different (a method vs the benchmark it produces); "
             "\"SWE-bench\" / \"SWE-bench infrastructure\" = different (a benchmark vs its tooling).")
PROMPT = f"{PROMPT_VERSION}-{hashlib.sha1(SYS.encode()).hexdigest()[:8]}"
d = json.load(open(os.path.join(ZOO, "library/arxiv", AX.split(".")[0], AX, "parsed/doc.json")))
CH = d["chunks"]; ANCH = [c["anchor"] for c in CH]
def ctext(c): return c["text"] if len(c["text"]) <= 3500 else c["text"][:3500] + " …[truncated]"
# batches: one section, <= 4000 chars (a long section is split)
B, cur, sec, n = [], [], object(), 0
for c in CH:
    if cur and (c.get("section") != sec or n + len(ctext(c)) > 4000): B.append(cur); cur, n = [], 0
    cur.append(c); sec = c.get("section"); n += len(ctext(c))
if cur: B.append(cur)

def candidates(batch, k=20):
    q = embed([" ".join(ctext(c) for c in batch)[:2000]])[0]
    idx = np.argsort(-(REMB @ q))[:k]
    return [REGISTRY[i] for i in idx]

def label(batch):
    cands = candidates(batch)
    user = (f"Paper: {d['title']}\nOther anchors in the paper (for links): {', '.join(ANCH)}\n\nCANDIDATE CONCEPTS (slug: name: definition):\n" +
            "\n".join(f"- {x['slug']}: {x['name']}" + (f": {x['definition'][:160]}" if x.get("definition") else "") for x in cands) +
            f"\n\nSECTION: {batch[0].get('section') or 'front matter'}\n\n" + "\n\n".join(f"[{c['anchor']}] ({c['kind']})\n{ctext(c)}" for c in batch))
    res = llm(SYS, user, **({"reasoning_effort": os.environ["REASONING"]} if os.environ.get("REASONING") else {})).get("chunks", [])
    return {o.get("anchor"): o for o in res}, [x["slug"] for x in cands]

t0 = time.time()
labels, offered = {}, {}
RAW = OUT + ".raw.json"
if os.environ.get("REUSE") and os.path.exists(RAW):
    labels = json.load(open(RAW)); print("reusing cached labels", RAW, flush=True); B = []
    if labels.pop("_prompt", None) != PROMPT: print("  warning: cached labels were made with another prompt than", PROMPT, flush=True)
with cf.ThreadPoolExecutor(4) as ex:
    for (res, cs), batch in zip(ex.map(label, B), B):
        labels.update(res)
        for c in batch: offered[c["anchor"]] = cs
miss = [c for c in CH if c["anchor"] not in labels]
if miss:   # retry missing chunks in small groups (2 per request)
    print(f"retrying {len(miss)} missing chunks", flush=True)
    small = [miss[i:i + 2] for i in range(0, len(miss), 2)]
    with cf.ThreadPoolExecutor(4) as ex:
        for (res, cs), batch in zip(ex.map(label, small), small):
            labels.update({k: v for k, v in res.items() if k in {c["anchor"] for c in batch}})
            for c in batch: offered[c["anchor"]] = cs
print(f"{len(CH)} chunks, {len(B)} requests, {time.time()-t0:.0f}s, failed requests {len(FAILED)}", flush=True)
import copy; os.makedirs(os.path.dirname(RAW), exist_ok=True); json.dump(dict(copy.deepcopy(labels), _prompt=PROMPT), open(RAW, "w"))
if os.environ.get("LABEL_ONLY"): RUN.metrics({"chunks": len(CH), "requests": len(B), "failed_requests": len(FAILED), "seconds": time.time() - t0}); RUN.end(); print("LABEL_ONLY: labels cached in", RAW, "| tokens", sum(u.get("prompt_tokens", 0) for u in USAGE), sum(u.get("completion_tokens", 0) for u in USAGE)); sys.exit(0)

# ---------- verify ----------
stats = {"chunks": len(CH), "labelled": 0, "aligned": 0, "summary_quote_ok": 0, "ideas_in": 0, "ideas_kept": 0, "claims_in": 0, "claims_kept": 0}
DIRS = {"positive", "negative", "neutral", "mixed"}
for c in CH:
    l = labels.get(c["anchor"])
    if not l: continue
    stats["labelled"] += 1
    l["aligned"] = first_ok(l.get("first_words", ""), c["text"]); stats["aligned"] += l["aligned"]
    l["quote_ok"] = quote_ok(l.get("quote", ""), c["text"]); stats["summary_quote_ok"] += l["quote_ok"]
    ide = l.pop("concepts", None) or l.get("ideas") or []; stats["ideas_in"] += len(ide)
    l["ideas"] = [i for i in ide if quote_ok(i.get("quote", ""), c["text"]) or (i.get("name") and norm(i["name"]) in norm(c["text"]))]
    stats["ideas_kept"] += len(l["ideas"])
    cl = l.get("claims") or []; stats["claims_in"] += len(cl)
    l["claims"] = [k for k in cl if quote_ok(k.get("quote", ""), c["text"]) and k.get("about") and k.get("claim")]
    for k in l["claims"]:
        if k.get("direction") not in DIRS: k["direction"] = "neutral"
    stats["claims_kept"] += len(l["claims"])
    l.pop("evidence", None)
    l["links"] = [k for k in (l.get("links") or []) if k.get("to") in ANCH and k.get("to") != c["anchor"]]
# summary vs text similarity
S = [(c["anchor"], labels[c["anchor"]]["summary"], c["text"][:1500]) for c in CH if c["anchor"] in labels and labels[c["anchor"]].get("summary")]
if S:
    a = embed([s[1] for s in S]); b = embed([s[2] for s in S], "passage: ")
    for (anc, _, _), x, y in zip(S, a, b): labels[anc]["sim"] = round(float(x @ y), 3)

# ---------- resolve ideas ----------
K = by_key(); slugs = {x["slug"]: x for x in REGISTRY}
new = []   # (anchor, idea dict)
def targets(l):   # concepts and claim targets (about / vs), each a dict that gets "slug" set
    out = list(l.get("ideas", []))
    for k in l.get("claims", []):
        for f in ("about", "vs"):
            v = k.get(f)
            if isinstance(v, str) and v.strip():
                t = {"ref": v if v in slugs else "NEW", "name": v if v not in slugs else slugs[v]["name"]}; k["_" + f] = t; out.append(t)
    return out
for c in CH:
    for i in targets(labels.get(c["anchor"]) or {}):
        ref = i.get("ref") or "NEW"
        if ref != "NEW" and ref in slugs: i["slug"], i["how"] = ref, "picked"; continue
        k = match_key(i.get("name")); a = acronym(i.get("name"))
        if k in K or (a and a in K): i["slug"], i["how"] = K.get(k) or K[a], "name match"; continue
        new.append((c["anchor"], i))
# Resolve NEW ideas by pairwise judging: candidates = 4 nearest neighbours (symmetric e5) among the registry and this paper's other
# new ideas; an LLM judges 12 pairs per request (reasoning low): same | child_of | parent_of | different. "same" pairs are joined
# (union-find, chains merge), child_of/parent_of become parent links. Embeddings only propose pairs, they never decide.
groups = {}
for anc, i in new: groups.setdefault(match_key(i.get("name")), []).append(i)
keys = [k for k in groups if k]; reps = {k: next((i for i in groups[k] if i.get("definition")), groups[k][0]) for k in keys}
judge = []
NODES = [("new", k) for k in keys] + [("reg", x["slug"]) for x in REGISTRY]
def ntext(n): return (reps[n[1]]["name"] + ": " + (reps[n[1]].get("definition") or "")) if n[0] == "new" else rtext(slugs[n[1]])
parent = {n: n for n in NODES}
def find(n):
    while parent[n] != n: parent[n] = parent[parent[n]]; n = parent[n]
    return n
plinks = []
if keys:
    EN = embed([ntext(("new", k)) for k in keys]); EA = np.vstack([EN, REMB])
    pairs = set()
    TK = [toks(ntext(n).split(":")[0]) for n in NODES]; INV = {}      # lexical neighbours: inverted index word -> nodes
    for j, t in enumerate(TK):
        for w in t: INV.setdefault(w, []).append(j)
    nk = len(keys); DBG = os.environ.get("DEBUG_CAND"); shown = 0
    for a, row in enumerate(EN @ EA.T):
        row[a] = -1
        top = [int(b) for b in np.argsort(-row)[:MATCH_K] if row[b] >= MATCH_FLOOR]          # free local pre-filter: top-k above the floor
        if not any(b >= nk for b in top):                                                    # keep one registry slot so a paper's own near-duplicates
            b = nk + int(np.argmax(row[nk:]))                                                # cannot crowd out a cross-paper match
            if row[b] >= MATCH_FLOOR: top = top[:MATCH_K - 1] + [b]
        lex = {}
        for w in TK[a]:
            for j in INV.get(w, []): lex[j] = lex.get(j, 0) + 1
        top += [j for j, m in lex.items() if j != a and j not in top and m / len(TK[a] | TK[j]) >= LEX_JACCARD]
        if DBG and a % 12 == 0 and shown < 5:
            shown += 1; print("CAND", ntext(("new", keys[a]))[:90], "->", [(round(float(row[b]), 3), ntext(NODES[b])[:70]) for b in np.argsort(-row)[:MATCH_K]], "| kept", len(top), flush=True)
        for b in top: pairs.add((a, b) if a < b or b >= nk else (b, a))
    pairs = sorted(pairs)
    def jbatch(ps):
        txt = "\n".join(f"{n}. A = {ntext(NODES[a])}\n   B = {ntext(NODES[b])}" for n, (a, b) in enumerate(ps))
        res = llm(JUDGE_SYS, txt, 8000, reasoning_effort="low")
        r = res.get("r") or []
        return list(zip(ps, r)) if len(r) == len(ps) else []
    batches = [pairs[i:i + 12] for i in range(0, len(pairs), 12)]
    with cf.ThreadPoolExecutor(4) as ex:
        for out in ex.map(jbatch, batches): judge += out
    with open(JUDGE_LOG, "a") as jl:
        for (a, b), rel in judge: jl.write(json.dumps({"paper": AX, "a": ntext(NODES[a]), "b": ntext(NODES[b]), "rel": rel}) + "\n")
    for (a, b), rel in judge:
        na, nb = NODES[a], NODES[b]
        if rel == "same":
            ra, rb = find(na), find(nb)
            if ra != rb:   # registry node wins as root so new ideas join existing ones
                if ra[0] == "reg": parent[rb] = ra
                else: parent[ra] = rb
        elif rel in ("child_of", "parent_of"): plinks.append((na, nb) if rel == "child_of" else (nb, na))
    print(f"  judged {len(judge)} of {len(pairs)} pairs: " + ", ".join(f"{r} {sum(1 for _, x in judge if x == r)}" for r in ("same", "child_of", "parent_of", "different")), flush=True)
added = 0; root_slug = {}
for k in keys:
    r = find(("new", k))
    if r[0] == "reg":
        target = r[1]; how = "judge: same as " + target
        slugs[target].setdefault("aliases", []).extend(sorted({i.get("name") for i in groups[k]}))
    else:
        if r not in root_slug:
            g = reps[r[1]]; base = re.sub(r"[^a-z0-9]+", "-", name_key(g["name"])).strip("-")[:48] or "idea"; s = base; n = 2
            while s in slugs: s = f"{base}-{n}"; n += 1
            slugs[s] = {"slug": s, "name": g["name"], "aliases": [], "definition": g.get("definition", ""), "status": "candidate", "papers": [AX], "parent": None}
            REGISTRY.append(slugs[s]); root_slug[r] = s; added += 1
        target = root_slug[r]; how = "new" if r == ("new", k) else "merged with " + target
        if r != ("new", k): slugs[target]["aliases"].extend(sorted({i.get("name") for i in groups[k]}))
    for i in groups[k]: i["slug"], i["how"] = target, how
def node_slug(n):
    r = find(n); return r[1] if r[0] == "reg" else root_slug.get(r)
for c, p in plinks:
    cs, ps = node_slug(c), node_slug(p)
    if cs and ps and cs != ps and slugs[cs].get("status") == "candidate" and not slugs[cs].get("parent"):
        x, seen = ps, set()          # refuse a link that would make a cycle (ps already descends from cs)
        while x and x not in seen and x != cs: seen.add(x); x = slugs.get(x, {}).get("parent")
        if x != cs: slugs[cs]["parent"] = ps
for c in CH:
    l = labels.get(c["anchor"]) or {}
    for k in l.get("claims", []):
        for f in ("about", "vs"):
            t = k.pop("_" + f, None)
            if t: k[f + "_slug"] = t.get("slug", "?"); k[f] = (slugs.get(t.get("slug")) or {}).get("name") or k[f]
    for i in l.get("ideas", []):
        i.setdefault("slug", "?"); x = slugs.get(i["slug"]); i["canon"] = x["name"] if x else i.get("name")
        if x is not None and AX not in x.setdefault("papers", []): x["papers"].append(AX)
json.dump(REGISTRY, open(REG, "w"), indent=1)

# ---------- write (same shape as v1, so the reading view works) ----------
bib = {b["key"]: b for b in d["bib"]}; cites = {}
for ci in d["cites"]: cites.setdefault(ci["anchor"], []).append({"key": ci["key"], "arxiv": bib.get(ci["key"], {}).get("arxiv_id"), "title": bib.get(ci["key"], {}).get("title")})
for l in labels.values():
    for i in l.get("ideas", []): i["name"] = i.get("canon") or i.get("name")
out = {"paper": AX, "title": d["title"], "version": "v3", "prompt": PROMPT, "model": MODEL, "stats": stats, "new_ideas": added, "claims": stats["claims_kept"], "judged": len(judge),
       "chunks": [dict(c, label=labels.get(c["anchor"]), cites=cites.get(c["anchor"], [])) for c in CH], "usage": USAGE,
       "missing": [c["anchor"] for c in CH if c["anchor"] not in labels]}
os.makedirs(os.path.dirname(OUT), exist_ok=True); json.dump(out, open(OUT, "w"), indent=1)
print(json.dumps(stats), "| new ideas", added, "judged", len(judge), "| missing", len(out["missing"]),
      "| tokens", sum(u.get("prompt_tokens", 0) for u in USAGE), sum(u.get("completion_tokens", 0) for u in USAGE))
_m = {k: v / max(1, stats["claims_in"] if k == "claims_kept" else stats["ideas_in"] if k == "ideas_kept" else stats["chunks"]) * 100 for k, v in stats.items() if k in ("aligned", "summary_quote_ok", "claims_kept", "ideas_kept")}
RUN.metrics(dict(stats, new_ideas=added, judged=len(judge), missing=len(out["missing"]), aligned_pct=_m["aligned"], quote_ok_pct=_m["summary_quote_ok"], claims_kept_pct=_m["claims_kept"], ideas_kept_pct=_m["ideas_kept"])); RUN.end()
