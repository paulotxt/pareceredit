#!/bin/sh
# A/B of the music after a jump (ADR 0031, items 20 and 21): runs of the
# `pulo` group of the Sprint 17 accept until the side has 3 valid ones.
#
#   sh scripts/s17-ab.sh antes|depois
#
# A run counts only if it measured: its accept ended with no error or only
# with "criteria not met", and its probe report is newer than its start.
# Otherwise the script stops (exit 2) and the run does not count; running
# the script again goes on from the valid runs already in logs/.
# Each run keeps, in logs/: the log, the probe report, the metrics and a
# .meta file with the commit, the changed files and the SHA-256 of the
# report. Summary: python scripts/s17-ab.py
set -u
side=${1:?antes or depois}
probe=logs/s14-sonda-projeto-pulo.json
mkdir -p logs
valid() { [ -f "logs/s17-ab-$side-$1.meta" ]; }
n=0
while [ "$n" -lt 3 ]; do
  n=$((n + 1))
  if valid "$n"; then continue; fi
  base=logs/s17-ab-$side-$n
  stamp=$(mktemp)
  PARECEREDIT_ACCEPT_ONLY=pulo cargo xtask accept --sprint 17 > "$base.log" 2>&1
  code=$?
  errors=$(grep '^error:' "$base.log" | grep -v '^error: criteria not met' || true)
  if [ "$code" -ne 0 ] && { [ -n "$errors" ] || ! grep -q '^error: criteria not met' "$base.log"; }; then
    echo "run $side-$n did not measure (exit $code): $errors" >&2
    mv "$base.log" "$base.invalid.log"
    rm -f "$stamp"
    exit 2
  fi
  if [ ! "$probe" -nt "$stamp" ]; then
    echo "run $side-$n left no new probe report" >&2
    mv "$base.log" "$base.invalid.log"
    rm -f "$stamp"
    exit 2
  fi
  rm -f "$stamp"
  cp "$probe" "$base.json"
  cp docs/sprints/sprint-17-metricas.json "$base-metricas.json"
  {
    echo "commit $(git rev-parse HEAD)"
    echo "changed $(git status --porcelain | wc -l)"
    echo "report $(sha256sum "$base.json" | cut -d' ' -f1)"
  } > "$base.meta"
  echo "run $side-$n measured"
done
echo "done-$side"
