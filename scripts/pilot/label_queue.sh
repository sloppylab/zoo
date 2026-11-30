#!/bin/zsh
# usage: scripts/pilot/label_queue.sh <queue file> [batch size=20]
# Labels a queue of parsed papers with label_v3 (v3_batch.sh: 2 papers in parallel x 4 Haiku threads), N papers per batch so
# labels and resolution land as it goes. Pauses while swap > 1 GB (the Mac swap-crashed 2026-11-30). Cached papers are skipped.
cd "$(dirname "$0")/../.."
Q=$1; N=${2:-20}; ids=(${(f)"$(<$Q)"})
for ((i=1; i<=${#ids}; i+=N)); do
  while (( $(sysctl -n vm.swapusage | sed -E 's/.*used = ([0-9]+).*/\1/') > 1024 )); do echo "swap > 1G, waiting"; sleep 60; done
  echo "== batch $(( (i-1)/N + 1 )) papers $i-$((i+N-1)) of ${#ids} $(date +%T)"
  nice -n 10 scripts/pilot/v3_batch.sh ${ids[@]:$((i-1)):$N} 2>&1 | grep -E "^(labelled|resolved)" | cut -c1-160
done
echo QUEUE-DONE
