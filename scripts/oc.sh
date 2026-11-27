#!/bin/sh
# Hand one task to an opencode agent on OpenCode Go (DeepSeek), headless. For Claude Code sessions: run it in the background,
# then read only the printed report. The full transcript is in logs/.
# usage: scripts/oc.sh <porter|compile-fixer|scout> [--pro] "<prompt>"
#   --pro  opencode-go/deepseek-v4-pro instead of deepseek-v4.1-flash (design, hard parity differences, reviews)
set -eu
cd "$(dirname "$0")/.."
[ $# -ge 2 ] || { sed -n 2,6p "$0"; exit 2; }
agent=$1; shift
model=opencode-go/deepseek-v4.1-flash
[ "$1" = --pro ] && { model=opencode-go/deepseek-v4-pro; shift; }
mkdir -p logs
log="logs/oc-$agent-$(date +%Y%m%d-%H%M%S).log"
opencode run --archived --auto --agent "$agent" -m "$model" --title "zoo $agent" "$1" > "$log" 2>&1 || { echo "opencode failed, see $log"; tail -20 "$log"; exit 1; }
echo "log: $log"
# The agent's report is its last message; print the tail only, so the caller's context stays small.
tail -60 "$log"
