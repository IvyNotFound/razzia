-- Content of a v1 database filled by razzia 0.1.4, extracted table by table. Only the names of the
-- fictional games were translated since; `tous` is what that version wrote.
-- Frozen: this is the proof that a user's data goes through the migrations.

INSERT INTO account (account_id, store, state, checked_at) VALUES
  ('default', 'epic', 'connected', '2026-12-20T19:00:00.000Z'),
  ('default', 'gog', 'expired', '2026-12-20T19:00:00.000Z'),
  ('default', 'steam', 'unknown', '2026-12-20T19:00:00.000Z');

INSERT INTO offer (account_id, offer_id, cycle, store, kind, title, product_ref, claim_ref, page_url, cover_url, price_minor, price_currency, starts_at, ends_at, state, reason, detected_at, updated_at, acquired_at) VALUES
  ('default', 'epic:acquired', 1, 'epic', 'game', 'Acquired game', 'acquired', NULL, 'https://example.test/acquired', 'https://example.test/acquired.jpg', 1999, 'EUR', '2026-12-20T18:00:00.000Z', '2026-12-30T18:00:00.000Z', 'acquired', NULL, '2026-12-20T19:00:00.000Z', '2026-12-20T22:00:00.000Z', '2026-12-20T22:00:00.000Z'),
  ('default', 'epic:confirmed', 1, 'epic', 'game', 'Confirmed game', 'confirmed', NULL, 'https://example.test/confirmed', 'https://example.test/confirmed.jpg', 1999, 'EUR', '2026-12-20T18:00:00.000Z', '2026-12-30T18:00:00.000Z', 'confirmed', NULL, '2026-12-20T19:00:00.000Z', '2026-12-20T20:00:00.000Z', NULL),
  ('default', 'epic:cut', 1, 'epic', 'game', 'Interrupted claim', 'cut', NULL, 'https://example.test/cut', 'https://example.test/cut.jpg', 1999, 'EUR', '2026-12-20T18:00:00.000Z', '2026-12-30T18:00:00.000Z', 'claiming', NULL, '2026-12-20T19:00:00.000Z', '2026-12-20T23:00:00.000Z', NULL),
  ('default', 'epic:detected', 1, 'epic', 'game', 'The Château''s Secret', 'detected', NULL, 'https://example.test/detected', 'https://example.test/detected.jpg', 1999, 'EUR', '2026-12-20T18:00:00.000Z', '2026-12-30T18:00:00.000Z', 'detected', NULL, '2026-12-20T19:00:00.000Z', '2026-12-20T19:00:00.000Z', NULL),
  ('default', 'epic:failed', 1, 'epic', 'game', 'Failed game', 'failed', NULL, 'https://example.test/failed', 'https://example.test/failed.jpg', 1999, 'EUR', '2026-12-20T18:00:00.000Z', '2026-12-30T18:00:00.000Z', 'failed', 'store_changed', '2026-12-20T19:00:00.000Z', '2026-12-20T22:00:00.000Z', NULL),
  ('default', 'gog:42', 1, 'gog', 'game', 'Ownership to check', '42', NULL, 'https://example.test/42', 'https://example.test/42.jpg', 1999, 'EUR', '2026-12-20T18:00:00.000Z', '2026-12-30T18:00:00.000Z', 'action_required', 'check_possession', '2026-12-20T19:00:00.000Z', '2026-12-20T22:00:00.000Z', NULL),
  ('default', 'gog:43', 2, 'gog', 'game', 'Returned then expired', '43', NULL, 'https://example.test/43', 'https://example.test/43.jpg', 1999, 'EUR', '2026-12-20T18:00:00.000Z', '2026-12-30T18:00:00.000Z', 'expired', NULL, '2026-12-20T19:00:00.000Z', '2026-12-20T22:00:00.000Z', NULL),
  ('default', 'steam:7', 1, 'steam', 'game', 'Already owned', '7', NULL, 'https://example.test/7', 'https://example.test/7.jpg', 1999, 'EUR', '2026-12-20T18:00:00.000Z', '2026-12-30T18:00:00.000Z', 'already_owned', NULL, '2026-12-20T19:00:00.000Z', '2026-12-20T21:00:00.000Z', NULL);

