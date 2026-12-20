BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SELECT pg_export_snapshot() AS snapshot_id \gset
\setenv SNAPSHOT :snapshot_id
\copy (SELECT checksum,object_key FROM photos WHERE object_key IS NOT NULL ORDER BY object_key) TO '/work/manifest' WITH (FORMAT text)
\! pg_dump --snapshot="$SNAPSHOT" -Fc -f /work/database.dump
\if :SHELL_ERROR
  \quit 1
\endif
COMMIT;
