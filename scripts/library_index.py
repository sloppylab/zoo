#!/usr/bin/env python3
"""Offline reading list: library/index.html with every paper that has a local PDF (title, date, authors, abstract,
what it is linked to in the registry, link to the PDF). Works without network; open the file in a browser.
usage: python3 -I scripts/library_index.py registry.db library [ids.txt]   (ids.txt: priority order, one id per line)"""
import os, sys; sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'py'))
import html, json, os, pgdb, sys

db = pgdb.connect(f"file:{sys.argv[1]}?mode=ro", uri=True)
lib = sys.argv[2]
order = [l.strip() for l in open(sys.argv[3])] if len(sys.argv) > 3 else []
rank = {a: i for i, a in enumerate(order)}


def pdf_of(aid):
    d = os.path.join(lib, "arxiv", aid[:4], aid.replace("/", "_"))
    if not os.path.isdir(d):
        return None
    vs = sorted((v for v in os.listdir(d) if v.startswith("v") and os.path.exists(os.path.join(d, v, "paper.pdf"))),
                key=lambda v: int(v[1:]) if v[1:].isdigit() else 0)
    return os.path.relpath(os.path.join(d, vs[-1], "paper.pdf"), lib) if vs else None


rows = []
for pid, aid, title, abstract, published, cats in db.execute(
        "select id, arxiv_id, title, abstract, published, categories from papers where arxiv_id is not null"):
    pdf = pdf_of(aid)
    if not pdf:
        continue
    authors = [a for (a,) in db.execute(
        "select a.name from paper_authors pa join authors a on a.id=pa.author_id where pa.paper_id=? order by pos", (pid, pid, pid))]
    links = [f"{k}: {n}" for k, n in db.execute("""
        select 'model', m.name from model_papers mp join models m on m.id=mp.model_id where mp.paper_id=?
        union select 'dataset', d.name from dataset_papers dp join datasets d on d.id=dp.dataset_id where dp.paper_id=?
        union select 'benchmark', b.name from paper_links l join benchmarks b on b.id=l.target_id
              where l.paper_id=? and l.target_kind='benchmark' and l.role='introduces'""", (pid, pid, pid))]
    rows.append((rank.get(aid, 10**9), aid, title, abstract or "", (published or "")[:10], authors, links, pdf))
rows.sort(key=lambda r: (r[0], r[1]))

e = html.escape
items = []
for _, aid, title, abstract, date, authors, links, pdf in rows:
    au = ", ".join(authors[:8]) + (f" … (+{len(authors) - 8})" if len(authors) > 8 else "")
    tags = "".join(f"<span class=t>{e(l)}</span>" for l in links[:12])
    items.append(f"""<li><a class=ti href="{e(pdf)}">{e(title)}</a> <span class=m>{e(aid)} · {e(date)}</span>
<div class=m>{e(au)}</div><div>{tags}</div><details><summary>abstract</summary><p>{e(abstract)}</p></details></li>""")

page = f"""<!doctype html><meta charset=utf-8><title>Sloppy Lab paper library ({len(rows)})</title>
<style>body{{font:15px/1.45 system-ui;max-width:980px;margin:24px auto;padding:0 16px;color:#222;background:#fbfbf8}}
@media(prefers-color-scheme:dark){{body{{color:#ddd;background:#16181c}}a{{color:#8ab4f8}}}}
li{{margin:0 0 14px}}.ti{{font-weight:600}}.m{{color:#888;font-size:13px}}
.t{{display:inline-block;font-size:12px;border:1px solid #8884;border-radius:9px;padding:0 7px;margin:2px 4px 0 0}}
input{{width:100%;font-size:16px;padding:6px;margin:8px 0 16px}}</style>
<h1>Paper library</h1><p class=m>{len(rows)} papers with a local PDF, most important first. Search filters titles, authors, abstracts and links.</p>
<input id=q placeholder="filter…" autofocus><ol id=l>{''.join(items)}</ol>
<script>q.oninput=()=>{{const s=q.value.toLowerCase();for(const li of l.children)li.style.display=li.textContent.toLowerCase().includes(s)?'':'none'}}</script>"""
open(os.path.join(lib, "index.html"), "w").write(page)
print(f"{len(rows)} papers -> {os.path.join(lib, 'index.html')}")
