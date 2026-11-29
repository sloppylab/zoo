"""Measure how well ideas are linked across papers (free, no LLM unless --rejudge). Gold set: tests/ideas/gold_pairs.csv.
usage (mop's classifier venv has numpy + onnxruntime + tokenizers):
  ~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python scripts/pilot/eval_linking.py [--registry PATH] [--gold PATH]
        [--rejudge v3|v4]   # call the LLM on the gold pairs (about $0.01 per variant), cache -> tests/ideas/judge_cache.json
Gold relations: same | child_of (a is a narrower case of b) | different. Rows with a_slug == b_slug are pairs the pipeline had already
merged (b_name is an alias of that slug); they are scored by name, so they keep working after the registry is rebuilt.

Reports
 (a) shortlist recall: for gold same/child pairs, is the partner among the e5 top-k neighbours with sim >= floor (either direction,
     whole registry as the pool = pessimistic, a registry that grows is crowded)? plus lexical shortlist (name token overlap).
 (b) judge precision/recall vs gold from judge_cache.json (variant v3 = prompt used by label_v3.py, v4 = stricter prompt).
 (c) final merge: does the registry put the two names on one slug (same) / on a parent chain (child_of)?
 (d) pipeline simulation = name match, else shortlist + cached judge: precision/recall of 'same' and recall of child links, with the
     mean shortlist size per concept as the judge-cost proxy."""
import argparse, csv, hashlib, json, os, re, sys
import numpy as np

ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
ap = argparse.ArgumentParser()
ap.add_argument("--registry", default=os.path.join(ZOO, "scripts/pilot/ideas_registry.json"))
ap.add_argument("--gold", default=os.path.join(ZOO, "tests/ideas/gold_pairs.csv"))
ap.add_argument("--cache", default=os.path.join(ZOO, "scripts/pilot/emb_cache.npz"))
ap.add_argument("--judge-cache", default=os.path.join(ZOO, "tests/ideas/judge_cache.json"))
ap.add_argument("--rejudge", choices=["v3", "v4", "v5", "v5h", "v5s"])
args = ap.parse_args()

REG = json.load(open(args.registry)); SL = {x["slug"]: x for x in REG}
GOLD = list(csv.DictReader(open(args.gold)))
z = np.load(args.cache); EC = dict(zip(z["k"].tolist(), z["v"]))
EXTRA = os.path.join(ZOO, "scripts/pilot/eval_emb_cache.npz"); NEW = {}   # embeddings of gold alias texts (the shared emb_cache.npz is not written here)
if os.path.exists(EXTRA): z2 = np.load(EXTRA); NEW = dict(zip(z2["k"].tolist(), z2["v"])); EC.update(NEW)
E5 = os.path.expanduser("~/disk/sloppylab/mop/classifiers/v2/emb/e5s")
_sess = None
def embed(text):
    k = hashlib.sha1(("query: " + text).encode()).hexdigest()
    if k in EC: return EC[k]
    global _sess
    if _sess is None:
        import onnxruntime as ort; from tokenizers import Tokenizer
        tok = Tokenizer.from_file(f"{E5}/tokenizer.json"); tok.enable_truncation(512); tok.enable_padding(pad_id=1, pad_token="<pad>")
        _sess = (tok, ort.InferenceSession(f"{E5}/onnx/model_int8.onnx", providers=["CPUExecutionProvider"]))
    tok, s = _sess; e = tok.encode("query: " + text); ids = np.array([e.ids], np.int64); am = np.ones_like(ids)
    feed = {"input_ids": ids, "attention_mask": am}
    if "token_type_ids" in [i.name for i in s.get_inputs()]: feed["token_type_ids"] = np.zeros_like(ids)
    h = s.run(None, feed)[0]; v = h.mean(1)[0]; v = (v / np.linalg.norm(v)).astype(np.float32); EC[k] = v
    NEW[k] = v; np.savez(EXTRA, k=np.array(list(NEW)), v=np.stack(list(NEW.values())))
    return v

