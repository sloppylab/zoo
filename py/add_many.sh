#!/bin/sh
# Import every repo in a file (one per line), N in parallel; failures logged and skipped. build.sh runs benchmarks + physics once later.
#   ./py/add_many.sh seeds/models/modern.txt [parallel=4]
cd "$(dirname "$0")/.."; mkdir -p reports logs
grep -v '^$' "$1" | xargs -P "${2:-4}" -I{} sh ./py/add_one.sh {}
echo "ALL DONE"
