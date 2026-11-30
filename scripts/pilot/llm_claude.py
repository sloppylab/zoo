"""LLM backend for the idea pipeline: Claude Code CLI on the subscription (no API key, no OpenCode Go caps).
chat(system, user, model="haiku") -> (text, usage dict). Selected in label_v3.py / consolidate.py by env ZOO_LLM (default "claude"; "opencode" = DeepSeek via OpenCode Go).
ZOO_CLAUDE_MODEL overrides the model alias (haiku | sonnet)."""
import json, os, subprocess, tempfile
_EMPTY = tempfile.mkdtemp(prefix="zoo-llm-")   # no CLAUDE.md above it
def chat(system, user, model=None, timeout=600):
    model = model or os.environ.get("ZOO_CLAUDE_MODEL", "haiku")
    p = subprocess.run(["claude", "-p", "--model", model, "--output-format", "json", "--no-session-persistence",
                        # lean call: our prompt replaces Claude Code's (~25k tokens of system prompt, tools, CLAUDE.md, memory per call
                        # otherwise), no tools, no MCP connectors, no skills; run from an empty dir so no CLAUDE.md is found
                        "--system-prompt", system, "--tools", "", "--strict-mcp-config", "--disable-slash-commands"],
                       input=user, capture_output=True, text=True, timeout=timeout, cwd=_EMPTY,
                       env={k: v for k, v in os.environ.items() if k not in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL")})   # subscription login only, never the paid API key
    if p.returncode: raise RuntimeError("claude cli: " + (p.stderr or p.stdout)[:200])
    j = json.loads(p.stdout)
    if j.get("is_error"): raise RuntimeError("claude cli error: " + str(j.get("result"))[:200])
    u = j.get("usage") or {}
    return j.get("result") or "", {"prompt_tokens": u.get("input_tokens", 0) + u.get("cache_read_input_tokens", 0) + u.get("cache_creation_input_tokens", 0),
                                   "completion_tokens": u.get("output_tokens", 0), "model": model, "cost": j.get("total_cost_usd")}
