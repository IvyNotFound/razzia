use super::*;
use crate::{clock::Clock, guard::Guard};
use razzia_contracts::{
    policy::ClickPolicy::{self, All, Never},
    store::{ClaimGuard, FinalClickPermit, Refusal, Toggle},
};
use razzia_fakes::scenario;
use std::{fs, path::PathBuf};

fn now() -> DateTime<Utc> {
    Utc::now()
}

fn db_with(offer: &Offer) -> Db {
    let db = Db::open_in_memory().unwrap();
    db.record_discovered(offer, now()).unwrap();
    db.record_confirmed(offer, now()).unwrap();
    db
}

fn epic() -> Offer {
    scenario::offer(StoreId::Epic, "a")
}

fn free() -> FreeProof {
    FreeProof::Total {
        raw: Some("0,00 €".into()),
    }
}

/// File deleted at the end of the test.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("razzia-core-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir.join("razzia.db"))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}

struct FixedClock(DateTime<Utc>);

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

async fn authorize(
    db: &Db,
    attempt: i64,
    offer: &Offer,
    proof: &FreeProof,
    at: DateTime<Utc>,
    policy: ClickPolicy,
    allowed: bool,
) -> Result<FinalClickPermit, Refusal> {
    Guard {
        db,
        clock: &FixedClock(at),
        policy,
        attempt,
        offer,
        allowed: &|| allowed,
    }
    .authorize_final_click(proof)
    .await
}

// --- Opening ---

#[test]
fn a_new_base_is_migrated_and_reopened() {
    let file = TempFile::new("reopen");
    {
        let db = Db::open(&file.0).unwrap();
        db.record_discovered(&epic(), now()).unwrap();
        let conn = db.conn();
        let pragma = |name: &str| -> String {
            conn.pragma_query_value(None, name, |r| {
                r.get::<_, rusqlite::types::Value>(0)
                    .map(|v| format!("{v:?}"))
            })
            .unwrap()
        };
        assert_eq!(pragma("user_version"), "Integer(5)");
        assert_eq!(pragma("foreign_keys"), "Integer(1)");
        assert_eq!(pragma("synchronous"), "Integer(2)");
        assert_eq!(pragma("journal_mode"), "Text(\"wal\")");
    }
    let db = Db::open(&file.0).unwrap();
    let stored = db.offer(&epic().id).unwrap().unwrap();
    assert_eq!(stored.state, OfferState::Detected);
    assert_eq!(stored.offer.original_price, epic().original_price);
}

#[test]
fn an_unreadable_base_is_refused_and_left_untouched() {
    let file = TempFile::new("corrupt");
    let bytes = b"this is not an SQLite database, but a precious file".repeat(40);
    fs::write(&file.0, &bytes).unwrap();
    assert!(Db::open(&file.0).is_err());
    assert_eq!(fs::read(&file.0).unwrap(), bytes);
}

#[test]
fn a_newer_or_foreign_base_is_refused_and_left_untouched() {
    for (name, sql, version) in [
        ("newer", "CREATE TABLE future (x)", 6),
        ("foreign", "CREATE TABLE other (x)", 0),
        ("negative", "CREATE TABLE other (x)", -1),
    ] {
        let file = TempFile::new(name);
        let c = Connection::open(&file.0).unwrap();
        c.execute_batch(sql).unwrap();
        c.pragma_update(None, "user_version", version).unwrap();
        drop(c);
        let before = fs::read(&file.0).unwrap();
        assert!(Db::open(&file.0).is_err(), "{name}");
        assert_eq!(fs::read(&file.0).unwrap(), before, "{name}");
    }
}

#[test]
fn a_second_process_cannot_open_the_base() {
    let file = TempFile::new("exclusive");
    let _first = Db::open(&file.0).unwrap();
    assert!(Db::open(&file.0).is_err());
}

// --- Migrations ---

/// Content of a real v1 database, written by razzia 0.1.4.
const V1: &str = include_str!("v1.sql");
/// Tables never rebuilt, compared along with their schema.
const SAME_TABLES: [&str; 5] = ["account", "offer_source", "attempt", "setting", "journal"];
const V1_OFFER: &str = "SELECT account_id, offer_id, cycle, store, kind, title, product_ref,
    claim_ref, page_url, cover_url, price_minor, price_currency, starts_at, ends_at, state, reason,
    detected_at, updated_at, acquired_at FROM offer";

