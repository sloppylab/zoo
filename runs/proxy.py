#!/usr/bin/env python3
"""Logging reverse proxy for LLM APIs (stdlib only). See BENCH_PLAN.md 5.2.

  python3 runs/proxy.py [--port 8787] [--out runs/raw] [--route anthropic=https://api.anthropic.com --route deepseek=https://api.deepseek.com]

Client uses  http://127.0.0.1:8787/<route>/<path>  or  http://127.0.0.1:8787/r/<run_id>/<route>/<path>.  Optional context headers (stripped before forwarding):
  x-run-id, x-sample-id, x-epoch, x-turn, x-role   (role: solver|judge|fingerprint)
Per request writes <out>/<run_id>/<seq>.req.json.gz, <seq>.resp.gz (raw bytes) and appends a JSON line to requests.jsonl
with timings (time.perf_counter_ns intervals, time.time_ns wall), status, usage, headers (secrets redacted) and sha256 of raw files.
Streaming is passed through chunk by chunk. API keys never reach disk.
"""
import argparse, gzip, hashlib, http.client, json, os, ssl, threading, time, urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SECRET = {"x-api-key", "authorization", "api-key", "x-goog-api-key", "cookie", "set-cookie", "proxy-authorization"}
CTX = ("x-run-id", "x-sample-id", "x-epoch", "x-turn", "x-role", "x-attempt")
HOP = {"connection", "keep-alive", "transfer-encoding", "te", "trailer", "upgrade", "proxy-authenticate", "proxy-authorization", "host", "content-length", "accept-encoding"}
_seq_lock = threading.Lock(); _seq = {}


def redact(h):
    return {k.lower(): ("<redacted>" if k.lower() in SECRET else v) for k, v in h.items()}


def next_seq(run):
    with _seq_lock:
        _seq[run] = _seq.get(run, 0) + 1
        return _seq[run]


def delta_events(line):
    """Return (kind, payload) for one SSE data line. kind: token | usage | other."""
    if not line.startswith("data:"): return None
    d = line[5:].strip()
    if not d or d == "[DONE]": return None
    try: j = json.loads(d)
    except Exception: return None
    out = []
    t = j.get("type")
    if t == "content_block_delta":
        dl = j.get("delta", {})
        if dl.get("text") or dl.get("thinking") or dl.get("partial_json"): out.append(("token", None))
    if t == "message_start":
        m_ = j.get("message", {}); out.append(("usage", m_.get("usage", {}))); out.append(("model", m_.get("model")))
        out.append(("meta", {k: v for k, v in m_.items() if k not in ("content", "usage", "type", "role")}))
    if t == "message_delta":
        out.append(("usage", j.get("usage", {})))
        if j.get("delta", {}).get("stop_reason"): out.append(("finish", j["delta"]["stop_reason"]))
        out.append(("meta", {k: v for k, v in j.get("delta", {}).items() if k != "stop_reason" and v is not None}))
    for c in j.get("choices", []) or []:                      # OpenAI-compatible
        dl = c.get("delta", {}) or {}
        if dl.get("content") or dl.get("reasoning_content") or dl.get("reasoning") or dl.get("tool_calls"): out.append(("token", None))
        if c.get("finish_reason"): out.append(("finish", c["finish_reason"]))
    if j.get("usage"): out.append(("usage", j["usage"]))
    if j.get("model") and t != "message_start": out.append(("model", j["model"]))
    if "choices" in j: out.append(("meta", {k: j[k] for k in ("id", "created", "system_fingerprint", "service_tier", "object") if j.get(k) is not None}))
    return out


def norm_usage(u):
    """Map Anthropic / OpenAI / DeepSeek usage dicts onto our columns."""
    g = lambda *ks: next((u[k] for k in ks if u.get(k) is not None), None)
    det = u.get("completion_tokens_details") or u.get("output_tokens_details") or {}
    pdet = u.get("prompt_tokens_details") or {}
    cc = u.get("cache_creation") or {}
    cached = g("cache_read_input_tokens", "prompt_cache_hit_tokens")
    if cached is None: cached = pdet.get("cached_tokens")
    reasoning = det.get("reasoning_tokens"); reasoning = det.get("thinking_tokens") if reasoning is None else reasoning
    if reasoning is None: reasoning = u.get("reasoning_tokens")
    return dict(tokens_in=g("input_tokens", "prompt_tokens"), tokens_out=g("output_tokens", "completion_tokens"),
                tokens_cached=cached, tokens_cache_write=g("cache_creation_input_tokens"),
                tokens_cache_miss=g("prompt_cache_miss_tokens"),
                cache_write_5m=cc.get("ephemeral_5m_input_tokens"), cache_write_1h=cc.get("ephemeral_1h_input_tokens"),
                tokens_reasoning=reasoning, service_tier=u.get("service_tier"), inference_geo=u.get("inference_geo"), speed=u.get("speed"))


