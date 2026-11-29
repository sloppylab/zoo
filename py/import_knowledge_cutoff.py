#!/usr/bin/env python3
"""Knowledge cutoffs stated by providers, never guessed. Only fills models.knowledge_cutoff when empty.
usage: py/import_knowledge_cutoff.py fetch   OpenRouter /api/v1/models `knowledge_cutoff` (provider-reported metadata) mapped to registry models via or_model_snapshots.or_id,
                                              plus Anthropic's models overview page (Reliable knowledge cutoff / Training data cutoff rows); writes seeds/knowledge_cutoffs.csv
       py/import_knowledge_cutoff.py apply   writes the seed into models.knowledge_cutoff (empty only; idempotent)
Seed columns: slug,knowledge_cutoff,source,note. Rows hand-added to the seed from model cards / system cards are kept by fetch."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, html, json, pgdb, re, urllib.request
SEED = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "seeds", "knowledge_cutoffs.csv")
HDR = "# slug,knowledge_cutoff,source,note: provider-stated knowledge cutoffs (no guesses). Written by py/import_knowledge_cutoff.py fetch (rows with source not starting https://openrouter.ai or https://platform.claude.com are hand-added and kept).\n"
OR = "https://openrouter.ai/api/v1/models"; ANT = "https://platform.claude.com/docs/en/about-claude/models/overview"
MON = {m: i + 1 for i, m in enumerate("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split())}

def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "zoo-registry"}), timeout=60) as r: return r.read().decode()

def fetch():
    db = pgdb.connect("x"); rows = {}
    ids = {}
    for or_id, slug in db.execute("SELECT DISTINCT s.or_id, m.slug FROM or_model_snapshots s JOIN models m ON m.id=s.model_id"): ids.setdefault(or_id, slug)
    slugs = {r[0] for r in db.execute("SELECT slug FROM models")}
    for m in json.loads(get(OR))["data"]:       # id -> slug: via or_model_snapshots, else the exact slug equal to the id's model part (no fuzzy matching)
        if m["id"].endswith(":batch"): continue
        if m["id"] not in ids and m["id"].split("/")[-1].lower() in slugs: ids[m["id"]] = m["id"].split("/")[-1].lower()
        if m.get("knowledge_cutoff") and m["id"] in ids: rows[ids[m["id"]]] = [ids[m["id"]], m["knowledge_cutoff"], OR, "OpenRouter model metadata knowledge_cutoff for " + m["id"]]
    t = re.sub(r"<script.*?</script>|<style.*?</style>", "", get(ANT), flags=re.S)
    L = [l.strip() for l in html.unescape(re.sub(r"<[^>]+>", "\n", t)).split("\n") if l.strip()]
    try:
        names = [l for l in L[:90] if re.match(r"Claude (Fable|Opus|Sonnet|Haiku) [\d.]+$", l)][:4]
        i = L.index("Training data cutoff"); vals = L[i + 1:i + 1 + len(names)]
        for n, v in zip(names, vals):
            mo = re.match(r"(\w{3}) (\d{4})$", v)
            if mo: slug = n.lower().replace("claude ", "claude-").replace(" ", "-"); rows[slug] = [slug, f"{mo[2]}-{MON[mo[1]]:02d}", ANT, f"{n}: Training data cutoff row of the models overview ('{v}')"]
    except ValueError: print("anthropic table not found")
    keep = []
    if os.path.exists(SEED):
        for r in csv.reader(l for l in open(SEED) if not l.startswith("#")):
            if r[0] != "slug" and not r[2].startswith((OR, ANT)): keep.append(r)
    with open(SEED, "w") as f:
        f.write(HDR); w = csv.writer(f, lineterminator="\n"); w.writerow(["slug", "knowledge_cutoff", "source", "note"]); w.writerows(keep + sorted(rows.values()))
    print("rows", len(rows) + len(keep))

def apply():
    db = pgdb.connect("x"); n = 0
    for s in csv.DictReader(l for l in open(SEED) if not l.startswith("#")):
        n += db.execute("UPDATE models SET knowledge_cutoff=? WHERE slug=? AND coalesce(knowledge_cutoff,'')=''", (s["knowledge_cutoff"], s["slug"])).rowcount
    db.commit(); print("knowledge_cutoff set", n)

if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("fetch", "apply"): sys.exit(__doc__)
    fetch() if sys.argv[1] == "fetch" else apply()