def rtext(x): return x["name"] + (": " + x["definition"] if x.get("definition") else "")
# ---------- name keys: v3 = what label_v3.py does today, v4 = proposed ----------
def norm(s): return " ".join(re.sub(r"[^a-z0-9]+", " ", (s or "").lower()).split())
SPELL = [("optimisation", "optimization"), ("normalisation", "normalization"), ("regularisation", "regularization"), ("tokeniser", "tokenizer")]
GENERIC = {"model", "models", "method", "methods", "approach", "technique", "techniques", "framework", "algorithm", "strategy"}
def name_key_v3(n):
    n = (n or "").lower()
    for a, b in SPELL: n = n.replace(a, b)
    n = re.sub(r"\([^)]*\)", " ", n); w = [x for x in norm(n).split() if x not in ("the", "a", "an")]
    while len(w) > 1 and w[-1] in GENERIC: w.pop()
    if w and len(w[-1]) > 3 and w[-1].endswith("s") and not w[-1].endswith(("ss", "us", "is")): w[-1] = w[-1][:-1]
    return " ".join(w)
STOP = {"the", "a", "an", "of", "for", "and", "in", "to", "with", "via", "by", "on", "based"}
def stem(t): return t[:-1] if len(t) > 3 and t.endswith("s") and not t.endswith(("ss", "us", "is")) else t
def toks(n):
    n = (n or "").lower()
    for a, b in SPELL: n = n.replace(a, b)
    n = re.sub(r"\([^)]*\)", " ", n)
    return frozenset(stem(t) for t in norm(n).split() if t not in STOP and t not in GENERIC)
def name_key_v4(n): return " ".join(sorted(toks(n)))      # order-free, plural-free, generic words dropped anywhere
NK = {"v3": name_key_v3, "v4": name_key_v4}

# name -> slug as the registry sees it (names, aliases, slug words)
def key_map(nk):
    K = {}
    for x in REG:
        for n in [x["name"], x["slug"].replace("-", " ")] + x.get("aliases", []):
            if nk(n): K.setdefault(nk(n), x["slug"])
    return K
KM = {v: key_map(f) for v, f in NK.items()}
def slug_of(name, v="v3"): return KM[v].get(NK[v](name))

# ---------- gold rows -> entries ----------
class Pair: pass
P = []
for r in GOLD:   # slugs that consolidate.py merged away: follow the name (names and aliases survive as aliases of the survivor)
    for side in "ab":
        if r[side + "_slug"] not in SL: r[side + "_slug"] = slug_of(r[side + "_name"], "v4") or slug_of(r[side + "_name"]) or r[side + "_slug"]
GOLD = [r for r in GOLD if r["a_slug"] in SL and r["b_slug"] in SL]
for i, r in enumerate(GOLD):
    p = Pair(); p.__dict__.update(r); p.i = i
    p.merged_row = r["a_slug"] == r["b_slug"]
    A, B = SL.get(r["a_slug"]), SL.get(r["b_slug"])
    p.a_text = r["a_name"] + (": " + A["definition"] if A and A.get("definition") else "")
    p.b_text = r["b_name"] + (": " + B["definition"] if B and B.get("definition") else "")
    P.append(p)

# ---------- embeddings of the registry ----------
SLUGS = [x["slug"] for x in REG]; IDX = {s: i for i, s in enumerate(SLUGS)}
M = np.stack([embed(rtext(x)) for x in REG])
def qvec(text): return embed(text)
def rank_of(qv, partner, exclude):
    s = M @ qv
    if exclude: s[IDX[exclude]] = -9
    sp = s[IDX[partner]]; return int((s > sp).sum()) + 1, float(sp)
for p in P:
    # directions: (query vec, partner slug, excluded slug)
    p.dirs = []
    if p.merged_row: p.dirs.append((qvec(p.b_text), p.a_slug, None))                   # alias text vs its registry entry
    else: p.dirs += [(M[IDX[p.a_slug]], p.b_slug, p.a_slug), (M[IDX[p.b_slug]], p.a_slug, p.b_slug)]
    rs = [rank_of(*d) for d in p.dirs]; p.rank, p.sim = min(rs, key=lambda t: t[0])
    ta, tb = toks(p.a_name), toks(p.b_name); p.jac = len(ta & tb) / max(1, len(ta | tb))

def pct(n, d): return "  -  " if not d else f"{100 * n / d:4.0f}%"
def prf(tp, fp, fn): p = tp / (tp + fp) if tp + fp else float("nan"); r = tp / (tp + fn) if tp + fn else float("nan"); return p, r
def f(x): return " n/a" if x != x else f"{x:.2f}"

