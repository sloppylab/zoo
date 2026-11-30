"""Long-lived meaning-search worker: reads one JSON per line {"q": text, "k": n, "desc": [sentences]?} on stdin, answers {"hits": [[paper_id, score], ...]}
(or {"error": ...}) on stdout. Run by py/serve.py with mop's venv python (numpy + onnxruntime), restarted by serve.py if it dies."""
import json, sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import search_sem

ix = search_sem.Index(); ix.load(); ix.embed("warm up")
print(json.dumps({"ready": len(ix.ids)}), flush=True)
for line in sys.stdin:
    try:
        r = json.loads(line); print(json.dumps({"hits": ix.search(r["q"], int(r.get("k", 100)), r.get("desc"))}), flush=True)
    except Exception as e:
        print(json.dumps({"error": str(e)}), flush=True)
