#!/bin/sh
# Click-test of the spec sheet: opens the model page, clicks every source chip (provenance drawer) and counts value links.
# usage: scripts/web-spec-check.sh [model-slug]   env PORT (default 8766). Exit 1 if a drawer failed to open or no value is a link.
set -u
cd "$(dirname "$0")/.."
PORT=${PORT:-8766}; SLUG=${1:-qwen3.8-27b}
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
curl -sf "http://127.0.0.1:$PORT/api/version" >/dev/null || { echo "no server on :$PORT"; exit 2; }
T=web/_spec_click.html; trap 'rm -f "$T"' EXIT
sed "s|deepseek-v4.1-flash|$SLUG|" scripts/fixtures/spec-click.html > "$T"
out=$("$CHROME" --headless=new --disable-gpu --user-data-dir="$(mktemp -d)" --virtual-time-budget=20000 --dump-dom "http://127.0.0.1:$PORT/_spec_click.html" 2>/dev/null | grep -o '<title>[^<]*</title>')
echo "$SLUG: $out"
echo "$out" | grep -q 'bad=0' && ! echo "$out" | grep -q 'buttons=0' && ! echo "$out" | grep -q 'factlinks=0'
