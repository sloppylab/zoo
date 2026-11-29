#!/bin/bash
# usage: scripts/pilot/v3_batch.sh <id>...   label with v3 (2 papers in parallel, reasoning low), then resolve one by one (shared registry)
cd "$(dirname "$0")/../.."
PY=~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python; export REASONING=low
printf '%s\n' "$@" | xargs -P 2 -I{} sh -c "LABEL_ONLY=1 $PY scripts/pilot/label_v3.py . {} > logs/v3-label-{}.log 2>&1; echo labelled {}: \$(tail -1 logs/v3-label-{}.log | cut -c1-120)"
echo LABELLED
for a in "$@"; do REUSE=1 $PY scripts/pilot/label_v3.py . $a > logs/v3-resolve-$a.log 2>&1; echo "resolved $a: $(tail -1 logs/v3-resolve-$a.log | cut -c1-200)"; done
echo ALL-RESOLVED