fn filled_v1(file: &TempFile) {
    let c = Connection::open(&file.0).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.pragma_update(None, "foreign_keys", true).unwrap();
    c.execute_batch(SCHEMA_V1).unwrap();
    c.execute_batch(V1).unwrap();
    c.pragma_update(None, "user_version", 1).unwrap();
}

/// The same database taken to v2 by razzia 0.1.5, with cached details.
fn filled_v2(file: &TempFile) {
    filled_v1(file);
    let db = Db::prepare(Connection::open(&file.0).unwrap(), &MIGRATIONS[..2]).unwrap();
    let id = OfferId("epic:acquired".into());
    let full = razzia_fakes::details::full(&id, "Acquired game", "fr");
    db.save_details(&id, "fr", Some(&full), now()).unwrap();
    db.save_details(&id, "de", None, now()).unwrap();
}

fn fill(file: &TempFile, version: i64) {
    match version {
        1 => filled_v1(file),
        2 => filled_v2(file),
        _ => {
            filled_v2(file);
            Db::prepare(
                Connection::open(&file.0).unwrap(),
                &MIGRATIONS[..version as usize],
            )
            .unwrap();
        }
    }
}

fn rows(c: &Connection, sql: &str) -> Vec<String> {
    let mut stmt = c.prepare(sql).unwrap();
    let columns = stmt.column_count();
    let rows = stmt.query_map([], |r| {
        let row: rusqlite::Result<Vec<rusqlite::types::Value>> =
            (0..columns).map(|i| r.get(i)).collect();
        Ok(format!("{:?}", row?))
    });
    rows.unwrap().map(|r| r.unwrap()).collect()
}

