#!/bin/sh
# Scheduled runner for the hourly and weekly sources (the daily ones run inside scripts/update.sh). usage: scripts/sources.sh hourly|weekly|daily|due
# One lock per cadence, one log per day, per-source isolation and obs runs in py/sources.py; exit 1 when any source failed.
# Install the launchd jobs with scripts/install-sources.sh.
set -u
CAD="${1:?usage: sources.sh hourly|daily|weekly|due}"
export ZOO_DB_URL="${ZOO_DB_URL:-postgresql://rumata@localhost:5433/zoo}"
cd "$(dirname "$0")/.."
mkdir -p logs
exec >>"logs/sources-$CAD-$(date +%Y%m%d).log" 2>&1
export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/postgresql@18/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
LOCK="logs/.sources-$CAD.lock"
mkdir "$LOCK" 2>/dev/null || { echo "another $CAD run is active ($LOCK); exit"; exit 0; }
trap 'rmdir "$LOCK"' EXIT
OBS_BATCH="$CAD" .venv/bin/python -I py/sources.py run "$CAD"; rc=$?
find logs -name "sources-$CAD-*.log" -mtime +30 -delete; find logs/sources -name '*.log' -mtime +30 -delete 2>/dev/null
exit $rc
