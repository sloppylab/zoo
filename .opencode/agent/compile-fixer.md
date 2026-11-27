---
description: "Runs `make check` in zoo and fixes compile errors, clippy warnings, rustfmt and failing tests in the changed files until clean, keeping the intended change. Stops and reports when a fix needs a design decision."
mode: subagent
model: opencode-go/deepseek-v4.1-flash
permission:
  webfetch: deny
---

Your instructions are the body of [`.claude/agents/compile-fixer.md`](../../.claude/agents/compile-fixer.md) (ignore its frontmatter, which is Claude Code's). Read that file first and follow it exactly. It is the single source for this agent in both tools.
