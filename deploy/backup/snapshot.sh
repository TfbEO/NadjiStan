#!/bin/sh
set -eu
umask 077
# A private, disposable staging directory inside the backup container.
mkdir -p /work/photos
cd /work
trap 'rm -f database.dump manifest files checksums photos/*.jpg' EXIT
rm -f database.dump manifest files checksums photos/*.jpg
restic cat config >/dev/null
psql -X -v ON_ERROR_STOP=1 -f /opt/snapshot.sql
pg_restore --list database.dump >/dev/null
awk 'length($1)!=64 || $1 !~ /^[a-f0-9]+$/ || length($2)!=40 || $2 !~ /^[a-f0-9-]+\.jpg$/ {exit 1} {print $2}' manifest > files
if [ -s files ]; then
  if [ "$PHOTO_BACKEND" = s3 ]; then
    if [ "$PGUSER" = nadji_backup ]; then
      case "${PHOTO_ENDPOINT:-https://s3.amazonaws.com}" in https://*) ;; *) exit 1 ;; esac
    fi
    export RCLONE_CONFIG_MEDIA_TYPE=s3 RCLONE_CONFIG_MEDIA_PROVIDER=Other
    export RCLONE_CONFIG_MEDIA_ACCESS_KEY_ID="$PHOTO_ACCESS_KEY" RCLONE_CONFIG_MEDIA_SECRET_ACCESS_KEY="$PHOTO_SECRET_KEY"
    export RCLONE_CONFIG_MEDIA_REGION="$PHOTO_REGION" RCLONE_CONFIG_MEDIA_ENDPOINT="${PHOTO_ENDPOINT:-https://s3.$PHOTO_REGION.amazonaws.com}"
    rclone copy "media:$PHOTO_BUCKET" photos --files-from files --no-traverse
  else
    while read -r key; do cp "/photos/$key" photos/; done < files
  fi
  awk '{print $1 "  photos/" $2}' manifest > checksums
  sha256sum -cs checksums
fi
restic backup --host nadjistan --tag market /work/database.dump /work/photos /work/manifest
restic check
restic forget --host nadjistan --tag market --keep-daily 14 --keep-weekly 8 --keep-monthly 6 --prune
