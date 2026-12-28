-- Schema v5: offer dismissed by the user ("Don't show again"). State, reason and attempts do not
-- change: undoing gives the offer back as it was, recorded click included. Kept after the offer
-- ends, to recognize the same period if it comes back.

ALTER TABLE offer ADD COLUMN dismissed_at TEXT
  CHECK (dismissed_at IS NULL OR state NOT IN ('claiming', 'already_owned'));
