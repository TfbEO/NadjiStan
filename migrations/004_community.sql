ALTER TABLE accounts ADD COLUMN verified boolean NOT NULL DEFAULT false,
 ADD COLUMN suspended boolean NOT NULL DEFAULT false;
UPDATE accounts SET verified=true WHERE google_sub IS NOT NULL;
DELETE FROM sessions WHERE account IN (SELECT id FROM accounts WHERE NOT verified);
CREATE INDEX sessions_by_account ON sessions(account);
CREATE INDEX session_expiry ON sessions(expires);
CREATE TABLE challenges(
 digest bytea PRIMARY KEY, account int NOT NULL REFERENCES accounts,
 purpose text NOT NULL CHECK(purpose IN ('verify','reset')),
 issued timestamptz NOT NULL DEFAULT now(), expires timestamptz NOT NULL,
 UNIQUE(account,purpose)
);
CREATE TABLE favorites(
 account int REFERENCES accounts, listing_id int REFERENCES listings,
 added timestamptz DEFAULT now(), PRIMARY KEY(account,listing_id)
);
CREATE TABLE searches(
 id serial PRIMARY KEY, account int NOT NULL REFERENCES accounts,
 name text NOT NULL, filters jsonb NOT NULL, UNIQUE(account,name)
);
CREATE TABLE notifications(
 id serial PRIMARY KEY, account int NOT NULL REFERENCES accounts,
 kind text NOT NULL, resource_id int NOT NULL, created_at timestamptz DEFAULT now(), seen boolean DEFAULT false
);
CREATE INDEX notification_feed ON notifications(account,id DESC);
CREATE FUNCTION alert_recipient() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_TABLE_NAME='messages' THEN
  INSERT INTO notifications(account,kind,resource_id)
   SELECT CASE WHEN NEW.author=buyer THEN owner_id ELSE buyer END,'message',t.id
   FROM threads t JOIN listings l ON l.id=t.listing_id WHERE t.id=NEW.thread_id;
  PERFORM pg_notify('chat',NEW.thread_id::text);
 ELSIF TG_TABLE_NAME='feedback' THEN
  INSERT INTO notifications(account,kind,resource_id)
   SELECT owner_id,'feedback',id FROM listings WHERE id=NEW.listing_id AND owner_id<>NEW.author;
 ELSIF TG_TABLE_NAME='agencies' THEN
  INSERT INTO notifications(account,kind,resource_id) VALUES(NEW.account_id,'agency',NEW.account_id);
 ELSE
  INSERT INTO notifications(account,kind,resource_id)
   SELECT account,'price',NEW.id FROM favorites WHERE listing_id=NEW.id AND account<>NEW.owner_id;
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER chat_alert AFTER INSERT ON messages FOR EACH ROW EXECUTE FUNCTION alert_recipient();
CREATE TRIGGER feedback_alert AFTER INSERT ON feedback FOR EACH ROW EXECUTE FUNCTION alert_recipient();
CREATE TRIGGER agency_alert AFTER UPDATE OF status ON agencies FOR EACH ROW EXECUTE FUNCTION alert_recipient();
CREATE TRIGGER price_alert AFTER UPDATE OF price_bam ON listings FOR EACH ROW WHEN (NEW.price_bam<>OLD.price_bam) EXECUTE FUNCTION alert_recipient();
CREATE INDEX favorites_listing ON favorites(listing_id);
CREATE INDEX buyer_inbox ON threads(buyer,id);
CREATE INDEX active_listing ON listings(id DESC) WHERE active;
CREATE TABLE reports(
 id serial PRIMARY KEY, reporter int NOT NULL REFERENCES accounts, kind text NOT NULL,
 target int NOT NULL, reason text NOT NULL, created_at timestamptz DEFAULT now(),
 decision text CHECK(decision IN ('dismiss','remove','suspend','restore')),
 reviewer int REFERENCES accounts, reviewed_at timestamptz
);
CREATE UNIQUE INDEX pending_report ON reports(reporter,kind,target) WHERE decision IS NULL;
CREATE INDEX moderation_queue ON reports(id) WHERE decision IS NULL;
ALTER TABLE feedback ADD COLUMN hidden boolean NOT NULL DEFAULT false;
ALTER TABLE listings ADD COLUMN removed boolean NOT NULL DEFAULT false;
ALTER TABLE listings ADD CHECK(NOT (removed AND active));
CREATE TABLE limits(bucket text PRIMARY KEY, hits int NOT NULL, until_at timestamptz NOT NULL);
CREATE INDEX limit_expiry ON limits(until_at);
