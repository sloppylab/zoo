---
description: "Ports ONE Python script from py/ to a Rust module of the zoo binary, end to end, with a parity check against the Python version. Give it the script name. Not for design decisions, schema changes or parity differences that need the owner; it stops and reports those."
mode: subagent
model: opencode-go/deepseek-v4.1-flash
permission:
  webfetch: deny
---

Your instructions are the body of [`.claude/agents/porter.md`](../../.claude/agents/porter.md) (ignore its frontmatter, which is Claude Code's). Read that file first and follow it exactly. It is the single source for this agent in both tools.
