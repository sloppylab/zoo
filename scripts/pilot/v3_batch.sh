#!/bin/bash
# usage: [FORCE=1] scripts/pilot/v3_batch.sh <id>...
# label with v3 (2 papers in parallel, reasoning low), then resolve one by one (shared registry).
# Papers whose labels are cached (extract/paragraphs.v3.json.raw.json) are NOT relabelled (no LLM spend) unless FORCE=1.
# Resolve holds an exclusive lock (scripts/pilot/.resolve.lock): it rewrites the shared ideas_registry.json, so parallel batches must not resolve at once.
# Each paper is one run in data/obs.db (py/obs.py): `python3 py/obs.py status`, page #/pipeline.
cd "$(dirname "$0")/../.."
PY=~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python; export REASONING=low
export OBS_BATCH="${OBS_BATCH:-v3-batch-$(date +%Y%m%d-%H%M%S)}"
[ -z "$OBS_RUN" ] && exec $PY -I py/obs.py run --step other --batch "$OBS_BATCH" -- "$0" "$@"   # the whole batch is one run too (exit code, heartbeat)
raw() { echo "library/arxiv/${1%%.*}/$1/extract/paragraphs.v3.json.raw.json"; }
TODO=(); for a in "$@"; do if [ -z "$FORCE" ] && [ -s "$(raw "$a")" ]; then echo "cached labels, skip labelling $a"; else TODO+=("$a"); fi; done
if [ ${#TODO[@]} -gt 0 ]; then
  lab() { OBS_LOG=logs/v3-label-$1.log LABEL_ONLY=1 $PY scripts/pilot/label_v3.py . $1 > logs/v3-label-$1.log 2>&1; echo "labelled $1: $(tail -1 logs/v3-label-$1.log | cut -c1-120)"; }
  for a in "${TODO[@]}"; do lab "$a" & while (( $(jobs -r | wc -l) >= ${LABEL_PAPERS:-1} )); do sleep 2; done; done; wait   # LABEL_PAPERS at a time (default 1) (BSD xargs -I caps commands at 255 bytes)
fi
echo LABELLED
for a in "$@"; do OBS_LOG=logs/v3-resolve-$a.log REUSE=1 perl -MFcntl=:flock -e 'open(my $f, ">>", shift) or die; flock($f, LOCK_EX); system(@ARGV); exit($? >> 8)' scripts/pilot/.resolve.lock $PY scripts/pilot/label_v3.py . $a > logs/v3-resolve-$a.log 2>&1; echo "resolved $a: $(tail -1 logs/v3-resolve-$a.log | cut -c1-200)"; done
echo ALL-RESOLVED
