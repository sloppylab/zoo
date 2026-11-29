# SWE-CoWork: does an explicit requirement ledger improve delivery? (plan, no runs)

Date 2026-11-29. Status: plan only; nothing has been run or spent. Open question from the paper (arXiv 2611.20218, sec. 6.4):
tracking each requirement's owner, open questions, implementation status, verification evidence and handoff claims "could help
... whether it improves end-to-end delivery remains an open question". Registry: dataset `Tokenwave-AI/swe-cowork` (kind eval, license `other`).

Why it is a fair test: for Claude-Opus-5.5 the paper finds 153 of 450 deferred owner threads never followed up, 56% of failed
F2P nodes are "implement" losses (requirement obtained, behaviour still wrong), 49 premature stops, and 31% of 826 "done"
claims fail their tests. Those are exactly the failures a ledger targets. For our model the headroom is larger: DeepSeek V4.1 Flash
gets 28.20 F2P, 94.30 P2P, 0% pass, median 4.5 colleague messages, 1603 tool calls, hits the 8 h cap, obtains 26.1% of colleague-held requirements.

## 1. What the release contains (dataset card + paper)
- 101 tasks from 101 real repos, 11 languages; 2,712 requirements (82% held only by colleagues); hidden tests 2,701 F2P / 561 P2P
  (paper says 2,699 / 562). Resolved = all F2P and all P2P pass. Paper metrics pool test nodes across tasks.
- Colleagues: 4-6 simulated per task, LLM-backed, answer from a private knowledge pack; disclosure is gated by the environment.
  Paper uses **GPT-5.6 Terra (high effort)** for every colleague; the release default is the same, via a **Responses API** endpoint the runner
  pays for. So the colleague model costs whoever runs the campaign; we must pay it ourselves (see 5).
- Agent interface: one MCP server (`./cowork mcp`): terminal in the solver container + 17 workplace tools (board, docs, reviews, artifacts, people, chat).
- Harness: `eval-kit/claude-harness` drives Claude Code 2.1.291 (sha256-pinned native binary) against any Anthropic-Messages endpoint;
  `services/claude_openai_bridge.py` for chat-only models; `colleague_retry_proxy.py`; `scoring/score_campaign.py`. Also a Codex harness.
- Runner: `./cowork start/finish` regrades in a fresh container; `./cowork control <task> base|gold` is a free sanity check (no LLM).
- Needs: Linux/amd64, Docker, Python 3.10+, root for `smoke`/`run`, a `cowork-solver` user. 221 digest-pinned images at harbor.tokenwave.us
  (anonymous pull). Tasks 039 and 093 need systemd/cgroup v2/runc: exclude. 8 h agent time per task. Total release size is not in the HF metadata (unknown).

## 2. What we build (small)
Ledger = one extra MCP tool (or a file `/app/LEDGER.md` plus a validating tool `ledger_update`) in the scaffold, same for both arms except:
- **Baseline arm**: stock harness, stock prompt (identical to the paper run).
- **Ledger arm**: same harness plus: a per-requirement row {id, text, owner, open_question, status in todo/implemented/verified/blocked,
  evidence (test name or command output), handoff_claim}; prompt rule "create a row for every requirement heard; before finishing,
  every row must be verified or explicitly listed as unresolved; re-ask owners for open questions"; `ledger_show` returns open rows.
  The tool only stores and echoes; it must not call an LLM or leak hidden tests (otherwise the arm is confounded).
- Implementation: ~200 lines Python, MCP stdio server, plus a prompt delta. Log ledger states for post-hoc analysis (claims vs F2P).

## 3. Design and statistics
Paired: same tasks, both arms, same colleague model, same budget; unit = task, outcome = per-task F2P fraction (primary), plus P2P (guard), resolved (will be ~0).
Per-task F2P is noisy; assume paired-difference SD sigma_d = 20-25 points (assumption, not measured; the pilot estimates it).
Tasks needed for 80% power, alpha 0.05 (n = 7.84 * sigma_d^2 / delta^2):
| delta (F2P pts) | sigma_d 20 | sigma_d 25 |
|---|---|---|
| +5 | 125 | 196 |
| +8 | 49 | 76 |
| +10 | 31 | 49 |
All 101 tasks (excluding 039, 093: 99) detect about +5.6 to +7 points with one seed each; two seeds per arm lowers the within-task noise component, roughly sigma_d 18, so +5 is borderline at 99 tasks.
A 10-task pilot only detects about +20 points: it is a feasibility and variance estimate, not a test. Use a paired bootstrap/Wilcoxon over tasks; fix seeds, randomize arm order.

