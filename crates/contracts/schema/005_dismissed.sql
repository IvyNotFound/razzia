-- Schéma v5 : offre écartée par l'utilisateur (« Ne plus afficher »). L'état, la raison et les
-- tentatives ne bougent pas : l'annulation rend l'offre telle quelle, clic enregistré compris.
-- Gardé après la fin de l'offre, pour reconnaître la même période si elle revient.

ALTER TABLE offer ADD COLUMN dismissed_at TEXT
  CHECK (dismissed_at IS NULL OR state NOT IN ('claiming', 'already_owned'));