fn version(c: &Connection) -> i64 {
    c.pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

fn has_table(c: &Connection, name: &str) -> bool {
    let sql = "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = ?1)";
    c.query_row(sql, [name], |r| r.get(0)).unwrap()
}

/// Every row, and the schema of the tables that do not change.
fn content(c: &Connection) -> Vec<Vec<String>> {
    let mut out = vec![rows(c, V1_OFFER)];
    for table in SAME_TABLES {
        out.push(rows(c, &format!("SELECT * FROM {table}")));
        out.push(rows(
            c,
            &format!("SELECT sql FROM sqlite_schema WHERE tbl_name = '{table}' ORDER BY name"),
        ));
    }
    if has_table(c, "game_details") {
        out.push(rows(c, "SELECT * FROM game_details"));
    }
    out
}

#[test]
fn filled_v1_and_v2_bases_keep_every_row() {
    for old in [1, 2, 3, 4] {
        let file = TempFile::new(&format!("v{old}"));
        fill(&file, old);
        let c = Connection::open(&file.0).unwrap();
        let mut before = content(&c);
        assert_eq!(version(&c), old);
        assert_eq!(
            (before[0].len(), before[3].len()),
            (8, 16),
            "offers and sources"
        );
        if old == 1 {
            // The details table starts empty.
            before.push(vec![]);
        }
        drop(c);
        // Opened twice: the migration runs only once.
        for _ in 0..2 {
            let db = Db::open(&file.0).unwrap();
            assert_eq!(version(&db.conn()), 5);
            assert_eq!(content(&db.conn()), before);
            assert!(!has_table(&db.conn(), "offer_v3"));
            assert!(has_table(&db.conn(), "offer_by_state"));

            let settings = db.settings().unwrap();
            assert_eq!(settings.language.as_deref(), Some("fr"));
            assert!(!settings.include_dlc);
            assert!(db.paused().unwrap());
            assert_eq!(db.offers().unwrap().len(), 8);
            // `steam:7` had been declared: the journal proves it.
            let history = db.history().unwrap();
            let history: Vec<_> = history.iter().map(|i| (&*i.id.0, i.declared)).collect();
            assert_eq!(history, [("epic:acquired", false), ("steam:7", true)]);
            let open = db.open_attempt().unwrap().unwrap();
            assert!(
                open.clicked,
                "a click from before the migration stays protected"
            );
            assert!(db.begin_attempt(&open.offer_id, now()).is_err());

            // Foreign keys point to the new table, and are active again.
            let c = db.conn();
            assert!(rows(&c, "PRAGMA foreign_key_check").is_empty());
            let orphan = "INSERT INTO offer_source VALUES ('default', 'epic:x', 'epic_feed', 'd')";
            assert!(c.execute(orphan, []).is_err());
            let clicked = "DELETE FROM offer WHERE offer_id = 'epic:acquired'";
            assert!(c.execute(clicked, []).is_err());
        }
    }
}

#[test]
fn a_failed_migration_leaves_the_old_base_intact() {
    for old in [1, 2, 3, 4] {
        let file = TempFile::new(&format!("v{old}-failed"));
        fill(&file, old);
        let read = |c: &Connection| (version(c), content(c), has_table(c, "game_details"));
        let before = read(&Connection::open(&file.0).unwrap());
        // The last step breaks after the others succeeded: an error, or an orphan row.
        for last in [
            "CREATE TABLE extra (x); DELETE FROM journal; UPDATE missing SET x = 1;",
            "DELETE FROM offer WHERE offer_id = 'epic:acquired';",
        ] {
            let broken = [MIGRATIONS, &[last]].concat();
            assert!(Db::prepare(Connection::open(&file.0).unwrap(), &broken).is_err());
            assert_eq!(read(&Connection::open(&file.0).unwrap()), before);
        }
        // The fixed version picks it up.
        assert_eq!(version(&Db::open(&file.0).unwrap().conn()), 5);
    }
}

/// Only a certain declaration is taken back.
#[test]
fn old_declarations_are_only_taken_back_when_the_journal_proves_them() {
    let shop = "UPDATE journal SET detail = NULL WHERE offer_id = 'steam:7'
                AND code = 'offer_already_owned'";
    let other = "UPDATE journal SET detail = 'other' WHERE detail = 'declared'";
    let gone = "DELETE FROM journal WHERE offer_id = 'steam:7'";
    let older =
        "UPDATE offer SET detected_at = '2026-12-21T00:00:00.000Z' WHERE offer_id = 'steam:7'";
    let later = "INSERT INTO journal (at, level, code, store, offer_id)
                 VALUES ('2026-12-21T00:00:00.000Z', 'info', 'offer_already_owned', 'steam', 'steam:7')";
    for (name, sql, expected) in [
        ("sure", "SELECT 1", true),
        ("shop", shop, false),
        ("other", other, false),
        ("gone", gone, false),
        ("older", older, false),
        ("later", later, false),
    ] {
        let file = TempFile::new(&format!("declared-{name}"));
        filled_v1(&file);
        let c = Connection::open(&file.0).unwrap();
        c.execute_batch(sql).unwrap();
        drop(c);
        let db = Db::open(&file.0).unwrap();
        let id = OfferId("steam:7".into());
        assert_eq!(db.offer(&id).unwrap().unwrap().declared, expected, "{name}");
        let item = db.history().unwrap().into_iter().find(|i| i.id == id);
        assert_eq!(item.is_some(), expected, "{name}");
        let live = "2026-12-25T00:00:00Z".parse().unwrap();
        if let Some(item) = item {
            assert_eq!(date(item.acquired_at), "2026-12-20T21:00:00.000Z");
        }
        // Previous state unknown: the next confirmation will decide.
        assert_eq!(db.undeclare(&id, live).unwrap(), expected, "{name}");
        if expected {
            let state = db.offer(&id).unwrap().unwrap().state;
            assert_eq!(state, OfferState::Confirmed);
        }
    }
}

#[test]
fn the_base_only_accepts_a_dlc_from_steam() {
    let db = Db::open_in_memory().unwrap();
    let dlc = scenario::dlc("7");
    db.record_discovered(&dlc, now()).unwrap();
    db.record_confirmed(&dlc, now()).unwrap();
    let read = db.offer(&dlc.id).unwrap().unwrap().offer;
    assert_eq!(
        (read.kind, read.base_game),
        (dlc.kind, dlc.base_game.clone())
    );
    assert!(db.begin_attempt(&dlc.id, now()).is_ok());

    // Just detected, then announced as a game: it stays a DLC. The opposite becomes one.
    for (first, second) in [
        (OfferKind::Dlc, OfferKind::Game),
        (OfferKind::Game, OfferKind::Dlc),
    ] {
        let db = Db::open_in_memory().unwrap();
        for kind in [first, second] {
            let base_game = dlc.base_game.clone().filter(|_| kind == OfferKind::Dlc);
            let offer = Offer {
                kind,
                base_game,
                ..dlc.clone()
            };
            db.record_discovered(&offer, now()).unwrap();
        }
        let read = db.offer(&dlc.id).unwrap().unwrap().offer;
        assert_eq!(
            (read.kind, read.base_game),
            (dlc.kind, dlc.base_game.clone())
        );
    }
    for store in [StoreId::Epic, StoreId::Gog] {
        let other = Offer {
            id: OfferId::new(store, "7"),
            store,
            ..dlc.clone()
        };
        assert!(db.record_discovered(&other, now()).is_err());
        assert!(db.offer(&other.id).unwrap().is_none());
    }
}

#[test]
fn unreadable_details_are_asked_again() {
    let db = db_with(&epic());
    let id = epic().id;
    db.save_details(&id, "fr", None, now()).unwrap();
    assert!(db.details(&id, "fr").unwrap().is_some());
    let sql = "UPDATE game_details SET details_json = '{\"heading\": 1}'";
    db.conn().execute(sql, []).unwrap();
    assert!(db.details(&id, "fr").unwrap().is_none());
}

// --- Cycle ---

#[test]
fn an_offer_survives_the_round_trip() {
    let mut offer = epic();
    offer.claim_ref = Some("ns-id".into());
    offer.cover_url = Some("https://example.test/c.jpg".into());
    offer.sources = vec![SourceId::EpicFeed, SourceId::GamerPower];
    let db = db_with(&offer);
    let read = db.offer(&offer.id).unwrap().unwrap().offer;
    assert_eq!(read.ends_at.map(date), offer.ends_at.map(date));
    let same_dates = |mut o: Offer| {
        (o.starts_at, o.ends_at) = (None, None);
        o
    };
    assert_eq!(same_dates(read), same_dates(offer));
}

#[test]
fn every_transition_obeys_the_contract() {
    let db = db_with(&epic());
    let id = epic().id;
    let refused = db.transition(&id, Next::Acquired, None, now());
    assert!(matches!(refused, Err(DbError::Transition { .. })));
    let captcha = Next::Action(ActionReason::Captcha);
    assert!(db.transition(&id, captcha, None, now()).unwrap());
    assert!(!db.transition(&id, captcha, None, now()).unwrap());
    db.transition(&id, Next::Acquired, None, now()).unwrap();
    for next in [Next::Confirmed, Next::Expired, Next::AlreadyOwned, captcha] {
        assert!(db.transition(&id, next, None, now()).is_err());
    }
}

#[test]
fn missing_values_never_erase_known_ones() {
    let db = db_with(&epic());
    let bare = Offer {
        original_price: None,
        ends_at: None,
        ..epic()
    };
    db.record_discovered(&bare, now()).unwrap();
    let read = db.offer(&epic().id).unwrap().unwrap().offer;
    assert_eq!(read.original_price, epic().original_price);
    assert!(read.ends_at.is_some());
}

#[test]
fn a_mystery_game_never_leaves_detected() {
    let db = Db::open_in_memory().unwrap();
    let mystery = Offer {
        kind: OfferKind::Mystery,
        ..epic()
    };
    db.record_discovered(&mystery, now()).unwrap();
    assert!(db.record_confirmed(&mystery, now()).is_err());
    assert!(db.begin_attempt(&mystery.id, now()).is_err());
    let state = db.offer(&mystery.id).unwrap().unwrap().state;
    assert_eq!(state, OfferState::Detected);
}

// --- Guard ---

#[tokio::test]
async fn a_permit_is_only_given_after_the_click_is_recorded() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    assert!(!db.attempt(attempt).unwrap().clicked);
    let permit = authorize(&db, attempt, &offer, &free(), now(), All, true).await;
    assert!(permit.is_ok());
    assert!(db.attempt(attempt).unwrap().clicked);
    let again = authorize(&db, attempt, &offer, &free(), now(), All, true).await;
    assert_eq!(again.unwrap_err(), Refusal::AlreadyClicked);
}

