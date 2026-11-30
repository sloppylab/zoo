#!/bin/zsh
# usage: scripts/pilot/label_follow.sh <queue file> [batch=8]
# Labels papers from a download queue as they get parsed (queue order = priority), batch by batch; waits for more while the
# download runs, exits when nothing is left and no fetch_latex.py is running. Width: LABEL_PAPERS x LABEL_THREADS.
cd "$(dirname "$0")/../.."; Q=$1; N=${2:-8}
while true; do
  todo=(); for a in ${(f)"$(<$Q)"}; do d=library/arxiv/${a%%.*}/$a
    [[ -f $d/parsed/doc.json && ! -s $d/extract/paragraphs.v3.json.raw.json ]] && todo+=$a; (( ${#todo} >= N )) && break; done
  if (( ${#todo} == 0 )); then pgrep -f fetch_latex.py >/dev/null || break; sleep 60; continue; fi
  while (( $(sysctl -n vm.swapusage | sed -E 's/.*used = ([0-9]+).*/\1/') > 1024 )); do sleep 60; done
  echo "== $(date +%T) labelling ${todo[*]}"
  nice -n 10 scripts/pilot/v3_batch.sh $todo 2>&1 | grep -E "^(labelled|resolved)" | cut -c1-160
done
echo FOLLOW-DONE
