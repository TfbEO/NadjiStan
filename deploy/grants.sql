\set ON_ERROR_STOP on
\getenv backup_password BACKUP_DB_PASSWORD
SELECT 'CREATE ROLE nadji_backup LOGIN' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname='nadji_backup') \gexec
ALTER ROLE nadji_backup WITH PASSWORD :'backup_password' NOSUPERUSER NOCREATEDB NOCREATEROLE;
GRANT USAGE ON SCHEMA public TO nadji_backup;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO nadji_backup;
GRANT SELECT ON ALL SEQUENCES IN SCHEMA public TO nadji_backup;
\getenv api_password API_DB_PASSWORD
SELECT 'CREATE ROLE nadji_api LOGIN' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname='nadji_api') \gexec
ALTER ROLE nadji_api WITH PASSWORD :'api_password' NOSUPERUSER NOCREATEDB NOCREATEROLE;
ALTER ROLE nadji_api SET statement_timeout='8s';
ALTER ROLE nadji_api SET idle_in_transaction_session_timeout='30s';
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO nadji_api;
GRANT SELECT, INSERT(email,name,password_hash,google_sub,verified),
 UPDATE(password_hash,google_sub,verified,suspended) ON accounts TO nadji_api;
GRANT SELECT ON catalog,locations TO nadji_api;
GRANT SELECT, INSERT, UPDATE ON reports, agencies, listings, feedback, threads, notifications TO nadji_api;
GRANT SELECT, INSERT ON messages TO nadji_api;
GRANT SELECT, INSERT, DELETE ON sessions, photos, blocks, searches, photo_gc TO nadji_api;
GRANT SELECT, INSERT, UPDATE, DELETE ON limits, favorites, challenges TO nadji_api;
GRANT UPDATE(data,object_key,checksum) ON photos TO nadji_api;
GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO nadji_api;