INSERT INTO offer_source (account_id, offer_id, source, seen_at) VALUES
  ('default', 'epic:acquired', 'epic_feed', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:acquired', 'gamer_power', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:confirmed', 'epic_feed', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:confirmed', 'gamer_power', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:cut', 'epic_feed', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:cut', 'gamer_power', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:detected', 'epic_feed', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:detected', 'gamer_power', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:failed', 'epic_feed', '2026-12-20T19:00:00.000Z'),
  ('default', 'epic:failed', 'gamer_power', '2026-12-20T19:00:00.000Z'),
  ('default', 'gog:42', 'epic_feed', '2026-12-20T19:00:00.000Z'),
  ('default', 'gog:42', 'gamer_power', '2026-12-20T19:00:00.000Z'),
  ('default', 'gog:43', 'epic_feed', '2026-12-20T19:00:00.000Z'),
  ('default', 'gog:43', 'gamer_power', '2026-12-20T19:00:00.000Z'),
  ('default', 'steam:7', 'epic_feed', '2026-12-20T19:00:00.000Z'),
  ('default', 'steam:7', 'gamer_power', '2026-12-20T19:00:00.000Z');

INSERT INTO attempt (attempt_id, account_id, offer_id, cycle, started_at, proof_json, click_committed_at, finished_at, outcome, recovery_json, settled_at) VALUES
  (1, 'default', 'epic:acquired', 1, '2026-12-20T21:00:00.000Z', '{"type":"total","raw":"0,00 €"}', '2026-12-20T21:00:00.000Z', '2026-12-20T22:00:00.000Z', 'acquired', '{"toggles":[{"key":"marketing","enabled":false}]}', NULL),
  (2, 'default', 'gog:42', 1, '2026-12-20T21:00:00.000Z', '{"type":"total","raw":"0,00 €"}', '2026-12-20T21:00:00.000Z', '2026-12-20T22:00:00.000Z', 'unproven', '{"toggles":[{"key":"marketing","enabled":false}]}', NULL),
  (3, 'default', 'epic:cut', 1, '2026-12-20T23:00:00.000Z', '{"type":"total","raw":"0,00 €"}', '2026-12-20T23:00:00.000Z', NULL, NULL, NULL, NULL);

INSERT INTO setting (key, value) VALUES
  ('last_check_at', '2026-12-20T23:00:00.000Z'),
  ('paused', 'true'),
  ('settings', '{"autostart":false,"check_interval_minutes":120,"notify_acquired":true,"notify_action":false,"modes":{"epic":"auto","gog":"auto","steam":"notify"},"onboarding_done":true,"language":"fr"}'),
  ('version', '0.1.4');

