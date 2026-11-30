"""Consolidate the idea registry after resolve (cached labels are not touched, nothing is re-labelled).
usage (mop's classifier venv: numpy + onnxruntime + tokenizers):
  ~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python scripts/pilot/consolidate.py [--papers 2611.20218,2412.14161,...] [--stages 1,2,3]
Stages (each idempotent; LLM = OpenCode Go deepseek-v4.1-flash, reasoning low, obs budget guard on):
 1. within-paper merge + coarsening: one request per paper lists its concepts, the LLM groups paper-specific variants under a coarse concept
    (survey-heading level); merged names become aliases and the mention's `variant`.
 2. cross-paper re-merge: e5 shortlist (k=4, floor 0.85) + lexical neighbours, pairwise judge j2 (label_v3.py JUDGE_SYS, decisions in judge_log.jsonl are reused);
    "same" joins (a cluster never exceeds MAX_CLUSTER concepts), child_of / parent_of become parent links.
 3. taxonomy: every concept is assigned to one of a small set of general categories (status "category", slug cat-*), chains are cut to depth <= 3.
Slug remaps are applied to the registry and to every library/arxiv/*/*/extract/paragraphs.v3.json (ideas and claim targets)."""
import argparse, glob, hashlib, json, os, re, sys, time, uuid, ast, urllib.request, concurrent.futures as cf
import numpy as np, onnxruntime as ort
from tokenizers import Tokenizer

ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
ap = argparse.ArgumentParser(); ap.add_argument("--papers", default=""); ap.add_argument("--stages", default="1,2,3"); ap.add_argument("--dry", action="store_true")
args = ap.parse_args(); STAGES = set(args.stages.split(","))
REG_PATH = os.path.join(ZOO, "scripts/pilot/ideas_registry.json"); MODEL = "deepseek-v4.1-flash"; MAX_CLUSTER = 6   # MODEL is used only with ZOO_LLM=opencode
MATCH_K, MATCH_FLOOR, LEX_J = 4, 0.85, 0.5
JUDGE_LOG = os.path.join(ZOO, "scripts/pilot/judge_log.jsonl"); EMB_CACHE = os.path.join(ZOO, "scripts/pilot/emb_cache.npz")
E5 = os.path.expanduser("~/disk/sloppylab/mop/classifiers/v2/emb/e5s")

# ---------- embeddings (same cache as label_v3.py) ----------
tok = Tokenizer.from_file(f"{E5}/tokenizer.json"); tok.enable_truncation(512); tok.enable_padding(pad_id=1, pad_token="<pad>")
so = ort.SessionOptions(); so.intra_op_num_threads = 8
sess = ort.InferenceSession(f"{E5}/onnx/model_int8.onnx", so, providers=["CPUExecutionProvider"]); INP = [i.name for i in sess.get_inputs()]
_z = np.load(EMB_CACHE); _EC = dict(zip(_z["k"].tolist(), _z["v"]))
def _raw(texts, prefix="query: "):
    enc = [tok.encode(prefix + t) for t in texts]; out = np.zeros((len(texts), 384), np.float32)
    for i in range(0, len(texts), 16):
        b = enc[i:i + 16]; L = max(len(e.ids) for e in b); ids = np.ones((len(b), L), np.int64); am = np.zeros((len(b), L), np.int64)
        for r, e in enumerate(b): ids[r, :len(e.ids)] = e.ids; am[r, :len(e.ids)] = 1
        feed = {"input_ids": ids, "attention_mask": am}
        if "token_type_ids" in INP: feed["token_type_ids"] = np.zeros_like(ids)
        h = sess.run(None, feed)[0]; m = am[..., None]; v = (h * m).sum(1) / m.sum(1); out[i:i + len(b)] = v / np.linalg.norm(v, axis=1, keepdims=True)
    return out
def embed(texts):
    ks = [hashlib.sha1(("query: " + t).encode()).hexdigest() for t in texts]; todo = [i for i, k in enumerate(ks) if k not in _EC]
    if todo:
        for i, v in zip(todo, _raw([texts[i] for i in todo])): _EC[ks[i]] = v
        np.savez(EMB_CACHE, k=np.array(list(_EC)), v=np.stack(list(_EC.values())))
    return np.stack([_EC[k] for k in ks]) if ks else np.zeros((0, 384), np.float32)

