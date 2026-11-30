#!/bin/zsh
# usage: scripts/fetch_parse_queue.sh <queue file> [batch=40]
# Downloads (LaTeX source + PDF) and parses papers in queue order, a batch at a time, so parsed papers appear as it goes.
cd "$(dirname "$0")/.."; Z=../.cache/target/release/zoo; ids=(${(f)"$(<$1)"}); N=${2:-40}
for ((i=1; i<=${#ids}; i+=N)); do
  b=(${ids[@]:$((i-1)):$N})
  echo "== $(date +%T) papers $i-$((i+N-1)) of ${#ids}"
  $Z paper fetch --bulk $b 2>&1 | tail -1
  nice -n 10 $Z paper parse $b 2>&1 | tail -1
done
echo FETCH-PARSE-DONE
