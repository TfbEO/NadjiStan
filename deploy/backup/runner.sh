#!/bin/sh
set -eu
umask 022
if [ "${1:-}" = restic ]; then shift; exec restic "$@"; fi
if [ "$RESTIC_REPOSITORY" = /repository ] && [ ! -f /repository/config ]; then
  restic init
fi
while :; do
  if sh /opt/snapshot.sh; then
    date +%s > /status/last_success
    echo 0 > /status/failed
    echo "Backup completed"
    delay=86400
  else
    echo 1 > /status/failed
    echo "Backup failed" >&2
    if [ "${1:-}" = once ]; then exit 1; fi
    delay=600
  fi
  if [ "${1:-}" = once ]; then exit 0; fi
  sleep "$delay" &
  wait $!
done