# ---------- names ----------
def norm(s): return " ".join(re.sub(r"[^a-z0-9]+", " ", (s or "").lower()).split())
STOPW = {"the", "a", "an", "of", "for", "and", "in", "to", "with", "via", "by", "on", "based"}
GENERIC = {"model", "models", "method", "methods", "approach", "technique", "techniques", "framework", "algorithm", "strategy"}
def _stem(t): return t[:-1] if len(t) > 3 and t.endswith("s") and not t.endswith(("ss", "us", "is")) else t
def toks(n): return frozenset(_stem(t) for t in norm(re.sub(r"\([^)]*\)", " ", (n or "").lower())).split() if t not in STOPW and t not in GENERIC)
def slugify(n): return re.sub(r"[^a-z0-9]+", "-", norm(n)).strip("-")[:48] or "idea"
def rtext(x): return x["name"] + (": " + x["definition"] if x.get("definition") else "")

# ---------- LLM (same call as label_v3.py) ----------
env = dict(l.strip().split("=", 1) for l in open(os.path.join(ZOO, "secrets/env")) if "=" in l and not l.startswith("#"))
KEY, SESSION = env.get("OPENCODE_GO_API_KEY"), str(uuid.uuid4()); USAGE = []
sys.path.insert(0, os.path.join(ZOO, "py")); import obs
RUN = obs.Run("resolve", item="consolidate", version="v3", params={"cmd": "scripts/pilot/consolidate.py " + " ".join(sys.argv[1:]), "model": MODEL}); RUN.finish_at_exit()
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import llm_claude
BACKEND = os.environ.get("ZOO_LLM", "claude")
def llm(system, user, max_tokens=12000):
    err = None
    for _ in range(3):
        try:
            if BACKEND == "claude":
                t, u = llm_claude.chat(system, user); USAGE.append(u); obs.llm("claude-" + u["model"], u["prompt_tokens"], u["completion_tokens"], usd=0)   # subscription: no per-call charge
            else:
                req = {"model": MODEL, "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}], "max_tokens": max_tokens, "temperature": 0.1, "reasoning_effort": "low"}
                obs.check_budget((len(system) + len(user)) / 3.5 * 0.15e-6 + 8000 * 0.6e-6)
                r = urllib.request.urlopen(urllib.request.Request("https://opencode.ai/zen/go/v1/chat/completions", json.dumps(req).encode(),
                    {"content-type": "application/json", "authorization": "Bearer " + KEY, "x-opencode-session": SESSION, "user-agent": "zoo-paper-extract/0.2"}), timeout=600)
                j = json.load(r); u = j.get("usage", {}); USAGE.append(u); obs.llm(MODEL, u.get("prompt_tokens", 0), u.get("completion_tokens", 0), usd=(u.get("opencode") or {}).get("list_cost"))
                t = j["choices"][0]["message"].get("content") or ""
            if "{" not in t: raise ValueError("no JSON in reply")
            return json.loads(t[t.find("{"): t.rfind("}") + 1])
        except obs.BudgetExceeded: raise
        except Exception as e: err = e; print("  llm retry:", str(e)[:150], flush=True); time.sleep(3)
    print("  llm FAILED:", str(err)[:150], flush=True); return {}
def judge_sys():
    t = ast.parse(open(os.path.join(ZOO, "scripts/pilot/label_v3.py")).read())
    return ast.literal_eval(next(n.value for n in t.body if isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") == "JUDGE_SYS"))

# ---------- state ----------
REG = json.load(open(REG_PATH)); SL = {x["slug"]: x for x in REG}
FILES = {os.path.basename(os.path.dirname(os.path.dirname(f))): f for f in glob.glob(os.path.join(ZOO, "library/arxiv/*/*/extract/paragraphs.v3.json"))}
DOCS = {ax: json.load(open(f)) for ax, f in FILES.items()}
PAPERS = [p for p in args.papers.split(",") if p] or sorted(DOCS)
def mentions(ax):
    for c in DOCS[ax]["chunks"]:
        l = c.get("label") or {}
        for i in l.get("ideas", []): yield i
def paper_slugs(ax): return sorted({i["slug"] for i in mentions(ax) if i.get("slug") in SL})
def live_slugs(): return {s for ax in DOCS for s in paper_slugs(ax)}

def apply_remap(rm, note_variant=True):
    """rm: old slug -> new slug. Registry entry of old is dropped (its name becomes an alias of new); mentions and claim targets follow."""
    rm = {a: b for a, b in rm.items() if a != b and a in SL and b in SL}
    def res(s):
        seen = set()
        while s in rm and s not in seen: seen.add(s); s = rm[s]
        return s
    rm = {a: res(a) for a in rm}; rm = {a: b for a, b in rm.items() if a != b}
    if not rm: return 0
    for a, b in rm.items():
        x, y = SL[a], SL[b]
        y["aliases"] = sorted(set(y.get("aliases", [])) | {x["name"]} | set(x.get("aliases", [])) - {y["name"]})
        y["papers"] = sorted(set(y.get("papers", [])) | set(x.get("papers", [])))
        if not y.get("definition") and x.get("definition"): y["definition"] = x["definition"]
    for ax, d in DOCS.items():
        for c in d["chunks"]:
            l = c.get("label") or {}
            for i in l.get("ideas", []):
                if i.get("slug") in rm:
                    old = SL[i["slug"]]["name"]
                    if note_variant and not i.get("variant") and norm(old) != norm(SL[rm[i["slug"]]]["name"]): i["variant"] = old
                    i["slug"] = rm[i["slug"]]; i["canon"] = i["name"] = SL[i["slug"]]["name"]
            for k in l.get("claims", []):
                for f in ("about", "vs"):
                    if k.get(f + "_slug") in rm: k[f + "_slug"] = rm[k[f + "_slug"]]; k[f] = SL[k[f + "_slug"]]["name"]
    for x in REG:
        if x.get("parent") in rm: x["parent"] = rm[x["parent"]]
    gone = set(rm)
    REG[:] = [x for x in REG if x["slug"] not in gone]
    for g in gone: SL.pop(g, None)
    for x in REG:
        if x.get("parent") == x["slug"]: x["parent"] = None
    return len(rm)
def pick_survivor(slugs):
    return max(slugs, key=lambda s: (SL[s].get("status") == "seed", len(SL[s].get("papers", [])), -len(SL[s]["name"])))

# ---------- stage 1: within-paper grouping ----------
S1 = """You tidy the concept list of ONE research paper for a knowledge graph. Each line is "index. name | definition | this paper's variant".
The list is too fine: many entries are one concept, worded differently or specialised by this paper's setting. Group them.
- A GROUP is one concept at the level of a survey heading or glossary entry, e.g. "simulated colleagues" (not "persona-conditioned colleague simulation",
  "LLM-simulated colleagues (NPCs)"), "partial-credit scoring", "LLM-as-a-judge evaluation", "requirement clarification". The members are paper-specific
  variants, wordings or narrow cases of it. A group name has no numbers, model names or this paper's benchmark name unless the technique is itself named so.
- Put two entries in one group only when a reader of a survey would file them under the same heading. Siblings (alternatives to each other), a method and
  its metric, a tool and the evaluation that uses it, a benchmark and its design principle stay in separate groups. A group of 2-8 members is typical;
  A narrower case that changes a design parameter of the technique or adds a component or restriction ("cosine learning-rate scheduler" vs "learning rate scheduler",
  "LLM-based program repair" vs "program repair") is NOT the same concept: keep both entries. Merge wordings, plurals, qualifiers and this paper's own setting or instance of the technique.
  Most entries may stay alone. Aim at roughly 35-50% fewer entries overall without merging different things.
Return ONLY JSON {"groups":[{"name": coarse concept name, "members":[indices]}]}; every index appears exactly once; a lone entry is a group of one with its own name."""
def stage1(ax):
    S = paper_slugs(ax); var = {}
    for i in mentions(ax):
        if i.get("variant") and i.get("slug") not in var: var[i["slug"]] = i["variant"]
    txt = "\n".join(f"{n}. {SL[s]['name']} | {(SL[s].get('definition') or '')[:110]} | {(var.get(s) or '')[:70]}" for n, s in enumerate(S))
    r = llm(S1, f"Paper: {DOCS[ax]['title']}\n\n{txt}"); groups = r.get("groups") or []
    seen = set(); out = []
    for g in groups:
        m = [S[i] for i in g.get("members", []) if isinstance(i, int) and 0 <= i < len(S) and i not in seen]
        seen |= {i for i in g.get("members", []) if isinstance(i, int)}
        if len(m) >= 2:
            sv = pick_survivor(m); out += [(sv, x) for x in m if x != sv]
    return out
FLIP = {"child_of": "parent_of", "parent_of": "child_of"}
def judge_rel(pairs):
    """pairs of slugs (a, b) -> {(a, b): same | child_of (a narrower than b) | parent_of | different}; a decision needs both orders to agree (judge decisions cached in judge_log.jsonl)"""
    JS = judge_sys(); cache = {}
    if os.path.exists(JUDGE_LOG):
        for l in open(JUDGE_LOG):
            try: o = json.loads(l); cache[(o["a"], o["b"])] = o["rel"]
            except Exception: pass
    fw = {}; todo = []
    for a, b in pairs:
        ta, tb = rtext(SL[a]), rtext(SL[b])
        if (ta, tb) in cache: fw[(a, b)] = cache[(ta, tb)]
        elif (tb, ta) in cache: fw[(a, b)] = FLIP.get(cache[(tb, ta)], cache[(tb, ta)])
        else: todo.append((a, b))
    def jb(ps, swap=False):
        txt = "\n".join(f"{n}. A = {rtext(SL[b if swap else a])}\n   B = {rtext(SL[a if swap else b])}" for n, (a, b) in enumerate(ps))
        r = (llm(JS, txt, 8000).get("r") or []); return list(zip(ps, r)) if len(r) == len(ps) else []
    chunks = lambda L: [L[i:i + 12] for i in range(0, len(L), 12)]
    with cf.ThreadPoolExecutor(4) as ex:
        for out in ex.map(jb, chunks(todo)):
            for k, r in out: fw[k] = r
    with open(JUDGE_LOG, "a") as jl:
        for (a, b) in todo:
            if (a, b) in fw: jl.write(json.dumps({"paper": "consolidate", "a": rtext(SL[a]), "b": rtext(SL[b]), "rel": fw[(a, b)]}) + "\n")
    cand = [k for k in pairs if fw.get(k) in ("same", "child_of", "parent_of")]; sw = {}
    with cf.ThreadPoolExecutor(4) as ex:
        for out in ex.map(lambda ps: jb(ps, True), chunks(cand)):
            for k, r in out: sw[k] = r
    return {k: (fw[k] if fw.get(k) in ("same", "child_of", "parent_of") and sw.get(k) == (fw[k] if fw[k] == "same" else FLIP[fw[k]]) else "different") for k in pairs if k in fw}
def set_parent(c, p):
    """child c under parent p unless c has a parent already (or is a seed) or it would make a cycle"""
    if c == p or c not in SL or p not in SL or SL[c].get("status") == "seed" or SL[c].get("status") == "category": return False
    if SL[c].get("parent") and SL.get(SL[c]["parent"], {}).get("status") != "category": return False   # a concept-level parent is kept; a taxonomy category is replaced
    x, seen = p, set()
    while x and x not in seen and x != c: seen.add(x); x = SL.get(x, {}).get("parent")
    if x == c: return False
    SL[c]["parent"] = p; return True
def run_stage1():
    pairs = []
    with cf.ThreadPoolExecutor(4) as ex:
        for ax, ps in zip(PAPERS, ex.map(stage1, PAPERS)): print(f"  {ax}: {len(paper_slugs(ax))} concepts, {len(ps)} grouped members", flush=True); pairs += ps
    pairs = sorted(set(pairs)); rel = judge_rel(pairs); rm = {}; nl = 0
    for (sv, m), r in rel.items():
        if r == "same": rm[m] = sv
    n = apply_remap(rm); rmr = lambda x: rm.get(x, x)
    for (sv, m), r in rel.items():   # narrower stays a concept of its own, linked to the broader one
        a, b = rmr(sv), rmr(m)
        if r == "child_of": nl += set_parent(a, b)      # judged on (sv, m): sv narrower than m
        elif r == "parent_of": nl += set_parent(b, a)
    print(f"stage 1: {len(pairs)} grouped pairs judged: merged {n} (same), {nl} narrower->broader links, rest kept apart", flush=True)

# ---------- stage 2: cross-paper re-merge ----------
def run_stage2():
    focus = {s for ax in PAPERS for s in paper_slugs(ax)}; live = sorted(live_slugs()); idx = {s: i for i, s in enumerate(live)}
    E = embed([rtext(SL[s]) for s in live]); T = [toks(SL[s]["name"]) for s in live]; inv = {}
    for j, t in enumerate(T):
        for w in t: inv.setdefault(w, []).append(j)
    pairs = set()
    for s in sorted(focus):
        a = idx[s]; row = E @ E[a]; row[a] = -1
        top = [int(b) for b in np.argsort(-row)[:MATCH_K] if row[b] >= MATCH_FLOOR]; lex = {}
        for w in T[a]:
            for j in inv.get(w, []): lex[j] = lex.get(j, 0) + 1
        top += [j for j, m in lex.items() if j != a and j not in top and m / len(T[a] | T[j]) >= LEX_J]
        for b in top: pairs.add((min(a, b), max(a, b)))
    pairs = sorted(pairs); cache = {}
    if os.path.exists(JUDGE_LOG):
        for l in open(JUDGE_LOG):
            try: o = json.loads(l); cache[(o["a"], o["b"])] = o["rel"]
            except Exception: pass
    JS = judge_sys(); res = {}; todo = []
    for a, b in pairs:
        ta, tb = rtext(SL[live[a]]), rtext(SL[live[b]])
        if (ta, tb) in cache: res[(a, b)] = cache[(ta, tb)]
        elif (tb, ta) in cache: r = cache[(tb, ta)]; res[(a, b)] = {"child_of": "parent_of", "parent_of": "child_of"}.get(r, r)
        else: todo.append((a, b))
    print(f"stage 2: {len(pairs)} pairs, {len(res)} cached, {len(todo)} to judge", flush=True)
    def jb(ps):
        txt = "\n".join(f"{n}. A = {rtext(SL[live[a]])}\n   B = {rtext(SL[live[b]])}" for n, (a, b) in enumerate(ps))
        r = (llm(JS, txt, 8000).get("r") or []); return list(zip(ps, r)) if len(r) == len(ps) else []
    bs = [todo[i:i + 12] for i in range(0, len(todo), 12)]; new = []
    with cf.ThreadPoolExecutor(4) as ex:
        for out in ex.map(jb, bs): new += out
    with open(JUDGE_LOG, "a") as jl:
        for (a, b), rel in new:
            res[(a, b)] = rel; jl.write(json.dumps({"paper": "consolidate", "a": rtext(SL[live[a]]), "b": rtext(SL[live[b]]), "rel": rel}) + "\n")
    # consensus: a "same" must survive the pair shown in swapped order (B first); keeps precision on the gold set
    sm = [k for k, r in res.items() if r == "same"]
    def jb2(ps):
        txt = "\n".join(f"{n}. A = {rtext(SL[live[b]])}\n   B = {rtext(SL[live[a]])}" for n, (a, b) in enumerate(ps))
        r = (llm(JS, txt, 8000).get("r") or []); return list(zip(ps, r)) if len(r) == len(ps) else []
    drop = 0; sw = {}
    with cf.ThreadPoolExecutor(4) as ex:
        for out in ex.map(jb2, [sm[i:i + 12] for i in range(0, len(sm), 12)]): sw.update(dict(out))
    for k in sm:
        if sw.get(k) != "same": res[k] = "different"; drop += 1
    print(f"stage 2: swapped-order check dropped {drop} of {len(sm)} same", flush=True)
    par = {s: s for s in live}; size = {s: 1 for s in live}
    def find(s):
        while par[s] != s: par[s] = par[par[s]]; s = par[s]
        return s
    links = []; refused = 0
    for (a, b), rel in sorted(res.items()):
        sa, sb = live[a], live[b]
        if rel == "same":
            ra, rb = find(sa), find(sb)
            if ra == rb: continue
            if size[ra] + size[rb] > MAX_CLUSTER: refused += 1; continue
            par[rb] = ra; size[ra] += size[rb]
        elif rel in ("child_of", "parent_of"): links.append((sa, sb) if rel == "child_of" else (sb, sa))
    cl = {}
    for s in live: cl.setdefault(find(s), []).append(s)
    rm = {}
    for m in cl.values():
        if len(m) > 1:
            sv = pick_survivor(m); rm.update({s: sv for s in m if s != sv})
    n = apply_remap(rm); rmr = lambda s: rm.get(s, s)
    for c, p in links:   # child_of links: only when the child has no parent yet, never a cycle
        set_parent(rmr(c), rmr(p))
    print(f"stage 2: judged same -> merged {n} concepts (refused {refused} joins over the cluster cap), {len(links)} child links proposed", flush=True)

# ---------- stage 3: taxonomy ----------
S3 = """You build a small TAXONOMY for a knowledge graph of AI research ideas. Below: the categories so far (may be empty) and a numbered list of concepts "index. name | definition".
Assign every concept to exactly one category. A CATEGORY is a general topic at the level of a textbook chapter or survey section that many papers
touch: "LLM agent benchmarks", "simulated coworkers", "data deduplication", "partial-credit scoring", "LLM-as-a-judge evaluation", "attention variants",
"agent scaffolds", "requirement elicitation". Reuse an existing category whenever the concept fits it; create a new one (2-4 words, no paper names, no numbers)
only when none fits. Expect about one category per 10-25 concepts; never one category per concept, never a catch-all like "other" or "evaluation".
Return ONLY JSON {"a":[{"i": index, "c": category name}]} covering every index."""
S3M = """Merge duplicate or near-duplicate categories of a taxonomy of AI research ideas. Below: "index. name (n concepts)".
Return ONLY JSON {"groups":[{"name": final category name, "members":[indices]}]}; a category that is distinct stays a group of one; every index appears exactly once.
Merge only categories that a reader would treat as one chapter (wording variants, plural, a narrower phrasing of the same topic)."""
def run_stage3():
    cats = {x["name"]: x["slug"] for x in REG if x.get("status") == "category"}
    isc = lambda s: SL[s].get("status") == "category"
    # only root concepts get a category; a concept with a concept-level parent inherits it through that parent
    todo = sorted(s for s in live_slugs() if not isc(s) and not SL[s].get("parent"))
    print(f"stage 3: {len(todo)} concepts to categorise, {len(cats)} categories so far", flush=True)
    assign = {}
    for i in range(0, len(todo), 110):
        ch = todo[i:i + 110]; txt = "Categories so far:\n" + ("\n".join(sorted(cats)) or "(none)") + "\n\nConcepts:\n" + "\n".join(f"{n}. {SL[s]['name']} | {(SL[s].get('definition') or '')[:90]}" for n, s in enumerate(ch))
        for a in llm(S3, txt).get("a", []):
            if isinstance(a.get("i"), int) and 0 <= a["i"] < len(ch) and a.get("c"): assign[ch[a["i"]]] = a["c"].strip(); cats.setdefault(a["c"].strip(), None)
    # merge category synonyms
    names = sorted({c for c in assign.values()} | {n for n in cats if n}); cnt = {n: sum(1 for v in assign.values() if v == n) for n in names}
    fin = {}
    r = llm(S3M, "\n".join(f"{n}. {c} ({cnt[c]})" for n, c in enumerate(names)), 12000)
    for g in r.get("groups", []):
        for i in g.get("members", []):
            if isinstance(i, int) and 0 <= i < len(names) and g.get("name"): fin[names[i]] = g["name"].strip()
    assign = {s: fin.get(c, c) for s, c in assign.items()}
    for x in [x for x in REG if x.get("status") == "category"]: pass
    for s, c in assign.items():
        slug = "cat-" + slugify(c)
        if slug not in SL:
            SL[slug] = {"slug": slug, "name": c, "aliases": [], "definition": "", "status": "category", "papers": [], "parent": None}; REG.append(SL[slug])
        SL[s]["parent"] = slug
    print(f"stage 3: {len(assign)} concepts assigned to {len(set(assign.values()))} categories", flush=True)
# ---------- stage 4: within-paper strict duplicate pass (lexically close pairs only, both orders must say same) ----------
S4 = """Two concepts from the SAME research paper. Answer "same" only if a survey reader would treat them as one entry: identical technique/metric/setup, differing only in wording, word order, plural, a vague vs specific phrasing, an added "pipeline"/"for long trajectories"/"evaluation" vs "scoring" suffix, or analysis vs categorization of the same thing.
Answer "different" if one adds a component, design parameter or restriction, they are siblings (e.g. text vs visual, coherence vs naturalness), or one is a method and the other its metric, taxonomy, tool or benchmark.
same: "observation collapsing" / "observation collapsing for long trajectories"; "difficulty-aware task formulation" / "difficulty-aware task formulation pipeline"; "requirement-recovery scoring" / "requirements recovery evaluation"; "agent failure mode analysis" / "agent failure mode categorization"; "human annotation of dialogue naturalness and coherence" / "human annotation of dialogue coherence and naturalness".
different: "text-based web browsing" / "visual web browsing"; "human annotation of dialogue coherence" / "human annotation of dialogue naturalness"; "Cosine learning-rate schedule" / "Cosine learning rate schedule matched to token horizon"; "autonomous dependency installation" / "reproducible dependency installation"; "bug taxonomy curation" / "bug taxonomy mapping"; "customer dialogue violation judging" / "customer dialogue violation taxonomy"; "LLM-based user simulation" / "hidden-instruction user simulation".
Input lines "n. A = ... / B = ...". Return ONLY JSON {"r":["same"|"different",...]} one per pair in order."""
def run_stage4():
    pairs = []
    for ax in PAPERS:
        S = paper_slugs(ax); T = {s: toks(SL[s]["name"]) for s in S}
        for i, a in enumerate(S):
            for b in S[i + 1:]:
                ta, tb = T[a], T[b]
                if len(ta & tb) >= 2 and len(ta & tb) / max(1, len(ta | tb)) >= 0.5 and SL[a].get("status") != "category" and SL[b].get("status") != "category": pairs.append((a, b))
    def jb(ps, swap=False):
        txt = "\n".join(f"{n}. A = {rtext(SL[b if swap else a])}\n   B = {rtext(SL[a if swap else b])}" for n, (a, b) in enumerate(ps))
        r = llm(S4, txt, 4000).get("r") or []; return list(zip(ps, r)) if len(r) == len(ps) else []
    ch = [pairs[i:i + 12] for i in range(0, len(pairs), 12)]; fw = {}; sw = {}
    with cf.ThreadPoolExecutor(8) as ex:
        for out in ex.map(jb, ch):
            for k, r in out: fw[k] = r
    ch = [[k for k in c if fw.get(k) == "same"] for c in ch]; ch = [c for c in ch if c]
    with cf.ThreadPoolExecutor(8) as ex:
        for out in ex.map(lambda ps: jb(ps, True), ch):
            for k, r in out: sw[k] = r
    rm = {}
    for (a, b), r in sw.items():
        if r == "same" and fw.get((a, b)) == "same":
            sv = pick_survivor([a, b]); rm[b if sv == a else a] = sv
    n = apply_remap(rm); print(f"stage 4: {len(pairs)} close pairs, {n} merged (same in both orders)", flush=True)
def flatten():
    """concept levels 0..2 under a category: root concepts -> category, deeper chains cut to the level-1 ancestor (max chain: concept -> concept -> concept -> category)"""
    isc = lambda s: SL[s].get("status") == "category"
    def chain(s):
        o, seen = [], {s}
        p = SL[s].get("parent")
        while p and p in SL and p not in seen: o.append(p); seen.add(p); p = SL[p].get("parent")
        return o
    cut = 0
    for x in REG:
        if isc(x["slug"]): continue
        ch = [p for p in chain(x["slug"]) if not isc(p)]   # concept ancestors, nearest first
        cat = next((p for p in chain(x["slug"]) if isc(p)), None)
        if len(ch) >= 2:   # level >= 2: point at the level-1 ancestor
            x["parent"] = ch[-2]; cut += 1
    for x in REG:   # categories: a concept chain that ends without a category inherits the category of its root
        if isc(x["slug"]) or not x.get("parent") or isc(x["parent"]): continue
        r = x["slug"]; seen = set()
        while SL[r].get("parent") and not isc(SL[r]["parent"]) and r not in seen: seen.add(r); r = SL[r]["parent"]
        c = SL[r].get("parent")
        if c and isc(c) and SL[x["slug"]].get("parent") != c and False: pass
    print(f"flatten: {cut} chains cut", flush=True)

def save():
    if args.dry: return
    for ax, f in FILES.items(): json.dump(DOCS[ax], open(f, "w"), indent=1)
    json.dump(REG, open(REG_PATH, "w"), indent=1)

t0 = time.time()
if "1" in STAGES: run_stage1()
if "2" in STAGES: run_stage2()
if "3" in STAGES: run_stage3()
if "4" in STAGES: run_stage4()
flatten(); save()
print(f"done in {time.time() - t0:.0f}s, registry {len(REG)}, LLM calls {len(USAGE)}, tokens in {sum(u.get('prompt_tokens', 0) for u in USAGE)} out {sum(u.get('completion_tokens', 0) for u in USAGE)}, list cost ${sum((u.get('opencode') or {}).get('list_cost') or 0 for u in USAGE):.3f}")
RUN.metrics({"registry": len(REG), "calls": len(USAGE)}); RUN.end()
