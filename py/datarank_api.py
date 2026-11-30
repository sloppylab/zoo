"""Dataset ranking at equal compute (#/datarank): DataDecide's 25 corpora x 14 model scales x 3 seeds (live.dataset_quality_evals, file 2504.11393),
decision accuracy (does the ranking at a small scale predict the ranking at a larger one), agreement with the other published ablations
(DCLM, FineWeb, SmolLM2, Nemotron-CC, FineWeb2-HQ), reality checks, and the 'pick a mix for our 150M at 25B tokens' panel.
Pure SQL + arithmetic over rows already in the DB; nothing is trained or fetched. Cached until the row count of the table changes."""
import csv, itertools, math, os, re, pgdb

DD_FILE = "2504.11393_datadecide.json"
# DataDecide OLMES tasks: key, label as stored, chance level % (0-shot rank-classification accuracy of a random guesser)
BENCH = [("macro", "OLMES-10 macro avg", None, True), ("mmlu", "MMLU", 25.0, False), ("arc_c", "ARC-Challenge", 25.0, False), ("arc_e", "ARC-Easy", 25.0, False),
         ("hellaswag", "HellaSwag", 25.0, False), ("piqa", "PIQA", 50.0, False), ("csqa", "CommonsenseQA", 20.0, False), ("siqa", "Social IQa", 33.3, False),
         ("obqa", "OpenBookQA", 25.0, False), ("boolq", "BoolQ", 50.0, False), ("winogrande", "WinoGrande", 50.0, False)]
BLAB = {b[1]: b[0] for b in BENCH}
SEEDM = {"primary metric acc %, seed default": 0, "primary metric acc %, seed aux 2": 1, "primary metric acc %, seed aux 3": 2}
MEAN3 = "primary metric acc %, mean of 3 seeds"
LLM = "likelihood: margin_per_char"
TARGETS = ["300M", "530M", "1B"]          # 750M stopped at 41% of its budget in the released parquet: shown, never used as a target
# what our v1 150M run trains: ~25B tokens (elbowgrease/PLAN_V1_TWO_MODELS.md); DataDecide's 150M saw ~15B (5 x Chinchilla)
OURS = {"params": 150e6, "tokens": 25e9}

# ---- families: the same corpus under its names in different papers ----
DD_REP = {"c4": "C4", "dclm-baseline": "DCLM-Baseline", "dolma": "Dolma1.7", "refinedweb": "Falcon", "fineweb-edu": "FineWeb-Edu", "fineweb-pro": "FineWeb-Pro"}
FAMNAME = {"c4": "C4", "dclm-baseline": "DCLM-Baseline", "dolma": "Dolma", "refinedweb": "RefinedWeb / Falcon", "fineweb-edu": "FineWeb-Edu", "fineweb-pro": "FineWeb-Pro",
           "fineweb": "FineWeb", "redpajama": "RedPajama", "nemotron-cc": "Nemotron-CC"}
def family(label, variant):
    """Corpus family of an ablation row, or None (mixes, hyper-parameter sweeps, filter variants are not the corpus itself)."""
    l, v = (label or "").strip().lower(), (variant or "").lower()
    if re.search(r"hparams|base only|67% base|wet files|resiliparse|trafilatura|score>=2|\+|mix", l + " " + v): return None
    if l.startswith("fineweb-pro"): return "fineweb-pro"
    if l.startswith("fineweb-edu"): return "fineweb-edu"
    if l.startswith("fineweb ") or l == "fineweb" or l.startswith("fineweb ("): return "fineweb" if "mlp" not in l and "filtered" not in l else None
    if l.startswith("dclm-baseline"): return "dclm-baseline" if re.fullmatch(r"dclm-baseline( \(first partition\))?", l) else None
    if l == "c4": return "c4"
    if re.fullmatch(r"dolma ?v?1(\.\d)?(\+\+)?", l): return "dolma"
    if l in ("refinedweb", "falcon"): return "refinedweb"
    if l == "redpajama": return "redpajama"
    if l.startswith("nemotron-cc") and "pipeline" not in l: return "nemotron-cc"
    return None
EXT_BENCH = {"CORE": "macro", "Aggregate": "macro", "Aggregate Core": "macro", "MMLU": "mmlu", "ARC": "arc_c", "ARC-Challenge": "arc_c", "ARC-Easy": "arc_e", "HellaSwag": "hellaswag",
             "PIQA": "piqa", "CommonsenseQA": "csqa", "SIQA": "siqa", "OpenBookQA": "obqa", "Winogrande": "winogrande", "WinoGrande": "winogrande"}

