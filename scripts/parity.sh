#!/bin/sh
# Row-level parity of two registry databases (Python build vs Rust build). sqldiff is not installed; this uses sqlite3.
# usage: scripts/parity.sh A.db B.db TABLE|QUERY.sql ...
#   TABLE      compares every column (use when both sides insert in the same order, so ids match)
#   QUERY.sql  compares the rows that query returns on each side (natural keys instead of ids; keep them in sql/parity/)
# Prints "<name>: only-in-A N, only-in-B M" per item; exits 1 if any differ.
set -eu
[ $# -ge 3 ] || { sed -n 2,6p "$0"; exit 2; }
a=$1; b=$2; shift 2; rc=0
for t in "$@"; do
  case $t in
    *.sql) q=$(cat "$t"); qa=$(printf '%s' "$q" | sed 's/\${db}/main/g'); qb=$(printf '%s' "$q" | sed 's/\${db}/b/g') ;;
    *) qa="select * from main.$t"; qb="select * from b.$t" ;;
  esac
  r=$(sqlite3 "$a" "attach '$b' as b; select (select count(*) from ($qa except $qb)), (select count(*) from ($qb except $qa));")
  na=${r%|*}; nb=${r#*|}
  echo "$t: only-in-A $na, only-in-B $nb"
  [ "$na" = 0 ] && [ "$nb" = 0 ] || rc=1
done
exit $rc
