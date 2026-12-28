-- Schema v1. Dates in UTC, RFC 3339 format. Amounts in cents. No session data, no account name, no
-- URL containing a token.

CREATE TABLE account (
  account_id TEXT NOT NULL,
  store      TEXT NOT NULL CHECK (store IN ('epic', 'gog', 'steam')),
  state      TEXT NOT NULL DEFAULT 'unknown'
             CHECK (state IN ('connected', 'disconnected', 'expired', 'unknown')),
  checked_at TEXT,
  PRIMARY KEY (account_id, store)
) STRICT, WITHOUT ROWID;

CREATE TABLE offer (
  account_id     TEXT NOT NULL,
  offer_id       TEXT NOT NULL,
  -- +1 when an expired offer comes back later.
  cycle          INTEGER NOT NULL DEFAULT 1 CHECK (cycle >= 1),
  store          TEXT NOT NULL CHECK (store IN ('epic', 'gog', 'steam')),
  kind           TEXT NOT NULL CHECK (kind IN ('game', 'mystery')),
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
  PRIMARY KEY (account_id, offer_id),
  CHECK ((price_minor IS NULL) = (price_currency IS NULL)),
  CHECK ((state IN ('action_required', 'failed')) = (reason IS NOT NULL)),
  CHECK ((state = 'acquired') = (acquired_at IS NOT NULL)),
  CHECK (kind = 'game' OR state IN ('detected', 'expired'))
) STRICT, WITHOUT ROWID;

CREATE INDEX offer_by_state ON offer (state);

CREATE TABLE offer_source (
  account_id TEXT NOT NULL,
  offer_id   TEXT NOT NULL,
  source     TEXT NOT NULL CHECK (source IN ('epic_feed', 'gog_sections', 'steam_search', 'gamer_power')),
  seen_at    TEXT NOT NULL,
  PRIMARY KEY (account_id, offer_id, source),
  FOREIGN KEY (account_id, offer_id) REFERENCES offer (account_id, offer_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

CREATE TABLE attempt (
  attempt_id         INTEGER PRIMARY KEY,
  account_id         TEXT NOT NULL,
  offer_id           TEXT NOT NULL,
  cycle              INTEGER NOT NULL,
  started_at         TEXT NOT NULL,
  proof_json         TEXT,
  -- Written BEFORE the final click. Set without an outcome: never click again, read ownership
  -- again.
  click_committed_at TEXT,
  finished_at        TEXT,
  outcome            TEXT,
  recovery_json      TEXT,
  settled_at         TEXT,
  FOREIGN KEY (account_id, offer_id) REFERENCES offer (account_id, offer_id),
  CHECK (click_committed_at IS NULL OR proof_json IS NOT NULL),
  CHECK ((finished_at IS NULL) = (outcome IS NULL))
) STRICT;

-- Only one open attempt at a time, across all stores.
CREATE UNIQUE INDEX attempt_single_open ON attempt ((1)) WHERE finished_at IS NULL;
-- One final click per offer and per cycle, guaranteed by the database.
CREATE UNIQUE INDEX attempt_single_click ON attempt (account_id, offer_id, cycle)
  WHERE click_committed_at IS NOT NULL;

-- One row each: the serialized settings, and the paused state.
CREATE TABLE setting (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- Journal the user can read. `code` is stable, `detail` never holds page content.
CREATE TABLE journal (
  id       INTEGER PRIMARY KEY,
  at       TEXT NOT NULL,
  level    TEXT NOT NULL CHECK (level IN ('info', 'warn', 'error')),
  code     TEXT NOT NULL,
  store    TEXT,
  offer_id TEXT,
  detail   TEXT
) STRICT;
