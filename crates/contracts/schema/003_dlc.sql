-- Schéma v3 : DLC de Steam. SQLite ne modifie pas une contrainte : la table est refaite, lignes
-- comprises. `razzia-core` coupe les clés étrangères le temps de la migration, puis les vérifie :
-- sinon, supprimer l'ancienne table effacerait aussi ses sources.

CREATE TABLE offer_v3 (
  account_id     TEXT NOT NULL,
  offer_id       TEXT NOT NULL,
  -- +1 quand une offre expirée revient plus tard.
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
  -- Jeu de base d'un DLC, si la boutique le nomme.
  base_ref       TEXT,
  base_title     TEXT,
  base_free      INTEGER CHECK (base_free IN (0, 1)),
  PRIMARY KEY (account_id, offer_id),
  CHECK ((price_minor IS NULL) = (price_currency IS NULL)),
  CHECK ((state IN ('action_required', 'failed')) = (reason IS NOT NULL)),
  CHECK ((state = 'acquired') = (acquired_at IS NOT NULL)),
  CHECK (kind <> 'mystery' OR state IN ('detected', 'expired')),
  -- Aucun DLC chez Epic ni GOG : il ne pourrait donc jamais y être ajouté.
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
