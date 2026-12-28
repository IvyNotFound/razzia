-- Schéma v2 : fiches des jeux. Un simple cache de textes publics, sans lien avec un compte :
-- le vider ne perd rien.

CREATE TABLE game_details (
  offer_id     TEXT NOT NULL,
  -- Langue demandée. Celle du texte est dans `details_json`.
  language     TEXT NOT NULL,
  -- `GameDetails` sérialisé. NULL : la boutique n'a rien sur ce jeu.
  details_json TEXT,
  fetched_at   TEXT NOT NULL,
  PRIMARY KEY (offer_id, language)
) STRICT;
