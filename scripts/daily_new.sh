#!/bin/sh
# Daily "what's new": new arXiv CS/stat.ML papers + HF daily upvotes -> papers, vectors for them, ranked feed (#/new) and weekly digest (reports/new_digest_<YYYY-Www>.md).
# Metadata only (a few hundred KB per day; arXiv 3 s and HF 1 s between requests, no personal info in requests). No LLM calls.
# Each step is recorded in the observability DB (py/obs.py run, step "ingest"). Idempotent: raw responses are cached in library/_discovery/, papers are upserted.
# Schedule: scripts/launchd/org.sloppylab.zoo-daily-new.plist; install with scripts/install-daily-new.sh (not installed by default).
set -u
export ZOO_DB_URL="${ZOO_DB_URL:-postgresql://rumata@localhost:5433/zoo}"
cd "$(dirname "$0")/.."
mkdir -p logs reports
exec >>"logs/daily-new-$(date +%Y%m%d).log" 2>&1
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
LOCK=logs/.daily_new.lock
mkdir "$LOCK" 2>/dev/null || { echo "another daily_new is running; exit"; exit 0; }
trap 'rmdir "$LOCK"' EXIT
ZOO="${ZOO:-$HOME/disk/sloppylab/.cache/target/release/zoo}"
PY=.venv/bin/python; EMB="$HOME/disk/sloppylab/mop/classifiers/v2/.venv/bin/python"
# the Rust binary reads the live schema through the connection's search_path
RZ="postgresql://rumata@localhost:5433/zoo?options=-csearch_path%3Dlive"
# newest paper in the DB, minus 2 days (the arXiv API lags ~2 days; open windows are asked again)
SINCE=$($PY -I -c "import sys;sys.path.insert(0,'py');import pgdb,datetime as d;m=pgdb.connect().execute('select max(published) from papers').fetchone()[0][:10];print(d.date.fromisoformat(m)-d.timedelta(days=2))")
echo "daily_new $(date '+%F %T') since $SINCE"
FAILED=""
step() { name=$1; shift; echo "== $(date '+%F %T') $name"; if $PY -I py/obs.py run --step ingest --item "$name" -- "$@"; then echo "-- ok $name"; else echo "!! FAILED $name"; FAILED="$FAILED $name"; fi; }
step hf-daily  env ZOO_DB_URL="$RZ" "$ZOO" paper discover --source hf-daily --since "$(date -u -v-3d +%F)"
step arxiv-new env ZOO_DB_URL="$RZ" "$ZOO" paper discover --source arxiv --since "$SINCE"
step embed-new "$EMB" -I scripts/search_embed.py new 14     # current default model (ZOO_SEARCH_MODEL / py/search_models.py); only papers without a vector
step rank-new  $PY -I py/new_feed.py build 7
[ -n "$FAILED" ] && { echo "done with failures:$FAILED"; exit 1; }
echo "done $(date '+%F %T')"; find logs -name 'daily-new-*.log' -mtime +30 -delete