POS = [p for p in P if p.relation in ("same", "child_of")]
print(f"gold: {len(P)} pairs  " + ", ".join(f"{k} {sum(1 for p in P if p.relation == k)}" for k in ("same", "child_of", "different")) +
      f" | merged-by-pipeline rows {sum(p.merged_row for p in P)} | registry {len(REG)} concepts")

# ---------- (a) shortlist recall ----------
print("\n(a) shortlist recall on gold same/child_of pairs (e5 top-k with sim >= floor, either direction)  [mean kept neighbours per concept]")
S = M @ M.T; np.fill_diagonal(S, -9)
srt = -np.sort(-S, axis=1)[:, :16]
print("   floor    " + "".join(f"   k={k:<2}        " for k in (3, 4, 8, 16)))
for fl in (0.9, 0.85, 0.8, 0.0):
    row = f"   {fl:<5} "
    for k in (3, 4, 8, 16):
        hit = sum(1 for p in POS if p.rank <= k and p.sim >= fl); kept = float((srt[:, :k] >= fl).sum(1).mean())
        row += f"  {pct(hit, len(POS))} [{kept:4.1f}]"
    print(row)
lex = sum(1 for p in POS if p.jac >= 0.5)
print(f"   lexical (name-token jaccard >= 0.5): recall {pct(lex, len(POS))}; union with e5 k=8 floor 0.8: "
      f"{pct(sum(1 for p in POS if p.jac >= 0.5 or (p.rank <= 8 and p.sim >= 0.8)), len(POS))}")
print("   median partner rank " + str(int(np.median([p.rank for p in POS]))) + "; partner sim median %.3f; same-pair sims < 0.9: %s" %
      (np.median([p.sim for p in POS]), pct(sum(1 for p in POS if p.sim < 0.9), len(POS))))
dif = [p for p in P if p.relation == "different"]
print(f"   gold 'different' pairs inside e5 k=3 floor 0.9: {pct(sum(1 for p in dif if p.rank <= 3 and p.sim >= .9), len(dif))} (what the judge has to reject)")

# ---------- (b) judge ----------
JC = json.load(open(args.judge_cache)) if os.path.exists(args.judge_cache) else {}
JSYS = {"v3": 'For each pair of research ideas decide the relation. Return ONLY JSON {"r":[...]} with one word per pair in order: '
              "same (one idea, different wording) | child_of (A is a narrower case or variant of B) | parent_of (A is broader than B) | different.",
        "v4": 'For each pair of research ideas decide the relation. Return ONLY JSON {"r":[...]} with one word per pair in order: '
              "same = the two names denote the same technique, metric or setup (wording, plural, word order, 'model'/'method' suffix, or a "
              "vague vs a specific phrasing of the same thing); child_of = A is a narrower case, variant or component of B; parent_of = A is "
              "broader than B; different = anything else, including sibling alternatives (X vs its opposite or its competitor), a method vs "
              "its input/output/metric, and ideas that merely share a topic or words."}
