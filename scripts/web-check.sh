#!/bin/sh
# Load catalogue views in headless Chrome: screenshot each and print console errors.
# usage: scripts/web-check.sh [hash ...]    (default: every main view)   env PORT (default 8766)
# Screenshots: $TMPDIR/web-check/<name>.png. Exit 1 if any page logged an error.
set -u
PORT=${PORT:-8766}; OUT=${TMPDIR:-/tmp}/web-check; mkdir -p "$OUT"
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
curl -sf "http://127.0.0.1:$PORT/api/version" >/dev/null || { echo "no server on :$PORT; start: ZOO_DB=... python3 -I py/serve.py $PORT"; exit 2; }
[ $# -gt 0 ] || set -- "#/models" "#/model/qwen3.8-27b/ov" "#/datasets" "#/coverage" "#/divergence" "#/oss"
rc=0
for h in "$@"; do
  name=$(printf '%s' "$h" | tr -c 'A-Za-z0-9._-' '_' | cut -c1-80)
  prof=$(mktemp -d)
  err=$("$CHROME" --headless=new --disable-gpu --no-first-run --user-data-dir="$prof" --window-size=1440,1000 \
        --virtual-time-budget=15000 --enable-logging=stderr --v=0 --screenshot="$OUT/$name.png" \
        "http://127.0.0.1:$PORT/$h" 2>&1 | grep -E 'CONSOLE|Uncaught' | grep -viE 'favicon|DevTools' )
  rm -rf "$prof"
  if [ -n "$err" ]; then echo "FAIL $h"; echo "$err" | head -5; rc=1; else echo "ok   $h  -> $OUT/$name.png"; fi
done
exit $rc