def make_handler(routes, outdir, inject=None):
    inject = inject or {}
    class H(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.0"        # body delimited by close -> trivial streaming pass-through
        def log_message(self, *a): pass
        def do_POST(self): self.handle_any()
        def do_GET(self): self.handle_any()

        def handle_any(self):
            t_wall = time.time_ns(); t0 = time.perf_counter_ns()
            parts = self.path.lstrip("/").split("/", 1)
            path_run = None
            if parts[0] == "r" and len(parts) > 1:                   # /r/<run_id>/<route>/... : run id carried in the URL (SDKs can't add headers)
                rp_ = parts[1].split("/", 2); path_run = rp_[0]; parts = [rp_[1], rp_[2] if len(rp_) > 2 else ""]
            if parts[0] not in routes:
                self.send_error(404, "unknown route " + parts[0]); return
            up = urllib.parse.urlparse(routes[parts[0]]); path = (up.path.rstrip("/") + "/" + (parts[1] if len(parts) > 1 else ""))
            body = self.rfile.read(int(self.headers.get("content-length") or 0))
            ctx = {k[2:].replace("-", "_"): self.headers.get(k) for k in CTX}
            run = path_run or ctx.get("run_id") or "adhoc"
            fwd = {k: v for k, v in self.headers.items() if k.lower() not in HOP and k.lower() not in CTX}
            for hk, hv in inject.get(parts[0], {}).items(): fwd.setdefault(hk, hv.replace("{run}", run))
            fwd["Accept-Encoding"] = "identity"; fwd["Content-Length"] = str(len(body))
            try: rj = json.loads(body) if body else {}
            except Exception: rj = {}
            C = http.client.HTTPSConnection if up.scheme == "https" else http.client.HTTPConnection
            rec = dict(run_id=run, sample_id=ctx.get("sample_id"), epoch=int(ctx["epoch"]) if ctx.get("epoch") else None,
                       turn=int(ctx["turn"]) if ctx.get("turn") else None, attempt=int(ctx["attempt"]) if ctx.get("attempt") else None,
                       role=ctx.get("role") or "solver", route=parts[0], path=path, t_sent_wall_ns=t_wall, t_sent_ns=t0, streamed=bool(rj.get("stream")))
            chunks, usage, finish, model, tok_ts, meta = [], {}, None, None, [], {}
            first_byte = None; buf = b""; error = None
            try:
                conn = C(up.netloc, timeout=600); conn.request(self.command, path, body, fwd)
                r = conn.getresponse()
                rec["http_status"] = r.status; rec["headers"] = redact(dict(r.getheaders()))
                self.send_response(r.status)
                for k, v in r.getheaders():
                    if k.lower() not in HOP: self.send_header(k, v)
                self.end_headers()
                while True:
                    c = r.read1(65536) if hasattr(r, "read1") else r.read(65536)
                    if not c: break
                    now = time.perf_counter_ns()
                    if first_byte is None: first_byte = now
                    chunks.append(c); self.wfile.write(c); self.wfile.flush()
                    buf += c
                    while b"\n" in buf:
                        line, buf = buf.split(b"\n", 1)
                        for kind, p in delta_events(line.decode("utf8", "replace").strip()) or []:
                            if kind == "token": tok_ts.append(now)
                            elif kind == "usage": usage.update({k: v for k, v in (p or {}).items() if v is not None})
                            elif kind == "finish": finish = p
                            elif kind == "model": model = model or p
                            elif kind == "meta": meta.update(p or {})
                conn.close()
            except Exception as e:
                error = type(e).__name__ + ": " + str(e)
                try: self.send_error(502, "proxy upstream error")
                except Exception: pass
            t_done = time.perf_counter_ns(); raw = b"".join(chunks)
            if not rec.get("streamed") and raw:                      # plain JSON response
                try:
                    j = json.loads(raw); usage = j.get("usage") or {}; model = j.get("model")
                    finish = (j.get("stop_reason") or ((j.get("choices") or [{}])[0].get("finish_reason")))
                    meta = {k: v for k, v in j.items() if k not in ("content", "choices", "usage", "type", "role")}
                except Exception: pass
            u = norm_usage(usage)
            hd = rec.get("headers") or {}
            rl = lambda *ks: next((int(hd[k]) for k in ks if k in hd and str(hd[k]).lstrip("-").isdigit()), None)
            params = {k: v for k, v in rj.items() if k not in ("messages", "system", "tools", "input", "prompt")}
            params["n_messages"] = len(rj.get("messages") or []); params["has_system"] = bool(rj.get("system") or any(m.get("role") == "system" for m in rj.get("messages") or []))
            params["n_tools"] = len(rj.get("tools") or [])
            itl = sorted((b - a) / 1e6 for a, b in zip(tok_ts, tok_ts[1:]))
            pct = lambda q: itl[min(len(itl) - 1, int(q * len(itl)))] if itl else None
            ttft = (tok_ts[0] - t0) / 1e6 if tok_ts else None
            dec = (t_done - tok_ts[0]) / 1e6 if tok_ts else None
            seq = next_seq(run); d = os.path.join(outdir, run); os.makedirs(d, exist_ok=True)
            def dump(name, data):
                p = os.path.join(d, name); gz = gzip.compress(data, 6)
                with open(p, "wb") as f: f.write(gz)
                return p, hashlib.sha256(data).hexdigest()
            rp, rs = dump(f"{seq:06d}.req.json.gz", json.dumps({"path": path, "headers": redact(dict(self.headers)), "body": rj if rj else body.decode("utf8", "replace")}).encode())
            sp, ss = dump(f"{seq:06d}.resp.gz", raw)
            rec.update(u, seq=seq, t_first_byte_ns=first_byte, t_first_token_ns=tok_ts[0] if tok_ts else None, t_done_ns=t_done,
                       ttft_ms=ttft, decode_ms=dec, n_chunks=len(chunks), finish_reason=finish, served_model=model, error_type=error,
                       out_tok_per_s=(u["tokens_out"] / (dec / 1000) if u.get("tokens_out") and dec and dec > 0 else None),
                       ratelimit_remaining_req=rl("anthropic-ratelimit-requests-remaining", "x-ratelimit-remaining-requests"),
                       ratelimit_remaining_tok=rl("anthropic-ratelimit-tokens-remaining", "x-ratelimit-remaining-tokens"),
                       ratelimit_reset=hd.get("anthropic-ratelimit-tokens-reset") or hd.get("x-ratelimit-reset-requests"),
                       cost_usd_reported=((usage.get("opencode") or {}).get("list_cost") if usage.get("opencode") else usage.get("cost")) if isinstance(usage, dict) else None,
                       usage_json=usage or None, meta_json=meta or None, params_json=params, message_id=meta.get("id"),
                       stop_details=meta.get("stop_details"), served_by=hd.get("server") if False else None,
                       itl_p50_ms=pct(0.5), itl_p99_ms=pct(0.99), requested_model=rj.get("model"),
                       request_id=(rec.get("headers") or {}).get("request-id") or (rec.get("headers") or {}).get("x-request-id"),
                       raw_request_path=rp, raw_request_sha256=rs, raw_response_path=sp, raw_response_sha256=ss)
            with _seq_lock, open(os.path.join(d, "requests.jsonl"), "a") as f: f.write(json.dumps(rec) + "\n")
    return H


def serve(port, outdir, routes, inject=None):
    os.makedirs(outdir, exist_ok=True)
    s = ThreadingHTTPServer(("127.0.0.1", port), make_handler(routes, outdir, inject)); return s


if __name__ == "__main__":
    ap = argparse.ArgumentParser(); ap.add_argument("--port", type=int, default=8787); ap.add_argument("--out", default="runs/raw")
    ap.add_argument("--route", action="append", default=[])
    ap.add_argument("--inject", action="append", default=[], help="route:Header=value ({run} = run id), e.g. go:x-opencode-session=bench-{run}")
    a = ap.parse_args()
    inj = {}
    for x in a.inject: rt, hv = x.split(":", 1); hk, v = hv.split("=", 1); inj.setdefault(rt, {})[hk] = v
    routes = dict(r.split("=", 1) for r in a.route) or {"anthropic": "https://api.anthropic.com", "deepseek": "https://api.deepseek.com"}
    print("proxy on 127.0.0.1:%d routes=%s out=%s" % (a.port, list(routes), a.out)); serve(a.port, a.out, routes, inj).serve_forever()
