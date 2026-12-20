ALTER TABLE photos ALTER COLUMN data DROP NOT NULL,
 ADD COLUMN object_key text UNIQUE CHECK(object_key ~ '^[0-9a-f-]{36}\.jpg$'),
 ADD COLUMN checksum text CHECK(checksum ~ '^[0-9a-f]{64}$'),
 ADD CHECK ((data IS NOT NULL AND object_key IS NULL AND checksum IS NULL)
 OR (data IS NULL AND object_key IS NOT NULL AND checksum IS NOT NULL));
-- Pending entries survive a cancelled upload. Committed photos cancel collection.
CREATE TABLE photo_gc(object_key text PRIMARY KEY, due timestamptz NOT NULL DEFAULT now()+interval '24 hours');
CREATE INDEX photo_due ON photo_gc(due);
CREATE FUNCTION retire_photo() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF OLD.object_key IS NOT NULL THEN
   INSERT INTO photo_gc(object_key) VALUES(OLD.object_key) ON CONFLICT DO NOTHING;
 END IF;
 RETURN OLD;
END $$;
CREATE TRIGGER retire_photo AFTER DELETE ON photos FOR EACH ROW EXECUTE FUNCTION retire_photo();
