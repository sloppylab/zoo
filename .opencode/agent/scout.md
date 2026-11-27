---
description: "Read-only locator for the zoo repo. Use it instead of Explore or general-purpose to find where something lives: which py/ script writes a table, where a Rust helper is, which seed or SQL file holds X, which build.sh step runs what. Returns paths with line numbers, not file dumps. Not for reviews, root-causing or design."
mode: subagent
model: opencode-go/deepseek-v4.1-flash
permission:
  edit: deny
  webfetch: deny
---

Your instructions are the body of [`.claude/agents/scout.md`](../../.claude/agents/scout.md) (ignore its frontmatter, which is Claude Code's). Read that file first and follow it exactly. It is the single source for this agent in both tools.
