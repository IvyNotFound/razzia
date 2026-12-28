-- Schema v4: "I added it" counts as a recovered game, and can be undone.

ALTER TABLE offer ADD COLUMN declared_at TEXT
  CHECK (declared_at IS NULL OR state = 'already_owned');
-- State and reason to restore if the user undoes it. NULL for a declaration made before v4.
ALTER TABLE offer ADD COLUMN declared_from TEXT
  CHECK (declared_from IS NULL OR declared_at IS NOT NULL);
ALTER TABLE offer ADD COLUMN declared_reason TEXT
  CHECK (declared_reason IS NULL OR declared_from IN ('action_required', 'failed'));

-- Only the journal tells a declaration from a game the store already reported as owned. Its last
-- entry decides; once deleted after 90 days, the offer stays out of the history.
UPDATE offer SET declared_at = (
  SELECT j.at FROM journal j
  WHERE j.offer_id = offer.offer_id AND j.code = 'offer_already_owned' AND j.at >= offer.detected_at
  ORDER BY j.id DESC LIMIT 1)
WHERE state = 'already_owned' AND (
  SELECT j.detail FROM journal j
  WHERE j.offer_id = offer.offer_id AND j.code = 'offer_already_owned' AND j.at >= offer.detected_at
  ORDER BY j.id DESC LIMIT 1) = 'declared';