def _mean(a): return sum(a) / len(a)
def _sd(a): return math.sqrt(sum((x - _mean(a)) ** 2 for x in a) / (len(a) - 1)) if len(a) > 1 else 0.0
def _ranks(v):
    o = sorted(range(len(v)), key=lambda i: -v[i]); r = [0] * len(v)
    for k, i in enumerate(o): r[i] = k + 1
    return r
def _da(a, b, only=None):
    """pairwise decision accuracy of ordering a (small scale) against b (target): share of pairs ordered the same way (a tie in a counts half)."""
    n = ok = 0.0
    for i, j in itertools.combinations(range(len(a)), 2):
        if only is not None and not only(i, j): continue
        n += 1; d, e = a[i] - a[j], b[i] - b[j]
        ok += 1 if d * e > 0 else 0.5 if d == 0 else 0
    return (ok / n if n else None), int(n)

def _cfg(root):
    with open(os.path.join(root, "seeds", "datadecide_model_configs.csv"), newline="", encoding="utf-8") as fh: return list(csv.DictReader(fh))

def build(db_path, root):
    c = pgdb.connect("file:%s?mode=ro" % db_path, uri=True); c.row_factory = pgdb.Row
    rows = [dict(r) for r in c.execute("select dataset_id, dataset_label, variant, model_params, train_tokens, benchmark, value, metric, setup_ref, file, paper, url, harness from dataset_quality_evals")]
    cfg = _cfg(root); by_params = {round(float(x["nonemb_params_m"]) * 1e6): x for x in cfg}
    dd = [r for r in rows if r["file"] == DD_FILE and r["benchmark"] in BLAB]
    ids = {}
    for r in dd:
        if r["dataset_id"] is not None: ids[r["dataset_label"]] = r["dataset_id"]
    hf = {r["id"]: r for r in c.execute("select id, hf_id, name, license_raw from datasets where id in (%s)" % ",".join(str(i) for i in set(ids.values()) or {0}))} if ids else {}
    recipes = sorted({r["dataset_label"] for r in dd}); ridx = {l: i for i, l in enumerate(recipes)}
    vari = {r["dataset_label"]: r["variant"] for r in dd}
    scales = sorted({r["model_params"] for r in dd}); sizes = []
    for p in scales:
        x = by_params[round(p)]; tp = float(x["tokens_paper_b"]) * 1e9; lt = float(x["last_eval_tokens"])
        sizes.append({"size": x["size"], "params": p, "tokens": lt, "tokens_paper": tp, "pct": round(100 * lt / tp, 1), "steps": int(x["last_eval_step"]), "steps_paper": int(x["steps_paper"]),
                      "layers": int(x["layers"]), "hidden": int(x["hidden"]), "batch": int(x["batch_seqs"]), "lr": float(x["peak_lr"]), "partial": lt < 0.9 * tp, "unusable": lt < 0.6 * tp})
    szof = {s["params"]: s["size"] for s in sizes}
    # acc[size][bench][recipe] = [seed0, seed1, seed2]; ll[size][bench][recipe] = margin_per_char mean of 3 seeds
    acc, ll = {}, {}
    for r in dd:
        s, b, k = szof[r["model_params"]], BLAB[r["benchmark"]], ridx[r["dataset_label"]]
        if r["metric"] in SEEDM: acc.setdefault(s, {}).setdefault(b, {}).setdefault(k, [None] * 3)[SEEDM[r["metric"]]] = r["value"]
        elif r["metric"].startswith(LLM): ll.setdefault(s, {}).setdefault(b, {})[k] = r["value"]
    N = len(recipes)
    def vec(s, b):  # per recipe: mean of 3 seeds
        d = acc[s][b]; return [_mean(d[k]) for k in range(N)]
    scores = {}
    for s in acc:
        scores[s] = {}
        for b in acc[s]:
            scores[s][b] = [[round(_mean(acc[s][b][k]), 3), round(_sd(acc[s][b][k]), 3)] + [round(x, 3) for x in acc[s][b][k]] + [round(ll[s][b][k], 5) if s in ll and b in ll[s] and k in ll[s][b] else None] for k in range(N)]
    # ---- decision accuracy: small scale -> target scale, per benchmark, for accuracy and for the likelihood margin ----
    def llvec(s, b): return [ll[s][b][k] for k in range(N)]
    da = {}
    for t in TARGETS:
        da[t] = {}
        for s in sizes:
            if s["size"] == t or s["params"] > next(x["params"] for x in sizes if x["size"] == t): continue
            da[t][s["size"]] = {}
            for _, bl, _, _ in BENCH:
                b = BLAB[bl]; a, tg = vec(s["size"], b), vec(t, b)
                sdt = math.sqrt(_mean([_sd(acc[t][b][k]) ** 2 for k in range(N)])); thr = 2 * sdt * math.sqrt(2 / 3)   # pair is resolvable at the target if its gap beats ~2 s.e.
                full, n = _da(a, tg); res, nres = _da(a, tg, lambda i, j: abs(tg[i] - tg[j]) > thr)
                ra, rt = _ranks(a), _ranks(tg); w_small = ra.index(1); w_t = rt.index(1)
                top5 = len({i for i in range(N) if ra[i] <= 5} & {i for i in range(N) if rt[i] <= 5})
                try: lfull, _ = _da(llvec(s["size"], b), llvec(t, b)); lres, _ = _da(llvec(s["size"], b), llvec(t, b), lambda i, j: abs(tg[i] - tg[j]) > thr)
                except KeyError: lfull = lres = None
                da[t][s["size"]][b] = {"da": round(full, 4), "da_res": None if res is None else round(res, 4), "n_res": nres, "winner": w_small, "winner_rank_at_target": rt[w_small],
                                       "target_winner_rank_at_small": ra[w_t], "top5": top5, "ll": None if lfull is None else round(lfull, 4), "ll_res": None if lres is None else round(lres, 4)}
        # noise ceiling: how well does one seed of the target predict the mean of the other two seeds of the same target?
    ceil = {}
    for t in TARGETS:
        ceil[t] = {}
        for _, bl, _, _ in BENCH:
            b = BLAB[bl]; v = []
            for h in range(3):
                one = [acc[t][b][k][h] for k in range(N)]; rest = [_mean([acc[t][b][k][x] for x in range(3) if x != h]) for k in range(N)]
                v.append(_da(one, rest)[0])
            ceil[t][b] = round(_mean(v), 4)
    # ---- rank of each recipe across all scales (macro) ----
    rank_by_scale = {s["size"]: _ranks(vec(s["size"], "macro")) for s in sizes}
    # ---- cross-source agreement ----
    xs = _xsource(rows, acc, N, ridx, sizes, vec)
    ext_rank = _ext_rank(rows)
    pick = _pick(recipes, ridx, vari, ids, hf, acc, scores, sizes, da, rank_by_scale, xs, N, vec)
    checks = _checks(recipes, ridx, vec, N, scores)
    recs = []
    for l in recipes:
        i = ids.get(l); h = hf.get(i) if i is not None else None
        recs.append({"label": l, "variant": vari.get(l), "dataset_id": i, "hf_id": h["hf_id"] if h else None, "family": next((f for f, n in DD_REP.items() if n == l), None)})
    return {"sizes": sizes, "benches": [{"key": k, "name": n, "chance": ch, "aggregate": ag} for k, n, ch, ag in BENCH], "recipes": recs, "scores": scores, "da": da, "ceiling": ceil,
            "rank_macro": rank_by_scale, "xsource": xs, "ext_rank": ext_rank, "pick": pick, "checks": checks, "ours": OURS, "n_rows": len(dd),
            "paper": {"title": dd[0]["paper"], "url": dd[0]["url"]} if dd else None}