#[tokio::test]
async fn every_refusal_leaves_no_click() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    let total = |raw: &str| FreeProof::Total {
        raw: Some(raw.into()),
    };
    let late = now() + TimeDelta::hours(25);
    for (proof, at, policy, allowed, expected) in [
        (free(), now(), Never, true, Refusal::DryRun),
        (free(), now(), All, false, Refusal::Cancelled),
        (
            total("4,99 €"),
            now(),
            All,
            true,
            Refusal::NotFree(FailureReason::TotalNotZero),
        ),
        (
            total("Gratuit"),
            now(),
            All,
            true,
            Refusal::NotFree(FailureReason::TotalUnreadable),
        ),
        (
            free(),
            late,
            All,
            true,
            Refusal::NotFree(FailureReason::Unavailable),
        ),
    ] {
        let got = authorize(&db, attempt, &offer, &proof, at, policy, allowed).await;
        assert_eq!(got.unwrap_err(), expected);
        assert!(!db.attempt(attempt).unwrap().clicked);
    }
}

#[tokio::test]
async fn a_trial_click_is_refused_by_the_base_after_any_other_cycle() {
    let trial = ClickPolicy::Only("epic:a");
    let offer = epic();
    let db = db_with(&offer);
    let first = db.begin_attempt(&offer.id, now()).unwrap();
    let permit = authorize(&db, first, &offer, &free(), now(), trial, true).await;
    assert!(permit.is_ok());
    let again = authorize(&db, first, &offer, &free(), now(), trial, true).await;
    assert_eq!(again.unwrap_err(), Refusal::AlreadyClicked);
    let unproven = Next::Action(ActionReason::CheckPossession);
    db.finish_attempt(first, "unproven", unproven, true, None, now())
        .unwrap();
    db.transition(&offer.id, Next::Expired, None, now())
        .unwrap();

    let back = Offer {
        ends_at: offer.ends_at.map(|e| e + TimeDelta::days(30)),
        ..offer
    };
    db.record_discovered(&back, now()).unwrap();
    db.record_confirmed(&back, now()).unwrap();
    let second = db.begin_attempt(&back.id, now()).unwrap();
    let refused = authorize(&db, second, &back, &free(), now(), trial, true).await;
    assert_eq!(refused.unwrap_err(), Refusal::DryRun);
    assert!(!db.attempt(second).unwrap().clicked);
    // Outside a trial, a new cycle is still entitled to its click.
    let open = authorize(&db, second, &back, &free(), now(), All, true).await;
    assert!(open.is_ok());
}

