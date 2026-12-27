-- Schéma v1. Dates en UTC, format RFC 3339. Montants en centimes.
-- Aucune donnée de session, aucun nom de compte, aucune URL contenant un jeton.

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
  -- +1 quand une offre expirée revient plus tard.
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
  -- Écrit AVANT le clic final. Présent sans résultat : ne jamais recliquer, relire la possession.
  click_committed_at TEXT,
  finished_at        TEXT,
  outcome            TEXT,
  recovery_json      TEXT,
  settled_at         TEXT,
  FOREIGN KEY (account_id, offer_id) REFERENCES offer (account_id, offer_id),
  CHECK (click_committed_at IS NULL OR proof_json IS NOT NULL),
  CHECK ((finished_at IS NULL) = (outcome IS NULL))
) STRICT;

-- Une seule tentative ouverte à la fois, toutes boutiques confondues.
CREATE UNIQUE INDEX attempt_single_open ON attempt ((1)) WHERE finished_at IS NULL;
-- Un seul clic final par offre et par cycle, garanti par la base.
CREATE UNIQUE INDEX attempt_single_click ON attempt (account_id, offer_id, cycle)
  WHERE click_committed_at IS NOT NULL;

-- Une ligne : les réglages sérialisés, et l'état de pause.
CREATE TABLE setting (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- Journal lisible par l'utilisateur. `code` est stable, `detail` ne contient jamais de contenu de page.
CREATE TABLE journal (
  id       INTEGER PRIMARY KEY,
  at       TEXT NOT NULL,
  level    TEXT NOT NULL CHECK (level IN ('info', 'warn', 'error')),
  code     TEXT NOT NULL,
  store    TEXT,
  offer_id TEXT,
  detail   TEXT
) STRICT;