INSERT INTO journal (id, at, level, code, store, offer_id, detail) VALUES
  (1, '2026-12-20T18:00:00.000Z', 'info', 'version_started', NULL, NULL, '0.1.4'),
  (2, '2026-12-20T18:00:00.000Z', 'info', 'click_policy', NULL, NULL, 'tous'),
  (3, '2026-12-20T19:00:00.000Z', 'info', 'offer_detected', 'epic', 'epic:detected', NULL),
  (4, '2026-12-20T19:00:00.000Z', 'info', 'offer_detected', 'epic', 'epic:confirmed', NULL),
  (5, '2026-12-20T20:00:00.000Z', 'info', 'offer_confirmed', 'epic', 'epic:confirmed', NULL),
  (6, '2026-12-20T19:00:00.000Z', 'info', 'offer_detected', 'epic', 'epic:acquired', NULL),
  (7, '2026-12-20T20:00:00.000Z', 'info', 'offer_confirmed', 'epic', 'epic:acquired', NULL),
  (8, '2026-12-20T21:00:00.000Z', 'info', 'attempt_started', 'epic', 'epic:acquired', NULL),
  (9, '2026-12-20T21:00:00.000Z', 'info', 'click_committed', 'epic', 'epic:acquired', NULL),
  (10, '2026-12-20T22:00:00.000Z', 'info', 'attempt_finished', 'epic', 'epic:acquired', 'acquired'),
  (11, '2026-12-20T22:00:00.000Z', 'info', 'offer_acquired', 'epic', 'epic:acquired', NULL),
  (12, '2026-12-20T22:00:00.000Z', 'info', 'notified_acquired', 'epic', 'epic:acquired', NULL),
  (13, '2026-12-20T19:00:00.000Z', 'info', 'offer_detected', 'gog', 'gog:42', NULL),
  (14, '2026-12-20T20:00:00.000Z', 'info', 'offer_confirmed', 'gog', 'gog:42', NULL),
  (15, '2026-12-20T21:00:00.000Z', 'info', 'attempt_started', 'gog', 'gog:42', NULL),
  (16, '2026-12-20T21:00:00.000Z', 'info', 'click_committed', 'gog', 'gog:42', NULL),
  (17, '2026-12-20T22:00:00.000Z', 'info', 'attempt_finished', 'gog', 'gog:42', 'unproven'),
  (18, '2026-12-20T22:00:00.000Z', 'warn', 'offer_action_required', 'gog', 'gog:42', 'check_possession'),
  (19, '2026-12-20T19:00:00.000Z', 'info', 'offer_detected', 'steam', 'steam:7', NULL),
  (20, '2026-12-20T20:00:00.000Z', 'info', 'offer_confirmed', 'steam', 'steam:7', NULL),
  (21, '2026-12-20T21:00:00.000Z', 'info', 'offer_already_owned', 'steam', 'steam:7', 'declared'),
  (22, '2026-12-20T19:00:00.000Z', 'info', 'offer_detected', 'epic', 'epic:failed', NULL),
  (23, '2026-12-20T20:00:00.000Z', 'info', 'offer_confirmed', 'epic', 'epic:failed', NULL),
  (24, '2026-12-20T21:00:00.000Z', 'warn', 'offer_failed', 'epic', 'epic:failed', 'store_changed'),
  (25, '2026-12-20T22:00:00.000Z', 'warn', 'offer_failed', 'epic', 'epic:failed', 'store_changed'),
  (26, '2026-12-20T19:00:00.000Z', 'info', 'offer_detected', 'gog', 'gog:43', NULL),
  (27, '2026-12-20T20:00:00.000Z', 'info', 'offer_confirmed', 'gog', 'gog:43', NULL),
  (28, '2026-12-20T21:00:00.000Z', 'info', 'offer_expired', 'gog', 'gog:43', NULL),
  (29, '2026-12-20T19:00:00.000Z', 'info', 'offer_returned', 'gog', 'gog:43', NULL),
  (30, '2026-12-20T20:00:00.000Z', 'info', 'offer_confirmed', 'gog', 'gog:43', NULL),
  (31, '2026-12-20T22:00:00.000Z', 'info', 'offer_expired', 'gog', 'gog:43', NULL),
  (32, '2026-12-20T19:00:00.000Z', 'info', 'offer_detected', 'epic', 'epic:cut', NULL),
  (33, '2026-12-20T20:00:00.000Z', 'info', 'offer_confirmed', 'epic', 'epic:cut', NULL),
  (34, '2026-12-20T23:00:00.000Z', 'info', 'attempt_started', 'epic', 'epic:cut', NULL),
  (35, '2026-12-20T23:00:00.000Z', 'info', 'click_committed', 'epic', 'epic:cut', NULL);