#[tokio::test]
async fn a_failed_write_means_no_permit() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    db.conn().pragma_update(None, "query_only", true).unwrap();
    let got = authorize(&db, attempt, &offer, &free(), now(), All, true).await;
    assert_eq!(got.unwrap_err(), Refusal::NotRecorded);
    db.conn().pragma_update(None, "query_only", false).unwrap();
    assert!(!db.attempt(attempt).unwrap().clicked);
}

#[tokio::test]
async fn a_closed_attempt_gives_no_permit() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    db.finish_attempt(attempt, "interrupted", Next::Confirmed, false, None, now())
        .unwrap();
    let got = authorize(&db, attempt, &offer, &free(), now(), All, true).await;
    assert_eq!(got.unwrap_err(), Refusal::NotRecorded);
}

#[tokio::test]
async fn recovery_data_is_kept_and_only_before_the_click() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    let data = RecoveryData {
        toggles: vec![Toggle {
            key: "marketing".into(),
            enabled: false,
        }],
    };
    db.save_recovery(attempt, &data).unwrap();
    assert_eq!(db.attempt(attempt).unwrap().recovery, data);
    db.commit_click(attempt, &free(), now()).unwrap();
    assert!(db.save_recovery(attempt, &data).is_err());
}

#[test]
fn a_clicked_cycle_never_reopens_an_attempt() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    assert!(db.begin_attempt(&offer.id, now()).is_err());
    db.commit_click(attempt, &free(), now()).unwrap();
    db.finish_attempt(attempt, "x", Next::Confirmed, false, None, now())
        .unwrap();
    assert!(db.begin_attempt(&offer.id, now()).is_err());
}

#[test]
fn a_clicked_offer_only_returns_with_a_new_period() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    db.commit_click(attempt, &free(), now()).unwrap();
    db.finish_attempt(attempt, "x", Next::Expired, false, None, now())
        .unwrap();
    let state = || db.offer(&offer.id).unwrap().unwrap();

    db.record_discovered(&offer, now()).unwrap();
    assert_eq!(state().state, OfferState::Expired);
    let undated = Offer {
        ends_at: None,
        ..offer.clone()
    };
    db.record_discovered(&undated, now()).unwrap();
    assert_eq!(state().state, OfferState::Expired);

    let returned = Offer {
        ends_at: offer.ends_at.map(|e| e + TimeDelta::days(30)),
        ..offer.clone()
    };
    db.record_discovered(&returned, now()).unwrap();
    assert_eq!(state().state, OfferState::Detected);
    assert!(!state().clicked);
    db.record_confirmed(&returned, now()).unwrap();
    assert!(db.begin_attempt(&offer.id, now()).is_ok());
}
