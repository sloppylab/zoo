#!/bin/sh
# Install (or reinstall) every zoo launchd job: daily update (06:15), daily-new (07:30), hourly and weekly sources. Remove all: --remove
set -eu
ZOO_DIR=$(cd "$(dirname "$0")/.." && pwd); UID_=$(id -u); mkdir -p "$ZOO_DIR/logs" "$HOME/Library/LaunchAgents"
for n in zoo-update zoo-daily-new zoo-sources-hourly zoo-sources-weekly; do
  DST="$HOME/Library/LaunchAgents/org.sloppylab.$n.plist"
  launchctl bootout "gui/$UID_" "$DST" 2>/dev/null || true
  if [ "${1:-}" = --remove ]; then rm -f "$DST"; echo "removed $n"; continue; fi
  sed "s|ZOO_DIR|$ZOO_DIR|g" "$ZOO_DIR/scripts/launchd/org.sloppylab.$n.plist" > "$DST"
  launchctl bootstrap "gui/$UID_" "$DST"; echo "installed org.sloppylab.$n: $(grep -o '<key>Start[A-Za-z]*</key>.*' "$DST" | head -1 | sed 's/<[^>]*>/ /g')"
done
