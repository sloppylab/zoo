#!/bin/sh
cd "$(dirname "$0")/.." && sqlite3 runs.db < sql/schema_runs.sql && echo "runs.db ready"
