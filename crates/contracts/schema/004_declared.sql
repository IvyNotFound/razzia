-- Schéma v4 : « Je l'ai ajouté » compte comme un jeu récupéré, et peut s'annuler.

ALTER TABLE offer ADD COLUMN declared_at TEXT
  CHECK (declared_at IS NULL OR state = 'already_owned');
-- État et raison à rendre si l'utilisateur annule. NULL pour une déclaration d'avant la v4.
ALTER TABLE offer ADD COLUMN declared_from TEXT
  CHECK (declared_from IS NULL OR declared_at IS NOT NULL);
ALTER TABLE offer ADD COLUMN declared_reason TEXT
  CHECK (declared_reason IS NULL OR declared_from IN ('action_required', 'failed'));

-- Seul le journal distingue une déclaration d'un jeu que la boutique disait déjà possédé. Sa
-- dernière entrée fait foi ; effacée après 90 jours, l'offre reste hors de l'historique.
UPDATE offer SET declared_at = (
  SELECT j.at FROM journal j
  WHERE j.offer_id = offer.offer_id AND j.code = 'offer_already_owned' AND j.at >= offer.detected_at
  ORDER BY j.id DESC LIMIT 1)
WHERE state = 'already_owned' AND (
  SELECT j.detail FROM journal j
  WHERE j.offer_id = offer.offer_id AND j.code = 'offer_already_owned' AND j.at >= offer.detected_at
  ORDER BY j.id DESC LIMIT 1) = 'declared';
