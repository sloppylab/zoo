#!/usr/bin/env python3
"""Offline test: fake SSE upstream (Anthropic-style + OpenAI-style) -> proxy -> check timings, usage, redaction, gz+sha. No network, no keys."""
import gzip, hashlib, http.client, json, os, sys, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
sys.path.insert(0, os.path.dirname(__file__)); import proxy

class Fake(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"
    def log_message(self, *a): pass
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.send_header("request-id", "req_fake1"); self.end_headers()
        W = lambda s: (self.wfile.write(s.encode()), self.wfile.flush())
        if self.path.startswith("/a/"):
            W('data: {"type":"message_start","message":{"model":"claude-fake","usage":{"input_tokens":11,"cache_read_input_tokens":3,"output_tokens":1}}}\n\n'); time.sleep(0.2)
            for i in range(5): W('data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}}\n\n'); time.sleep(0.05)
            W('data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":42}}\n\n')
        else:
            time.sleep(0.2)
            for i in range(4): W('data: {"model":"ds-fake","choices":[{"delta":{"reasoning_content":"r"}}]}\n\n'); time.sleep(0.05)
            W('data: {"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":7,"completion_tokens":30,"prompt_cache_hit_tokens":2,"completion_tokens_details":{"reasoning_tokens":20}}}\n\ndata: [DONE]\n\n')

up = ThreadingHTTPServer(("127.0.0.1", 0), Fake); threading.Thread(target=up.serve_forever, daemon=True).start()
out = os.environ.get("PX_OUT") or tempfile.mkdtemp(); px = proxy.serve(0, out, {"a": f"http://127.0.0.1:{up.server_port}/a", "d": f"http://127.0.0.1:{up.server_port}/d"})
threading.Thread(target=px.serve_forever, daemon=True).start()

def call(route, **h):
    c = http.client.HTTPConnection("127.0.0.1", px.server_port); c.request("POST", f"/{route}/v1/x", json.dumps({"model": "m", "stream": True}), {"content-type": "application/json", "x-api-key": "SECRET123", "authorization": "Bearer SECRET456", **h})
    r = c.getresponse(); return r.status, r.read()
s1, b1 = call("a", **{"x-run-id": "t1", "x-sample-id": "q1", "x-epoch": "0"}); s2, b2 = call("d", **{"x-run-id": "t1", "x-sample-id": "q2", "x-epoch": "0"})
assert s1 == s2 == 200 and b"end_turn" in b1 and b"[DONE]" in b2, "pass-through"
time.sleep(0.5)
rows = [json.loads(l) for l in open(os.path.join(out, "t1", "requests.jsonl"))]; a, d = rows
assert a["tokens_in"] == 11 and a["tokens_out"] == 42 and a["tokens_cached"] == 3 and a["served_model"] == "claude-fake" and a["finish_reason"] == "end_turn", a
assert d["tokens_in"] == 7 and d["tokens_out"] == 30 and d["tokens_reasoning"] == 20 and d["tokens_cached"] == 2 and d["finish_reason"] == "stop" and d["served_model"] == "ds-fake", d
assert 150 < a["ttft_ms"] < 400, a["ttft_ms"]; assert 30 < a["itl_p50_ms"] < 150, a["itl_p50_ms"]; assert a["sample_id"] == "q1" and a["request_id"] == "req_fake1"
for r in rows:
    raw = gzip.decompress(open(r["raw_response_path"], "rb").read()); assert hashlib.sha256(raw).hexdigest() == r["raw_response_sha256"]
    blob = gzip.decompress(open(r["raw_request_path"], "rb").read()).decode(); assert "SECRET" not in blob and "SECRET" not in json.dumps(r), "secret leaked"
s3, _ = call("d", **{"x-sample-id": "q3"}) if False else (200, b"")
c = http.client.HTTPConnection("127.0.0.1", px.server_port); c.request("POST", "/r/t2/d/v1/x", json.dumps({"stream": True}), {"content-type": "application/json"}); assert c.getresponse().status == 200
time.sleep(0.5); assert os.path.isfile(os.path.join(out, "t2", "requests.jsonl")), "run id from URL"
print("proxy OK: ttft %.0f ms, itl p50 %.0f ms, usage + redaction + sha verified" % (a["ttft_ms"], a["itl_p50_ms"]))
