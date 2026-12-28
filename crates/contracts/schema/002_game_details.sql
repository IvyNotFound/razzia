-- Schema v2: game details. A plain cache of public texts, not linked to any account: clearing it
-- loses nothing.

CREATE TABLE game_details (
  offer_id     TEXT NOT NULL,
  -- Requested language. The language of the text is in `details_json`.
  language     TEXT NOT NULL,
  -- Serialized `GameDetails`. NULL: the store has nothing on this game.
  details_json TEXT,
  fetched_at   TEXT NOT NULL,
  PRIMARY KEY (offer_id, language)
) STRICT;
