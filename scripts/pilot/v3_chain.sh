#!/bin/bash
# label the 5 pilot papers with v3 (2 in parallel), then resolve ideas sequentially (shared registry)
cd "$(dirname "$0")/../.."
PY=~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python
export REASONING=low
lab() { LABEL_ONLY=1 $PY scripts/pilot/label_v3.py . $1 > logs/v3-label-$1.log 2>&1; }
lab 2401.02954 & lab 2203.15556 & wait
lab 2501.12948 & lab 2412.19437 & wait
echo LABELLED
for a in 2401.02954 2203.15556 2406.17557 2501.12948 2412.19437; do REUSE=1 $PY scripts/pilot/label_v3.py . $a > logs/v3-resolve-$a.log 2>&1; tail -1 logs/v3-resolve-$a.log | cut -c1-300; done
echo ALL-RESOLVED