def _label_v3_const(name):   # the live judge prompt of label_v3.py (that script is not importable: it runs on import)
    import ast
    t = ast.parse(open(os.path.join(ZOO, "scripts/pilot/label_v3.py")).read())
    return ast.literal_eval(next(n.value for n in t.body if isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") == name))
JSYS["v5"] = _label_v3_const("JUDGE_SYS")   # j2
JSYS["v5h"] = JSYS["v5s"] = JSYS["v5"]   # same j2 prompt through the Claude CLI: h = haiku, s = sonnet
def jkey(p): return p.a_name + " || " + p.b_name
def rejudge(v):
    import urllib.request, uuid, time
    env = dict(l.strip().split("=", 1) for l in open(os.path.join(ZOO, "secrets/env")) if "=" in l and not l.startswith("#"))
    key, sess = env["OPENCODE_GO_API_KEY"], str(uuid.uuid4()); tin = tout = 0; out = {}
    items = [(p, p.i % 2 == 1) for p in P]       # odd rows are shown swapped (B first) to cancel position bias
    for s in range(0, len(items), 12):
        ch = items[s:s + 12]
        txt = "\n".join(f"{n}. A = {(p.b_text if sw else p.a_text)}\n   B = {(p.a_text if sw else p.b_text)}" for n, (p, sw) in enumerate(ch))
        for _ in range(3):
            if v in ("v5h", "v5s"):
                try:
                    sys.path.insert(0, os.path.join(ZOO, "scripts/pilot")); import llm_claude
                    t, u = llm_claude.chat(JSYS[v], txt, "haiku" if v == "v5h" else "sonnet"); r = json.loads(t[t.find("{"): t.rfind("}") + 1])["r"]
                    tin += u["prompt_tokens"]; tout += u["completion_tokens"]
                    if len(r) == len(ch): break
                except Exception as e: print("retry", str(e)[:120]); time.sleep(3)
                continue
            req = {"model": "deepseek-v4.1-flash", "messages": [{"role": "system", "content": JSYS[v]}, {"role": "user", "content": txt}],
                   "max_tokens": 8000, "temperature": 0.1, "reasoning_effort": "low"}
            try:
                j = json.load(urllib.request.urlopen(urllib.request.Request("https://opencode.ai/zen/go/v1/chat/completions", json.dumps(req).encode(),
                    {"content-type": "application/json", "authorization": "Bearer " + key, "x-opencode-session": sess, "user-agent": "zoo-paper-extract/0.2"}), timeout=600))
                u = j.get("usage", {}); tin += u.get("prompt_tokens", 0); tout += u.get("completion_tokens", 0)
                t = j["choices"][0]["message"]["content"]; r = json.loads(t[t.find("{"): t.rfind("}") + 1])["r"]
                if len(r) == len(ch): break
            except Exception as e: print("retry", str(e)[:120]); time.sleep(3)
        else: continue
        for (p, sw), rel in zip(ch, r):
            if sw: rel = {"child_of": "parent_of", "parent_of": "child_of"}.get(rel, rel)
            out[jkey(p)] = rel
    JC[v] = out; json.dump(JC, open(args.judge_cache, "w"), indent=0, ensure_ascii=False)
    JC.setdefault("_usage", {})[v] = {"in": tin, "out": tout, "usd_est": round(tin * 0.14e-6 + tout * 0.55e-6, 4)}
    json.dump(JC, open(args.judge_cache, "w"), indent=0, ensure_ascii=False); print(f"judged {len(out)} pairs with {v}: {tin} in / {tout} out tokens, about ${tin * 0.14e-6 + tout * 0.55e-6:.3f}")
if args.rejudge: rejudge(args.rejudge)

def jrel(v, p): return JC.get(v, {}).get(jkey(p))
def conf(preds):          # preds: pair -> 'same'|'child_of'|'different'|None ; returns table lines
    tp = sum(1 for p, r in preds if r == "same" and p.relation == "same"); fp = sum(1 for p, r in preds if r == "same" and p.relation != "same")
    fn = sum(1 for p, r in preds if r != "same" and p.relation == "same")
    cl = [(p, r) for p, r in preds if p.relation == "child_of"]
    ctp = sum(1 for p, r in cl if r == "child_of"); clink = sum(1 for p, r in cl if r in ("child_of", "same"))
    pr, rc = prf(tp, fp, fn); return pr, rc, ctp, clink, len(cl), fp, fn
print("\n(b) judge vs gold (cached decisions on every gold pair; pairs shown in alternating order)")
print("   variant  same-P  same-R  same-F1  child_of exact  child_of linked  FP same  3-class acc")
for v in ("v3", "v4", "v5", "v5h", "v5s"):
    if v not in JC: print(f"   {v:<7}  (no cache)"); continue
    pr = [(p, ("child_of" if jrel(v, p) == "child_of" else jrel(v, p))) for p in P]
    pr = [(p, r or "different") for p, r in pr]
    P_, R_, ctp, cl_, n_c, fp, fn = conf(pr); f1 = 2 * P_ * R_ / (P_ + R_) if P_ + R_ else float("nan")
    acc = sum(1 for p, r in pr if (r == "parent_of" and p.relation == "different") or r == p.relation) / len(pr)
    print(f"   {v:<7}  {f(P_)}    {f(R_)}    {f(f1)}     {ctp}/{n_c}            {cl_}/{n_c}            {fp:<3}      {acc:.2f}")

# ---------- (c) final merge of the registry ----------
def ancestors(s):
    out, seen = [], set()
    while s and s not in seen: seen.add(s); s = SL.get(s, {}).get("parent"); out.append(s)
    return out
print("\n(c) registry final merge vs gold (name -> slug by registry names/aliases; child = a on b's parent chain)")
fin = []
for p in P:
    sa, sb = slug_of(p.a_name), slug_of(p.b_name)
    if sa and sb and sa == sb: r = "same"
    elif sa and sb and sb in ancestors(sa): r = "child_of"
    else: r = "different"
    fin.append((p, r))
P_, R_, ctp, cl_, n_c, fp, fn = conf(fin); f1 = 2 * P_ * R_ / (P_ + R_) if P_ + R_ else float("nan")
print(f"   same: P {f(P_)} R {f(R_)} F1 {f(f1)} (FP {fp}, FN {fn})   child_of exact {ctp}/{n_c}, linked-or-merged {cl_}/{n_c}")
sys.path.insert(0, os.path.join(ZOO, "py")); import obs   # pipeline observability (data/obs.db)
for _nm, _v in (("same-precision", P_), ("same-recall", R_), ("same-f1", f1)):
    if _v == _v: obs.eval_record("linking-gold", "registry-merge", _nm, _v)
for p, r in fin:
    if (r == "same") != (p.relation == "same") and (r == "same" or p.relation == "same"):
        print(f"     {'FP' if r == 'same' else 'FN'} {p.relation:9} {p.a_name[:44]!r} ~ {p.b_name[:44]!r}")

# ---------- (d) pipeline simulation ----------
print("\n(d) pipeline simulation on gold: name match, else shortlist -> cached judge. rows: name-key / shortlist / judge prompt")
print("   config                                       same-P same-R  F1   link-R link-FP(of %d)  child-linked  judge pairs per concept" % len(dif))
def sim(nk, k, fl, lexical, v):
    out = []
    for p in P:
        if NK[nk](p.a_name) == NK[nk](p.b_name): out.append((p, "same")); continue
        sl = (p.rank <= k and p.sim >= fl) or (lexical and p.jac >= 0.5)
        r = jrel(v, p) if sl else None
        out.append((p, "same" if r == "same" else ("child_of" if r in ("child_of", "parent_of") else "different")))
    return out
def cost(k, fl, lexical):   # mean judge pairs per concept: e5 neighbours kept (+ lexical neighbours)
    kept = (srt[:, :k] >= fl).sum(1).astype(float)
    if lexical:
        T = [toks(x["name"]) for x in REG]; inv = {}
        for i, t in enumerate(T):
            for w in t: inv.setdefault(w, []).append(i)
        extra = []
        for i in range(0, len(REG), 8):
            c = {}
            for w in T[i]:
                for j in inv.get(w, []): c[j] = c.get(j, 0) + 1
            extra.append(sum(1 for j, m in c.items() if j != i and m / len(T[i] | T[j]) >= 0.5))
        return float(kept.mean() + np.mean(extra))
    return float(kept.mean())
CFG = [("v3", 3, 0.9, False, "v3"), ("v4", 3, 0.9, False, "v3"), ("v4", 4, 0.85, False, "v3"), ("v4", 4, 0.85, True, "v3"), ("v4", 5, 0.85, True, "v3"),
       ("v4", 8, 0.8, False, "v3"), ("v4", 8, 0.8, True, "v3"), ("v4", 16, 0.0, True, "v3"), ("v4", 4, 0.85, True, "v4")]
for nk, k, fl, lx, v in CFG:
    if v not in JC: continue
    pr = sim(nk, k, fl, lx, v); P_, R_, ctp, cl_, n_c, fp, fn = conf(pr); f1 = 2 * P_ * R_ / (P_ + R_) if P_ + R_ else float("nan")
    lr = sum(1 for p, r in pr if p.relation != "different" and r != "different"); lfp = sum(1 for p, r in pr if p.relation == "different" and r != "different")
    print(f"   {nk} k={k:<2} floor={fl:<4} lex={int(lx)} judge={v}   {f(P_)}   {f(R_)}  {f(f1)}   {pct(lr, len(POS))}   {lfp:<3}            {cl_}/{n_c:<3}        {cost(k, fl, lx):.1f}")
print("   (baseline = first row, today's label_v3.py: v3 key, k=3, floor 0.9, v3 prompt)")