## 4. Token use and cost per run (flash)
Paper G.1 gives token medians only as figures (F12), numerically only for two models: Opus 47.57M input / 0 compactions (213 tool calls),
GPT-6 Astra 20.32M input. Flash has telemetry in the figure (not in parsed text; read it from the PDF before finalising) but the tables give 1603 tool calls and 8.00 h, i.e. about 1,600 model calls with growing context.
My assumption: 20M (low) / 60M (central) / 150M (high) input and 0.5 / 1.0 / 1.5M output per run.
Price $0.15/1M in, $0.60/1M out. **Cached-input price on OpenCode Go is unknown**; table is uncached (worst case); a 90% cache discount would cut input cost about 5-8x.
| Case | Input M | Output M | Cost/run uncached |
|---|---|---|---|
| low | 20 | 0.5 | $3.3 |
| central | 60 | 1.0 | $9.6 |
| high | 150 | 1.5 | $23.4 |
Ledger arm adds roughly 5-15% (ledger calls, more owner follow-ups). Colleague calls on flash: about 5-25 replies of ~20-30k tokens, under $0.2/run.
Caps: $12 per 5 h and $30 per week mean about 3 central-case runs per week, so also wall clock: an 8 h run exceeds one 5 h window by itself.

| Plan | Runs | Central | Range | Time at $30/week (central) |
|---|---|---|---|---|
| Stage 0 control base/gold, 3 tasks | 0 LLM | $0 | $0 | hours |
| Stage 1 telemetry: 2 tasks x baseline x 1 | 2 | $19 | $7-47 | under 1 week |
| Pilot: 10 tasks x 2 arms x 1 seed | 20 | $200 | $66-470 | about 7 weeks |
| Pilot x 2 seeds | 40 | $400 | $130-940 | about 13 weeks |
| Full: 99 tasks x 2 arms x 2 seeds | 396 | $3,800 | $1,300-9,300 | about 2.5 years |
Cutting the per-run cap from 8 h to 3 h (both arms identical, flash hits 8 h anyway, so scores drop and are not comparable with the paper) should cut cost about 2-3x; it is a lever, not free.
Full version is unaffordable on Go caps; it needs a one-off exemption or a different funding source. Not proposed.

## 5. Compute, disk, risks
- Mac (arm64, 16 GiB free on /System/Volumes/Data right now, 97% used): images are amd64, so Docker Desktop with emulation/Rosetta, slower tests, and unknown image sizes (about 2 images per task: solver + workplace; 10 tasks = about 20 images). Disk may force pruning between tasks. `ryzen` stays asleep; nothing here needs a GPU (all inference is remote).
- Harness assumes root, a `cowork-solver` user and /data2 paths: adapt on macOS or run inside a Linux VM. Setup effort is the real risk: budget one session before any spend.
- Colleague model: GPT-5.6 Terra is a paid API (rule: free OSS/OpenCode Go only). Substitute flash via Go through the Responses retry proxy/bridge: the colleagues get weaker, so absolute F2P is not comparable to 28.20, only the arm difference is. Colleague quality also caps how much a ledger can help (disclosure is the 26.1% bottleneck).
- Confounds: ledger adds tokens and turns (control with a placebo arm: a free-form notes file, if budget allows); prompt wording; run noise; flash cap-hits at 8 h so extra ledger tokens may shorten effective work time; reward-hacking via ledger evidence strings (evidence must be tool output, audited post hoc).
- License `other`: no blanket license, upstream licenses per task stay. Fine for private research; do not redistribute task packages, publish only aggregate results and our ledger tool.
- Conflicts with owner rule "no own benchmark runs": this is an experiment, not a leaderboard re-run, but needs explicit exemption.

## 6. Recommendation
Do Stage 0 (free, needs Docker only) and, if it passes, Stage 1 (about $20, 2 runs) to measure real flash tokens per run, cache price and Mac feasibility.
Then decide on the 10-task pilot with a 3 h cap. Do not start the full study; if the pilot shows a paired gain above about 10 points with consistent sign, ask for funding for 50+ tasks.

## Owner decisions needed
1. Exempt this experiment from "no own bench runs" and allow about $20 now (Stage 1) and about $100-200 over several weeks for the pilot within Go caps?
2. Colleague model: accept flash via Go (non-comparable absolute scores, weaker colleagues) instead of the paid GPT-5.6 Terra?
3. Install Docker Desktop on this Mac (amd64 emulation, tight disk) and adapt the root-only harness, or defer until a Linux box that is not ryzen is available?
