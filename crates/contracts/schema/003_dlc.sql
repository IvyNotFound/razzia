-- Schema v3: Steam DLC. SQLite cannot alter a constraint, so the table is rebuilt with its rows.
-- `razzia-core` turns foreign keys off during the migration, then checks them: otherwise, dropping
-- the old table would also delete its sources.

CREATE TABLE offer_v3 (
  account_id     TEXT NOT NULL,
  offer_id       TEXT NOT NULL,
  -- +1 when an expired offer comes back later.
  cycle          INTEGER NOT NULL DEFAULT 1 CHECK (cycle >= 1),
  store          TEXT NOT NULL CHECK (store IN ('epic', 'gog', 'steam')),
  kind           TEXT NOT NULL CHECK (kind IN ('game', 'mystery', 'dlc')),
  title          TEXT NOT NULL,
  product_ref    TEXT NOT NULL,
  claim_ref      TEXT,
  page_url       TEXT NOT NULL,
  cover_url      TEXT,
  price_minor    INTEGER CHECK (price_minor >= 0),
  price_currency TEXT,
  starts_at      TEXT,
  ends_at        TEXT,
  state          TEXT NOT NULL CHECK (state IN ('detected', 'confirmed', 'claiming', 'acquired',
                   'already_owned', 'action_required', 'failed', 'expired')),
  reason         TEXT,
  detected_at    TEXT NOT NULL,
  updated_at     TEXT NOT NULL,
  acquired_at    TEXT,
  -- Base game of a DLC, if the store names it.
  base_ref       TEXT,
  base_title     TEXT,
  base_free      INTEGER CHECK (base_free IN (0, 1)),
  PRIMARY KEY (account_id, offer_id),
  CHECK ((price_minor IS NULL) = (price_currency IS NULL)),
  CHECK ((state IN ('action_required', 'failed')) = (reason IS NOT NULL)),
  CHECK ((state = 'acquired') = (acquired_at IS NOT NULL)),
  CHECK (kind <> 'mystery' OR state IN ('detected', 'expired')),
  -- No DLC at Epic or GOG, so none can ever be added there.
  CHECK (kind <> 'dlc' OR store = 'steam'),
  CHECK ((base_ref IS NULL) = (base_title IS NULL)),
  CHECK (base_ref IS NULL OR kind = 'dlc'),
  CHECK (base_free IS NULL OR base_ref IS NOT NULL)
) STRICT, WITHOUT ROWID;

INSERT INTO offer_v3 (account_id, offer_id, cycle, store, kind, title, product_ref, claim_ref,
    page_url, cover_url, price_minor, price_currency, starts_at, ends_at, state, reason,
    detected_at, updated_at, acquired_at)
  SELECT account_id, offer_id, cycle, store, kind, title, product_ref, claim_ref,
    page_url, cover_url, price_minor, price_currency, starts_at, ends_at, state, reason,
    detected_at, updated_at, acquired_at
  FROM offer;
DROP TABLE offer;
ALTER TABLE offer_v3 RENAME TO offer;
CREATE INDEX offer_by_state ON offer (state);
