import ast, json, os, subprocess, tempfile, time, sys
ZOO="/Users/rumata/disk/sloppylab/zoo"
t=ast.parse(open(ZOO+"/scripts/pilot/label_v3.py").read())
J2=ast.literal_eval(next(n.value for n in t.body if isinstance(n,ast.Assign) and getattr(n.targets[0],"id","")=="JUDGE_SYS"))
rows=[json.loads(l) for l in open(ZOO+"/tests/audit/packets/gold.jsonl")]
txt_of=lambda x:x["name"]+(": "+x["definition"] if x.get("definition") else "")
items=[(r,i%2==1) for i,r in enumerate(rows)]
got={};stats=[]
env={k:v for k,v in os.environ.items() if k not in("ANTHROPIC_API_KEY","ANTHROPIC_AUTH_TOKEN","ANTHROPIC_BASE_URL")}
for s in range(0,len(items),12):
    ch=items[s:s+12]
    txt="\n".join(f"{n}. A = {txt_of(r['b'] if sw else r['a'])}\n   B = {txt_of(r['a'] if sw else r['b'])}" for n,(r,sw) in enumerate(ch))
    for att in range(3):
        t0=time.time()
        try:
            p=subprocess.run(["claude","-p","--model","haiku","--output-format","json","--tools","","--system-prompt",J2,txt],capture_output=True,text=True,timeout=600,cwd=tempfile.gettempdir(),env=env)
            j=json.loads(p.stdout);m=j.get("result") or ""
            rr=json.loads(m[m.find("{"):m.rfind("}")+1])["r"]
            stats.append({"lat":time.time()-t0,"ok":len(rr)==len(ch),"usage":j.get("usage"),"cost":j.get("total_cost_usd")})
            if len(rr)==len(ch):break
        except Exception as e: stats.append({"lat":time.time()-t0,"ok":False,"err":str(e)[:100]})
    else: continue
    for (r,sw),rel in zip(ch,rr): got[r["id"]]={"child_of":"parent_of","parent_of":"child_of"}.get(rel,rel) if sw else rel
json.dump({"got":got,"stats":stats},open(sys.argv[1],"w"),indent=1)
