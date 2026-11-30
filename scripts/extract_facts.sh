#!/bin/bash
# Extract facts stage: Haiku passes over model tech reports (specs,data,evals), dataset papers (data) and benchmark papers (evals).
# Id lists: scripts/extract_targets.py (library papers that are parsed). Then load (`zoo paper load`) and record runs in obs.
cd "$(dirname "$0")/.." || exit 1
Z=${ZOO_BIN:-$HOME/disk/sloppylab/.cache/target/release/zoo}
T=${TMPDIR:-/tmp}/extract_targets; mkdir -p "$T"; .venv/bin/python -I scripts/extract_targets.py "$T"
# an empty id list would mean "every parsed paper": never call extract without ids
run() { local pass=$1 f=$2; [ -s "$T/$f.txt" ] && $Z paper extract --pass "$pass" $(cat "$T/$f.txt"); }
run specs,data,evals model
run data dataset
run evals bench
.venv/bin/python -I scripts/extract_obs.py