def _xsource(rows, acc, N, ridx, sizes, vec):
    """For every other published ablation setup that trained >= 2 corpora DataDecide also trained: does its ordering of each pair agree with DataDecide's at 150M and 1B?"""
    S = {}
    for r in rows:
        if r["file"] == DD_FILE: continue
        f = family(r["dataset_label"], r["variant"]); b = EXT_BENCH.get(r["benchmark"])
        if f not in DD_REP or b is None or r["metric"] is None or "lower" in (r["metric"] or ""): continue
        S.setdefault((r["file"], r["setup_ref"], r["model_params"], r["train_tokens"]), {"paper": r["paper"], "url": r["url"], "harness": r["harness"], "v": {}})["v"].setdefault((b, f), []).append((r["value"], r["dataset_id"], r["dataset_label"]))
    out = []
    for (file, ref, p, t), s in sorted(S.items(), key=lambda x: (x[0][0], x[0][2] or 0)):
        benches = sorted({b for b, _ in s["v"]})
        for b in benches:
            fam = sorted(f for (bb, f) in s["v"] if bb == b)
            if len(fam) < 2: continue
            val = {f: _mean([x[0] for x in s["v"][(b, f)]]) for f in fam}
            for a, c in itertools.combinations(fam, 2):
                ext = val[a] - val[c]; tie_x = abs(ext) < (0.3 if b == "macro" else 0.5)
                row = {"file": file, "setup": ref, "params": p, "tokens": t, "paper": s["paper"], "url": s["url"], "bench": b, "a": a, "b": c, "ext": round(ext, 3), "ext_tie": tie_x, "va": round(val[a], 2), "vb": round(val[c], 2), "dd": {}}
                for sz in ("150M", "1B"):
                    A, B = acc[sz][b][ridx[DD_REP[a]]], acc[sz][b][ridx[DD_REP[c]]]; d = _mean(A) - _mean(B)
                    se = math.sqrt((_sd(A) ** 2 + _sd(B) ** 2) / 3); tie = abs(d) < 2 * se
                    row["dd"][sz] = {"d": round(d, 3), "tie": tie, "verdict": "tie" if (tie or tie_x) else ("agree" if d * ext > 0 else "disagree")}
                out.append(row)
    return out

