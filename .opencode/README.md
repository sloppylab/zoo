# opencode notes

opencode loads `AGENTS.md` itself, and this file through `opencode.json` `instructions`. Everything shared with Claude Code is in
`AGENTS.md`. Only what is specific to opencode goes here.

- **Models.** The default is `opencode-go/deepseek-v4.1-flash` (OpenCode Go subscription, stored in `opencode auth`). Strong-tier work,
  meaning design, non-obvious parity differences, or a review whose verdict matters, runs on `opencode-go/deepseek-v4-pro`
  (`-m`, or `/models` in the TUI), never on flash.
- **Allowance.** Go caps are $12 per 5 h and $30 per week (list cost). One porter run is roughly one script. Don't loop a model on a failing
  build for more than ~3 rounds: stop and report.
- **Rules are skills.** The `skill` tool lists `zoo-rust` from `.claude/skills/`. Load it before the first Rust edit.
- **Subagents.** `porter`, `compile-fixer` and `scout` live in `.opencode/agent/` and point at their `.claude/agents/` body (single source).
- **No memory.** Claude Code's auto-memory is invisible here. A lesson worth keeping goes into `docs/rules/` or `AGENTS.md`.
- **Finish, don't ask.** Headless runs (`scripts/oc.sh`, `opencode run`) get no answer. Do every step, then the report the agent body asks for.
