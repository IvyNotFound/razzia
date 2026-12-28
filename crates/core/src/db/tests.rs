use super::*;
use crate::{clock::Clock, guard::Guard};
use razzia_contracts::{
    policy::ClickPolicy::{self, Aucun, Tous},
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

/// Fichier supprimé à la fin du test.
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

// --- Ouverture ---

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
        assert_eq!(pragma("user_version"), "Integer(3)");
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
    let bytes = b"ceci n'est pas une base SQLite, mais un fichier precieux".repeat(40);
    fs::write(&file.0, &bytes).unwrap();
    assert!(Db::open(&file.0).is_err());
    assert_eq!(fs::read(&file.0).unwrap(), bytes);
}

#[test]
fn a_newer_or_foreign_base_is_refused_and_left_untouched() {
    for (name, sql, version) in [
        ("newer", "CREATE TABLE futur (x)", 4),
        ("foreign", "CREATE TABLE autre (x)", 0),
        ("negative", "CREATE TABLE autre (x)", -1),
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

/// Contenu d'une vraie base v1, écrit par razzia 0.1.4.
const V1: &str = include_str!("v1.sql");
/// `account`, refaite en v3, est comparée à part.
const V1_TABLES: [&str; 5] = ["offer", "offer_source", "attempt", "setting", "journal"];

fn filled_v1(file: &TempFile) {
    let c = Connection::open(&file.0).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.pragma_update(None, "foreign_keys", true).unwrap();
    c.execute_batch(SCHEMA_V1).unwrap();
    c.execute_batch(V1).unwrap();
    c.pragma_update(None, "user_version", 1).unwrap();
}

/// Version, schéma des tables v1 et toutes leurs lignes.
fn content(c: &Connection) -> (i64, Vec<String>) {
    let version = c
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    let mut lines = vec![];
    for table in V1_TABLES {
        let mut schema = c
            .prepare(
                "SELECT coalesce(sql, name) FROM sqlite_schema WHERE tbl_name = ?1 ORDER BY name",
            )
            .unwrap();
        let schema = schema
            .query_map([table], |r| r.get::<_, String>(0))
            .unwrap();
        lines.extend(schema.map(|l| l.unwrap()));
        let mut rows = c.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = rows.column_count();
        let rows = rows.query_map([], |r| {
            let row: rusqlite::Result<Vec<rusqlite::types::Value>> =
                (0..columns).map(|i| r.get(i)).collect();
            Ok(format!("{table} {:?}", row?))
        });
        lines.extend(rows.unwrap().map(|l| l.unwrap()));
    }
    (version, lines)
}

/// Lignes de `account`, dont une colonne a changé de nom.
fn accounts(c: &Connection) -> Vec<Vec<Option<String>>> {
    let mut rows = c.prepare("SELECT * FROM account").unwrap();
    let rows = rows.query_map([], |r| (0..4).map(|i| r.get(i)).collect());
    rows.unwrap().map(|r| r.unwrap()).collect()
}

/// La même base passée en v2 par razzia 0.1.5, avec des fiches en cache.
fn filled_v2(file: &TempFile) -> Vec<Option<GameDetails>> {
    filled_v1(file);
    let db = Db::prepare(Connection::open(&file.0).unwrap(), &MIGRATIONS[..2]).unwrap();
    let id = OfferId("epic:acquis".into());
    let full = razzia_fakes::details::full(&id, "Jeu acquis", "fr");
    db.save_details(&id, "fr", Some(&full), now()).unwrap();
    db.save_details(&id, "de", None, now()).unwrap();
    vec![Some(full), None]
}

fn details(db: &Db) -> Vec<Option<GameDetails>> {
    let id = OfferId("epic:acquis".into());
    let read = |language| db.details(&id, language).unwrap().unwrap().details;
    ["fr", "de"].map(read).into()
}

fn has_table(c: &Connection, name: &str) -> bool {
    let sql = "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = ?1)";
    c.query_row(sql, [name], |r| r.get(0)).unwrap()
}

#[test]
fn filled_v1_and_v2_bases_keep_every_row() {
    for version in [1, 2] {
        let file = TempFile::new(&format!("v{version}"));
        let cached = match version {
            1 => {
                filled_v1(&file);
                None
            }
            _ => Some(filled_v2(&file)),
        };
        let c = Connection::open(&file.0).unwrap();
        let (before, owners) = (content(&c), accounts(&c));
        drop(c);
        assert_eq!(before.0, version);
        assert!(before.1.len() > 65, "la base d'essai doit être remplie");
        assert_eq!(owners.len(), 3);
        // Deux ouvertures : la migration ne passe qu'une fois.
        for _ in 0..2 {
            let db = Db::open(&file.0).unwrap();
            assert_eq!(content(&db.conn()), (3, before.1.clone()));
            assert_eq!(accounts(&db.conn()), owners);
            assert!(!has_table(&db.conn(), "account_v3"));
            if let Some(cached) = &cached {
                assert_eq!(&details(&db), cached);
            }

            let gog = db.account(StoreId::Gog).unwrap().unwrap();
            assert_eq!(gog.0, AccountState::Expired);
            let settings = db.settings().unwrap();
            assert_eq!(settings.language.as_deref(), Some("fr"));
            assert!(!settings.humble_enabled && settings.humble_consent_at.is_none());
            assert!(db.paused().unwrap());
            assert_eq!(db.offers().unwrap().len(), 8);
            assert_eq!(db.history().unwrap().len(), 1);
            let open = db.open_attempt().unwrap().unwrap();
            assert!(open.clicked, "un clic d'avant la migration reste protégé");
            assert!(db.begin_attempt(&open.offer_id, now()).is_err());

            db.set_account(SiteId::Humble, AccountState::Connected, now())
                .unwrap();
            db.conn()
                .execute("DELETE FROM account WHERE site = 'humble'", [])
                .unwrap();
        }
    }
}

#[test]
fn a_failed_migration_leaves_the_old_base_intact() {
    for version in [1, 2] {
        let file = TempFile::new(&format!("v{version}-failed"));
        if version == 1 {
            filled_v1(&file);
        } else {
            filled_v2(&file);
        }
        let read = |c: &Connection| (content(c), accounts(c), has_table(c, "game_details"));
        let before = read(&Connection::open(&file.0).unwrap());
        // La dernière étape casse après que les autres ont réussi.
        let broken = [
            MIGRATIONS,
            &["CREATE TABLE plus (x); DELETE FROM journal; UPDATE absente SET x = 1;"],
        ]
        .concat();
        let failed = Db::prepare(Connection::open(&file.0).unwrap(), &broken);
        assert!(matches!(failed, Err(DbError::Sqlite(_))));
        let c = Connection::open(&file.0).unwrap();
        assert_eq!(read(&c), before);
        assert!(!has_table(&c, "humble_item"));
        drop(c);
        // La version corrigée la reprend.
        assert_eq!(content(&Db::open(&file.0).unwrap().conn()).0, 3);
    }
}

#[test]
fn unreadable_details_are_asked_again() {
    let db = db_with(&epic());
    let id = epic().id;
    db.save_details(&id, "fr", None, now()).unwrap();
    assert!(db.details(&id, "fr").unwrap().is_some());
    let sql = "UPDATE game_details SET details_json = '{\"titre\": 1}'";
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

// --- Garde ---

#[tokio::test]
async fn a_permit_is_only_given_after_the_click_is_recorded() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    assert!(!db.attempt(attempt).unwrap().clicked);
    let permit = authorize(&db, attempt, &offer, &free(), now(), Tous, true).await;
    assert!(permit.is_ok());
    assert!(db.attempt(attempt).unwrap().clicked);
    let again = authorize(&db, attempt, &offer, &free(), now(), Tous, true).await;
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
        (free(), now(), Aucun, true, Refusal::DryRun),
        (free(), now(), Tous, false, Refusal::Cancelled),
        (
            total("4,99 €"),
            now(),
            Tous,
            true,
            Refusal::NotFree(FailureReason::TotalNotZero),
        ),
        (
            total("Gratuit"),
            now(),
            Tous,
            true,
            Refusal::NotFree(FailureReason::TotalUnreadable),
        ),
        (
            free(),
            late,
            Tous,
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
    let trial = ClickPolicy::Seulement("epic:a");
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
    // Hors essai, un nouveau cycle garde droit à son clic.
    let open = authorize(&db, second, &back, &free(), now(), Tous, true).await;
    assert!(open.is_ok());
}

#[tokio::test]
async fn a_failed_write_means_no_permit() {
    let offer = epic();
    let db = db_with(&offer);
    let attempt = db.begin_attempt(&offer.id, now()).unwrap();
    db.conn().pragma_update(None, "query_only", true).unwrap();
    let got = authorize(&db, attempt, &offer, &free(), now(), Tous, true).await;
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
    let got = authorize(&db, attempt, &offer, &free(), now(), Tous, true).await;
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