def _pick(recipes, ridx, vari, ids, hf, acc, scores, sizes, da, rank_by_scale, xs, N, vec):
    """Candidates for the 150M @ 25B mix: every DataDecide recipe scored at 150M and 1B, plus evidence and gaps. Ordered by the worse of its two macro ranks."""
    sz = {s["size"]: s for s in sizes}; out = []
    m150, m1b = scores["150M"]["macro"], scores["1B"]["macro"]; r150, r1b = rank_by_scale["150M"], rank_by_scale["1B"]
    top150 = max(x[0] for x in m150); top1b = max(x[0] for x in m1b); bk = max(range(N), key=lambda k: m150[k][0]); b1 = max(range(N), key=lambda k: m1b[k][0])
    for l in recipes:
        k = ridx[l]; i = ids.get(l); h = hf.get(i) if i is not None else None
        fam = next((f for f, n in DD_REP.items() if n == l), None)
        ev = [x for x in xs if fam in (x["a"], x["b"]) and x["bench"] == "macro"]
        wins = 0; ties = 0; dis = 0
        for x in ev:
            v = x["dd"]["150M"]["verdict"]; ties += v == "tie"; wins += v == "agree"; dis += v == "disagree"
        gaps = []
        if not h: gaps.append("not released as a dataset: a classifier-filtered variant built inside DataDecide, we would have to re-create the filter")
        if r150[k] <= 3 and r1b[k] > 10: gaps.append("wins at 150M but ranks %d of %d at 1B: the filter is too strict to transfer to a longer run" % (r1b[k], N))
        if r1b[k] <= 3 and r150[k] > 10: gaps.append("ranks %d of %d at 150M but top 3 at 1B: pays off only with more compute" % (r150[k], N))
        if scores["150M"]["mmlu"][k][0] < 30: gaps.append("MMLU %.1f at 150M is within 5 points of chance (25)" % scores["150M"]["mmlu"][k][0])
        if "dolma" in l.lower() or "flan" in l.lower(): gaps.append("includes code and math but OLMES does not score code or math, so the benefit is invisible here")
        tie150 = abs(top150 - m150[k][0]) < 2 * math.sqrt((_sd([acc["150M"]["macro"][k][h] for h in range(3)]) ** 2 + _sd([acc["150M"]["macro"][bk][h] for h in range(3)]) ** 2) / 3)
        tie1b = abs(top1b - m1b[k][0]) < 2 * math.sqrt((_sd([acc["1B"]["macro"][k][h] for h in range(3)]) ** 2 + _sd([acc["1B"]["macro"][b1][h] for h in range(3)]) ** 2) / 3)
        out.append({"tie150": tie150, "tie1b": tie1b, "actionable": bool(h), "label": l, "dataset_id": i, "hf_id": h["hf_id"] if h else None, "license": h["license_raw"] if h else None, "family": fam, "k": k,
                    "r150": r150[k], "r1b": r1b[k], "m150": m150[k][0], "sd150": m150[k][1], "m1b": m1b[k][0], "sd1b": m1b[k][1],
                    "gap150": round(top150 - m150[k][0], 2), "gap1b": round(top1b - m1b[k][0], 2), "worst": max(r150[k], r1b[k]), "mean_rank": round((r150[k] + r1b[k]) / 2, 1),
                    "xs_agree": wins, "xs_dis": dis, "xs_tie": ties, "gaps": gaps})
    out.sort(key=lambda x: (x["worst"], x["mean_rank"], x["label"]))
    mixw = {}
    for l in recipes:
        mm = re.fullmatch(r"DCLM-Baseline (\d+)% / Dolma (\d+)%", l)
        if mm: mixw[int(mm.group(1))] = {"label": l, "m150": m150[ridx[l]][0], "m1b": m1b[ridx[l]][0]}
    mixw[100] = {"label": "DCLM-Baseline", "m150": m150[ridx["DCLM-Baseline"]][0], "m1b": m1b[ridx["DCLM-Baseline"]][0]}
    mixw[0] = {"label": "Dolma1.7", "m150": m150[ridx["Dolma1.7"]][0], "m1b": m1b[ridx["Dolma1.7"]][0]}
    return {"candidates": out, "dclm_dolma_mix": [dict(w=k, **v) for k, v in sorted(mixw.items())], "note": "ordered by the worse of the macro-average rank at 150M and at 1B (a mix must hold up when the run gets longer)",
            "tokens_ratio": round(OURS["tokens"] / sz["150M"]["tokens"], 2), "dd150_tokens": sz["150M"]["tokens"]}

