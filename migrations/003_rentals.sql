ALTER TABLE accounts ADD COLUMN google_sub text UNIQUE;
ALTER TABLE accounts ALTER COLUMN password_hash DROP NOT NULL;
ALTER TABLE accounts ADD CONSTRAINT identity_required CHECK(password_hash IS NOT NULL OR google_sub IS NOT NULL);
ALTER TABLE accounts ADD COLUMN is_admin boolean NOT NULL DEFAULT false;

CREATE TABLE agencies(
 account_id int PRIMARY KEY REFERENCES accounts,
 legal_name text NOT NULL, registration text NOT NULL,
 status text NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','verified','rejected')),
 reviewed_by int REFERENCES accounts, reviewed_at timestamptz
);
CREATE UNIQUE INDEX verified_registration ON agencies(registration) WHERE status='verified';

ALTER TABLE listings DROP CONSTRAINT listings_offer_check,
 ADD CHECK(offer IN ('rent','daily','sale')),
 ADD COLUMN lat double precision, ADD COLUMN lon double precision,
 ADD CHECK ((lat IS NULL AND lon IS NULL) OR
 (lat IS NOT NULL AND lon IS NOT NULL AND lat BETWEEN 42.5 AND 45.4 AND lon BETWEEN 15.7 AND 19.7));

CREATE EXTENSION IF NOT EXISTS btree_gist;
CREATE TABLE blocks(
 id serial PRIMARY KEY, listing_id int NOT NULL REFERENCES listings,
 stay daterange NOT NULL CHECK(NOT isempty(stay)),
 EXCLUDE USING gist (listing_id WITH =,stay WITH &&)
);
ALTER VIEW catalog RENAME TO base_catalog;
CREATE VIEW catalog AS SELECT b.*,l.lat,l.lon,g.legal_name agency_name,
 (g.account_id IS NOT NULL) verified_agency
 FROM base_catalog b JOIN listings l ON l.id=b.id
 LEFT JOIN agencies g ON g.account_id=b.owner_id AND g.status='verified';
