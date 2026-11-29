#!/bin/sh
# Install (or reinstall) the daily what is new feed as a launchd agent on this Mac. Uninstall: scripts/install-update.sh --remove
set -eu
ZOO_DIR=$(cd "$(dirname "$0")/.." && pwd)
DST="$HOME/Library/LaunchAgents/org.sloppylab.zoo-daily-new.plist"
launchctl bootout "gui/$(id -u)" "$DST" 2>/dev/null || true
if [ "${1:-}" = --remove ]; then rm -f "$DST"; echo "removed"; exit 0; fi
mkdir -p "$ZOO_DIR/logs" "$HOME/Library/LaunchAgents"
sed "s|ZOO_DIR|$ZOO_DIR|g" "$ZOO_DIR/scripts/launchd/org.sloppylab.zoo-daily-new.plist" > "$DST"
launchctl bootstrap "gui/$(id -u)" "$DST"
echo "installed: daily 07:30, logs in $ZOO_DIR/logs/daily-new-*.log"
