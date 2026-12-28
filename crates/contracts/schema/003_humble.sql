-- Schéma v3 : comptes par site, et jeux d'un abonnement Humble Bundle.

-- SQLite ne modifie pas une contrainte : la table est refaite, lignes comprises.
CREATE TABLE account_v3 (
  account_id TEXT NOT NULL,
  site       TEXT NOT NULL CHECK (site IN ('epic', 'gog', 'steam', 'humble', 'battle_net')),
  state      TEXT NOT NULL DEFAULT 'unknown'
             CHECK (state IN ('connected', 'disconnected', 'expired', 'unknown')),
  checked_at TEXT,
  PRIMARY KEY (account_id, site)
) STRICT, WITHOUT ROWID;
INSERT INTO account_v3 (account_id, site, state, checked_at)
  SELECT account_id, store, state, checked_at FROM account;
DROP TABLE account;
ALTER TABLE account_v3 RENAME TO account;

-- Jamais une clé ni un lien d'activation.
CREATE TABLE humble_item (
  account_id TEXT NOT NULL,
  item_id    TEXT NOT NULL,
  -- Rang dans la dernière liste lue.
  position   INTEGER NOT NULL,
  title      TEXT NOT NULL,
  origin     TEXT,
  platform   TEXT NOT NULL CHECK (platform IN ('steam', 'gog', 'battle_net', 'unknown')),
  -- 'none', 'unreadable' ou AAAA-MM-JJ.
  expiry     TEXT NOT NULL,
  kind       TEXT NOT NULL CHECK (kind IN ('game', 'unsure')),
  bundle     INTEGER NOT NULL CHECK (bundle IN (0, 1)),
  keyless    INTEGER NOT NULL CHECK (keyless IN (0, 1)),
  owned      TEXT NOT NULL CHECK (owned IN ('yes', 'no', 'unknown')),
  state      TEXT NOT NULL DEFAULT 'available' CHECK (state IN ('available', 'to_check', 'owned')),
  updated_at TEXT NOT NULL,
  PRIMARY KEY (account_id, item_id)
) STRICT, WITHOUT ROWID;