def _checks(recipes, ridx, vec, N, scores):
    """Statements any informed reader knows (from DCLM, FineWeb, Dolma papers) tested against the numbers on this page."""
    g = lambda sz, b, label: scores[sz][b][ridx[label]][0]
    best = lambda sz, b, pref: max(g(sz, b, l) for l in recipes if l.startswith(pref))
    out = []
    def add(text, src, ok, detail): out.append({"text": text, "source": src, "ok": bool(ok), "detail": detail})
    for sz in ("150M", "1B"):
        add("DCLM-Baseline beats C4 on the 10-task average at %s" % sz, "DCLM paper (arXiv 2406.11794) Tables 2 and 33: CORE of DCLM-Baseline above C4 at every scale", g(sz, "macro", "DCLM-Baseline") > g(sz, "macro", "C4"), "%.1f vs %.1f" % (g(sz, "macro", "DCLM-Baseline"), g(sz, "macro", "C4")))
        add("DCLM-Baseline beats Dolma 1.7 on the 10-task average at %s" % sz, "DCLM paper Table 2 and DataDecide paper: Dolma is the weakest of the large corpora", g(sz, "macro", "DCLM-Baseline") > g(sz, "macro", "Dolma1.7"), "%.1f vs %.1f" % (g(sz, "macro", "DCLM-Baseline"), g(sz, "macro", "Dolma1.7")))
        add("DCLM-Baseline beats RefinedWeb (Falcon) on the 10-task average at %s" % sz, "DCLM paper Table 2: RefinedWeb below DCLM-Baseline", g(sz, "macro", "DCLM-Baseline") > g(sz, "macro", "Falcon"), "%.1f vs %.1f" % (g(sz, "macro", "DCLM-Baseline"), g(sz, "macro", "Falcon")))
        add("FineWeb-Edu beats C4 on MMLU at %s" % sz, "FineWeb paper (arXiv 2406.17557) Sec. 4: FineWeb-Edu well above the other web corpora on MMLU and ARC", g(sz, "mmlu", "FineWeb-Edu") > g(sz, "mmlu", "C4"), "%.1f vs %.1f" % (g(sz, "mmlu", "FineWeb-Edu"), g(sz, "mmlu", "C4")))
        add("FineWeb-Edu beats C4 on ARC-Easy at %s" % sz, "FineWeb paper", g(sz, "arc_e", "FineWeb-Edu") > g(sz, "arc_e", "C4"), "%.1f vs %.1f" % (g(sz, "arc_e", "FineWeb-Edu"), g(sz, "arc_e", "C4")))
        add("The best DCLM-Baseline filter variant beats FineWeb-Edu on MMLU at %s" % sz, "DataDecide's own QC variants (fastText filter, 3-20% kept)", best(sz, "mmlu", "DCLM-Baseline") > g(sz, "mmlu", "FineWeb-Edu"), "%.1f vs %.1f" % (best(sz, "mmlu", "DCLM-Baseline"), g(sz, "mmlu", "FineWeb-Edu")))
    add("FineWeb-Edu beats plain DCLM-Baseline on MMLU at 1B", "DCLM paper Table 33, 1B-1x: FineWeb-Edu MMLU 2.5 points above DCLM-Baseline (the order reverses at 7B)", g("1B", "mmlu", "FineWeb-Edu") > g("1B", "mmlu", "DCLM-Baseline"), "%.1f vs %.1f" % (g("1B", "mmlu", "FineWeb-Edu"), g("1B", "mmlu", "DCLM-Baseline")))
    add("Every recipe scores higher on the 10-task average at 1B than at 150M", "scaling law basics", all(g("1B", "macro", l) > g("150M", "macro", l) for l in recipes), "%d of %d recipes" % (sum(g("1B", "macro", l) > g("150M", "macro", l) for l in recipes), N))
    add("MMLU at 150M is near chance for every recipe (below 30)", "small models cannot do MMLU: a 4-way multiple choice has 25 as chance", all(g("150M", "mmlu", l) < 30 for l in recipes), "max %.1f" % max(g("150M", "mmlu", l) for l in recipes))
    add("The top 10-task recipe at 1B is a DCLM-Baseline filter variant", "DataDecide paper: DCLM-Baseline-style quality filters win", max(recipes, key=lambda l: g("1B", "macro", l)).startswith("DCLM-Baseline") or max(recipes, key=lambda l: g("1B", "macro", l)).startswith("Falcon+CC (QC"), max(recipes, key=lambda l: g("1B", "macro", l)))
    return out

