"""Parse re-audit sampler, seed 2028: 30 LaTeX chunks (24 non-table + 6 table) + 10 pdf-1 fallback chunks, over all parsed papers.
usage: python3 scripts/audit/sample_parse6.py  -> tests/audit/packets_p6/parse.jsonl"""
import glob, json, os, random, re, subprocess, sys, tarfile
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
sys.argv = sys.argv[:1]
src = open(os.path.join(ZOO, "scripts/audit/sample.py")).read()
head = src.split("# ---------------- a. parse ----------------")[1].split("doc = {}")[0]   # reuse tex_of/locate/raw_span verbatim
import re as _re
g = {"os": os, "re": re, "glob": glob, "tarfile": tarfile, "json": json}
exec("def clip(s, n): s = s or ''; return s if len(s) <= n else s[:n] + ' ...[cut]'\n" + head, g)
RNG = random.Random(2028)
def clip(s, n): s = s or ""; return s if len(s) <= n else s[:n] + " ...[cut]"
docs = {}
for f in sorted(glob.glob(ZOO + "/library/arxiv/*/*/parsed/doc.json")):
    pdir = os.path.dirname(os.path.dirname(f)); docs[os.path.basename(pdir)] = (pdir, json.load(open(f)))
print("papers", len(docs))
lat = [(a, p, c) for a, (p, d) in docs.items() if d["version"] == "latex-6" and g["tex_of"](p) for c in d["chunks"] if len(c.get("text") or "") > 60]
pdf = [(a, p, c) for a, (p, d) in docs.items() if d["version"] == "pdf-1" for c in d["chunks"] if len(c.get("text") or "") > 60]
tabs = [x for x in lat if x[2]["kind"] == "table"]; oth = [x for x in lat if x[2]["kind"] != "table"]
pick = RNG.sample(oth, 24) + RNG.sample(tabs, 6) + RNG.sample(pdf, 10)
_pdf = {}
def pdftxt(pdir):
    if pdir not in _pdf:
        p = glob.glob(pdir + "/v*/paper.pdf"); _pdf[pdir] = subprocess.run(["pdftotext", "-layout", sorted(p)[-1], "-"], capture_output=True, text=True).stdout if p else ""
    return _pdf[pdir]
rows = []
for k, (a, p, c) in enumerate(pick):
    d = docs[a][1]; r = {"id": f"p6-{k:02d}", "paper": a, "parser": d["version"], "anchor": c["anchor"], "kind": c["kind"], "section": c.get("section"), "role": c.get("role"), "text": clip(c["text"], 1500)}
    if c["kind"] == "table": r["table"] = clip(json.dumps(c.get("table"), ensure_ascii=False), 2500)
    if d["version"] == "latex-6": s = g["raw_span"](p, c); r["source"] = s or "NOT_FOUND"; 
    else:
        t = pdftxt(p); w = re.findall(r"[A-Za-z]{4,}", c["text"])[:6]; pos = -1
        pat = re.compile(r"\W+".join(map(re.escape, w[:4]))) if len(w) >= 4 else None
        m = pat.search(t) if pat else None
        r["source"] = {"raw": clip(t[max(0, m.start() - 200): m.start() + 2200], 2400)} if m else "NOT_FOUND"
    if isinstance(r["source"], dict): r["source"]["raw"] = clip(r["source"]["raw"], 3200)
    rows.append(r)
with open(ZOO + "/tests/audit/packets_p6/parse.jsonl", "w") as f:
    for r in rows: f.write(json.dumps(r, ensure_ascii=False) + "\n")
print(len(rows), sum(r["source"] == "NOT_FOUND" for r in rows), "not found")