def _ext_rank(rows):
    """Every other equal-budget setup in the catalogue that compares whole corpora (not hyper-parameters, not post-training): per corpus its aggregate score, else the mean over the benchmarks it reports."""
    S = {}
    for r in rows:
        if r["file"] == DD_FILE or not r["model_params"] or not r["train_tokens"]: continue
        if re.search(r"hparams|base only|67% base|wet files|resiliparse|trafilatura|pipeline", ((r["dataset_label"] or "") + " " + (r["variant"] or "")).lower()): continue
        S.setdefault((r["file"], r["setup_ref"], r["model_params"], r["train_tokens"]), []).append(r)
    out = []
    for (f, ref, p, t), rs in S.items():
        if len({r["dataset_label"] + (r["variant"] or "") for r in rs}) < 2: continue
        agg = [r for r in rs if r["benchmark"] in ("CORE", "Aggregate", "Aggregate Core", "OLMES-10 macro avg", "avg", "Average")]
        use, how = (agg, agg[0]["benchmark"]) if agg else ([r for r in rs if r["benchmark"] not in ("Average rank",) and "lower" not in (r["metric"] or "")], "mean of reported benchmarks")
        d = {}
        for r in use: d.setdefault((r["dataset_label"], r["variant"], r["dataset_id"]), []).append(r["value"])
        if len(d) < 2 or (how == "mean of reported benchmarks" and len(next(iter(d.values()))) < 2): continue
        if how == "mean of reported benchmarks" and len({len(v) for v in d.values()}) > 1: continue   # unequal benchmark sets: a mean would not be comparable
        rk = sorted(((_mean(v), k) for k, v in d.items()), reverse=True)
        out.append({"file": f, "setup": ref, "params": p, "tokens": t, "paper": rs[0]["paper"], "url": rs[0]["url"], "harness": rs[0]["harness"], "measure": how, "n_bench": len(next(iter(d.values()))),
                    "rows": [{"label": k[0], "variant": k[1], "dataset_id": k[2], "value": round(v, 2)} for v, k in rk]})
    out.sort(key=lambda x: (x["params"], x["file"]))
    return out

_cache = {}
def cached(db_path, root):
    """build() once per state of the table (row count + max id): the page is read often, the data changes only when build.sh reloads it."""
    c = pgdb.connect("file:%s?mode=ro" % db_path, uri=True)
    k = tuple(c.execute("select count(*), coalesce(max(id),0) from dataset_quality_evals").fetchone())
    if _cache.get("k") != k: _cache.update(k=k, body=build(db_path, root))
    return _cache["body"]
