//! SQLite database. Every write is a transaction, every transition goes through
//! [`OfferState::can_become`], except undoing a declaration.

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use razzia_contracts::{
    SCHEMA_V1,
    api::{AccountState, GameDetails, HistoryItem, Settings},
    money::Money,
    offer::*,
    proof::FreeProof,
    store::RecoveryData,
};
use rusqlite::{
    Connection, OptionalExtension, Row, Transaction, TransactionBehavior, named_params, params,
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, MutexGuard},
    time::Duration,
};

/// The database version is the number of applied migrations. A shipped migration never changes.
const MIGRATIONS: &[&str] = &[
    SCHEMA_V1,
    include_str!("../../contracts/schema/002_game_details.sql"),
    include_str!("../../contracts/schema/003_dlc.sql"),
    include_str!("../../contracts/schema/004_declared.sql"),
    include_str!("../../contracts/schema/005_dismissed.sql"),
];
const JOURNAL_DAYS: i64 = 90;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("unreadable value: {0}")]
    Value(#[from] serde_json::Error),
    #[error("database created by a newer version (schema {0})")]
    Newer(i64),
    #[error("file damaged or foreign to razzia")]
    Unreadable,
    #[error("forbidden transition: {from:?} to {to:?}")]
    Transition { from: OfferState, to: OfferState },
    #[error("expected row missing")]
    Missing,
}

type Result<T, E = DbError> = std::result::Result<T, E>;

pub struct Db {
    conn: Mutex<Connection>,
    account: AccountId,
}

/// Where to take an offer. The reason travels with the state, as the schema requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    Confirmed,
    AlreadyOwned,
    Acquired,
    Expired,
    Action(ActionReason),
    Failed(FailureReason),
}

impl Next {
    fn state(self) -> OfferState {
        match self {
            Next::Confirmed => OfferState::Confirmed,
            Next::AlreadyOwned => OfferState::AlreadyOwned,
            Next::Acquired => OfferState::Acquired,
            Next::Expired => OfferState::Expired,
            Next::Action(_) => OfferState::ActionRequired,
            Next::Failed(_) => OfferState::Failed,
        }
    }

    fn reason(self) -> Result<Option<String>> {
        match self {
            Next::Action(r) => text(r).map(Some),
            Next::Failed(r) => text(r).map(Some),
            _ => Ok(None),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct StoredOffer {
    pub offer: Offer,
    pub state: OfferState,
    pub action: Option<ActionReason>,
    pub failure: Option<FailureReason>,
    pub detected_at: DateTime<Utc>,
    /// The user says they added it.
    pub declared: bool,
    /// Dismissed by the user: neither shown, nor announced, nor attempted.
    pub dismissed: bool,
    /// A final click is recorded for the current cycle: never click again.
    pub clicked: bool,
    /// Clicked and closed attempt whose `settle` did not succeed.
    pub unsettled: Option<i64>,
}

#[derive(Debug)]
pub(crate) struct Attempt {
    pub id: i64,
    pub offer_id: OfferId,
    pub clicked: bool,
    pub recovery: RecoveryData,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Sheet {
    Known {
        /// Empty if the store gives no known genre.
        genres: Vec<Genre>,
        /// Stored before trailers existed: to be read again once.
        outdated: bool,
    },
    Absent(DateTime<Utc>),
}

#[derive(Debug)]
pub(crate) struct CachedDetails {
    /// `None`: the store has nothing on this game.
    pub details: Option<GameDetails>,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ClickCommit {
    Committed,
    AlreadyClicked,
}

/// Journal codes that `core` reads back. The others are only for the user.
pub(crate) mod code {
    pub const FAILED: &str = "offer_failed";
    pub const RETRIES_RESET: &str = "retries_reset";
    pub const SETTLE_FAILED: &str = "settle_failed";
    pub const MISSING: &str = "offer_missing";
    pub const TOLD_AVAILABLE: &str = "notified_available";
    pub const TOLD_ACQUIRED: &str = "notified_acquired";
}

const OFFER_COLUMNS: &str = "o.offer_id, o.store, o.kind, o.title, o.product_ref, o.claim_ref,
    o.page_url, o.cover_url, o.price_minor, o.price_currency, o.starts_at, o.ends_at, o.state,
    o.reason, o.detected_at, o.declared_at IS NOT NULL AS declared,
    o.dismissed_at IS NOT NULL AS dismissed, o.base_ref, o.base_title, o.base_free,
    EXISTS (SELECT 1 FROM attempt a WHERE a.account_id = o.account_id AND a.offer_id = o.offer_id
            AND a.cycle = o.cycle AND a.click_committed_at IS NOT NULL) AS clicked,
    (SELECT a.attempt_id FROM attempt a WHERE a.account_id = o.account_id
            AND a.offer_id = o.offer_id AND a.cycle = o.cycle AND a.click_committed_at IS NOT NULL
            AND a.finished_at IS NOT NULL AND a.settled_at IS NULL) AS unsettled,
    (SELECT group_concat(s.source) FROM offer_source s WHERE s.account_id = o.account_id
            AND s.offer_id = o.offer_id) AS sources";

impl Db {
    /// Creates the database if the file is missing or empty, and updates an older one. An
    /// unreadable, foreign or newer file is refused without being changed.
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(Connection::open(path)?, MIGRATIONS)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?, MIGRATIONS)
    }

    fn prepare(mut conn: Connection, migrations: &[&str]) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(2))?;
        // A second process cannot open the database: no duplicate claims.
        conn.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        // In WAL, only FULL guarantees that a recorded click survives a power cut.
        conn.pragma_update(None, "synchronous", "FULL")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let latest = migrations.len() as i64;
        match version {
            0 => {
                let tables: i64 =
                    conn.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
                if tables != 0 {
                    return Err(DbError::Unreadable);
                }
            }
            _ if (1..=latest).contains(&version) => {
                let check: String =
                    conn.pragma_query_value(None, "integrity_check", |r| r.get(0))?;
                if check != "ok" {
                    return Err(DbError::Unreadable);
                }
            }
            newer => return Err(DbError::Newer(newer)),
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        if version < latest {
            // All or nothing, version number included: a failure or a cut gives the previous
            // database back. Rebuilding a table requires turning foreign keys off, which a
            // transaction forbids.
            conn.pragma_update(None, "foreign_keys", false)?;
            let tx = conn.transaction_with_behavior(TransactionBehavior::Exclusive)?;
            for migration in &migrations[version as usize..] {
                tx.execute_batch(migration)?;
            }
            if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
                return Err(DbError::Unreadable);
            }
            tx.pragma_update(None, "user_version", latest)?;
            tx.commit()?;
        }
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(Self {
            conn: Mutex::new(conn),
            account: AccountId::default(),
        })
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        // A panic during a transaction rolls it back: the connection stays sound.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    // --- Settings and accounts ---

    pub(crate) fn settings(&self) -> Result<Settings> {
        match self.setting("settings")? {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => Ok(Settings::default()),
        }
    }

    pub(crate) fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.put_setting("settings", &serde_json::to_string(settings)?)
    }

    pub(crate) fn paused(&self) -> Result<bool> {
        Ok(self.setting("paused")?.as_deref() == Some("true"))
    }

    pub(crate) fn set_paused(&self, paused: bool) -> Result<()> {
        self.put_setting("paused", if paused { "true" } else { "false" })
    }

    /// Start of the last full check, if it succeeded and nothing has requested another one since.
    pub(crate) fn last_full(&self) -> Result<Option<DateTime<Utc>>> {
        let at = self.setting("last_full_at")?.filter(|at| !at.is_empty());
        at.map(parse_date).transpose()
    }

    pub(crate) fn set_last_full(&self, at: Option<DateTime<Utc>>) -> Result<()> {
        self.put_setting("last_full_at", &at.map(date).unwrap_or_default())
    }

    /// Version of razzia already announced to the user.
    pub(crate) fn update_told(&self) -> Result<Option<String>> {
        self.setting("update_told")
    }

    pub(crate) fn set_update_told(&self, version: &str) -> Result<()> {
        self.put_setting("update_told", version)
    }

    /// Version of razzia that it already tried to install by itself. Emptied once installed.
    pub(crate) fn update_tried(&self) -> Result<Option<String>> {
        self.setting("update_tried")
    }

    pub(crate) fn set_update_tried(&self, version: &str) -> Result<()> {
        self.put_setting("update_tried", version)
    }

    /// Flushes the WAL into the database before the program is replaced.
    pub(crate) fn flush(&self) -> Result<()> {
        self.conn()
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    pub(crate) fn last_check_at(&self) -> Result<Option<DateTime<Utc>>> {
        self.setting("last_check_at")?.map(parse_date).transpose()
    }

    pub(crate) fn set_last_check_at(&self, at: DateTime<Utc>) -> Result<()> {
        self.put_setting("last_check_at", &date(at))
    }

    fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    fn put_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// `None` until the store has been queried once.
    pub(crate) fn account(
        &self,
        store: StoreId,
    ) -> Result<Option<(AccountState, Option<DateTime<Utc>>)>> {
        let row: Option<(String, Option<String>)> = self
            .conn()
            .query_row(
                "SELECT state, checked_at FROM account WHERE account_id = ?1 AND store = ?2",
                [&self.account.0, store.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(state, at)| Ok((parse(state)?, at.map(parse_date).transpose()?)))
            .transpose()
    }

    pub(crate) fn set_account(
        &self,
        store: StoreId,
        state: AccountState,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO account (account_id, store, state, checked_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (account_id, store)
             DO UPDATE SET state = excluded.state, checked_at = excluded.checked_at",
            params![self.account.0, store.as_str(), text(state)?, date(now)],
        )?;
        Ok(())
    }

    // --- Offers ---

    pub(crate) fn offers(&self) -> Result<Vec<StoredOffer>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {OFFER_COLUMNS} FROM offer o WHERE o.account_id = ?1 ORDER BY o.offer_id"
        ))?;
        let mut rows = stmt.query([&self.account.0])?;
        let mut out = vec![];
        while let Some(row) = rows.next()? {
            out.push(read_offer(row)?);
        }
        Ok(out)
    }

    pub(crate) fn offer(&self, id: &OfferId) -> Result<Option<StoredOffer>> {
        self.find_offer(&self.conn(), id)
    }

    fn find_offer(&self, conn: &Connection, id: &OfferId) -> Result<Option<StoredOffer>> {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {OFFER_COLUMNS} FROM offer o WHERE o.account_id = ?1 AND o.offer_id = ?2"
        ))?;
        let mut rows = stmt.query([&self.account.0, &id.0])?;
        rows.next()?.map(read_offer).transpose()
    }

    /// Records an offer seen by the search. An expired offer that comes back opens a cycle.
    pub(crate) fn record_discovered(&self, offer: &Offer, now: DateTime<Utc>) -> Result<()> {
        if offer.ends_at.is_some_and(|e| e <= now) {
            return Ok(());
        }
        self.write(|tx| {
            let mut old = self.find_offer(tx, &offer.id)?;
            // Dismissed, ended without razzia seeing it, then offered again: another period.
            if let Some(known) = &mut old
                && known.dismissed
                && known.offer.ends_at.is_some_and(|end| end <= now)
                && known.state.can_become(OfferState::Expired)
            {
                self.change(tx, &offer.id, Next::Expired, None, now)?;
                known.state = OfferState::Expired;
            }
            match &old {
                None => {
                    let mut stmt = tx.prepare_cached(
                        "INSERT INTO offer (account_id, offer_id, store, kind, title, product_ref,
                           page_url, state, detected_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'detected', ?8, ?8)",
                    )?;
                    stmt.execute(params![
                        self.account.0,
                        offer.id.0,
                        offer.store.as_str(),
                        text(offer.kind)?,
                        offer.title,
                        offer.product_ref,
                        offer.page_url,
                        date(now)
                    ])?;
                    self.log(tx, now, "info", "offer_detected", Some(&offer.id), None)?;
                    self.update_fields(tx, offer, now)?;
                }
                Some(old) if old.state == OfferState::Expired => {
                    // After a click, only a new period may reopen a cycle: a wrong clock or an
                    // unstable source must not allow a second click.
                    let same_period = offer.ends_at.is_none_or(|new| {
                        old.offer.ends_at.is_some_and(|old| date(old) == date(new))
                    });
                    if old.clicked && same_period {
                        return Ok(());
                    }
                    // Without a date, having disappeared is enough: it is a new offer.
                    if old.dismissed && same_period && offer.ends_at.is_some() {
                        return Ok(());
                    }
                    tx.execute(
                        "UPDATE offer SET cycle = cycle + 1, state = 'detected', detected_at = ?3,
                           claim_ref = NULL, price_minor = NULL, price_currency = NULL,
                           starts_at = NULL, ends_at = NULL, dismissed_at = NULL
                         WHERE account_id = ?1 AND offer_id = ?2 AND state = 'expired'",
                        params![self.account.0, offer.id.0, date(now)],
                    )?;
                    self.log(tx, now, "info", "offer_returned", Some(&offer.id), None)?;
                    self.update_fields(tx, offer, now)?;
                }
                Some(_) => self.update_fields(tx, offer, now)?,
            }
            tx.execute(
                "DELETE FROM journal WHERE code = ?1 AND offer_id = ?2",
                [code::MISSING, &offer.id.0],
            )?;
            let mut stmt = tx.prepare_cached(
                "INSERT INTO offer_source (account_id, offer_id, source, seen_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (account_id, offer_id, source) DO UPDATE SET seen_at = excluded.seen_at",
            )?;
            for source in &offer.sources {
                stmt.execute(params![self.account.0, offer.id.0, text(*source)?, date(now)])?;
            }
            Ok(())
        })
    }

    /// Completes an offer confirmed by the store and takes it to `confirmed`.
    pub(crate) fn record_confirmed(&self, offer: &Offer, now: DateTime<Utc>) -> Result<()> {
        self.write(|tx| {
            self.update_fields(tx, offer, now)?;
            self.change(tx, &offer.id, Next::Confirmed, None, now)?;
            Ok(())
        })
    }

    /// A missing value never replaces a known one. The history keeps its price.
    fn update_fields(&self, tx: &Transaction, o: &Offer, now: DateTime<Utc>) -> Result<()> {
        let mut stmt = tx.prepare_cached(
            "UPDATE offer SET
               -- A DLC stays one: when in doubt, the strictest rule.
               kind = CASE WHEN kind = 'dlc' THEN kind
                           WHEN state IN ('detected', 'expired') THEN :kind
                           WHEN :kind = 'dlc' AND state <> 'claiming' THEN :kind ELSE kind END,
               title = :title, page_url = :page_url,
               claim_ref = coalesce(:claim_ref, claim_ref),
               cover_url = coalesce(:cover_url, cover_url),
               price_currency = CASE WHEN :minor IS NULL OR ((state = 'acquired' OR declared_at IS NOT NULL) AND price_minor IS NOT NULL)
                                     THEN price_currency ELSE :currency END,
               price_minor = CASE WHEN :minor IS NULL OR ((state = 'acquired' OR declared_at IS NOT NULL) AND price_minor IS NOT NULL)
                                  THEN price_minor ELSE :minor END,
               starts_at = coalesce(:starts_at, starts_at),
               ends_at = coalesce(:ends_at, ends_at),
               base_ref = coalesce(:base_ref, base_ref),
               base_title = coalesce(:base_title, base_title),
               base_free = CASE WHEN :base_ref IS NULL THEN base_free ELSE :base_free END,
               updated_at = :now
             WHERE account_id = :account AND offer_id = :id",
        )?;
        let base = o.base_game.as_ref().filter(|_| o.kind == OfferKind::Dlc);
        let changed = stmt.execute(named_params! {
            ":kind": text(o.kind)?,
            ":title": o.title,
            ":page_url": o.page_url,
            ":claim_ref": o.claim_ref,
            ":cover_url": o.cover_url,
            ":minor": o.original_price.as_ref().map(|p| p.minor),
            ":currency": o.original_price.as_ref().map(|p| &p.currency),
            ":starts_at": o.starts_at.map(date),
            ":ends_at": o.ends_at.map(date),
            ":base_ref": base.map(|b| &b.product_ref),
            ":base_title": base.map(|b| &b.title),
            ":base_free": base.and_then(|b| b.is_free),
            ":now": date(now),
            ":account": self.account.0,
            ":id": o.id.0,
        })?;
        if changed == 1 {
            Ok(())
        } else {
            Err(DbError::Missing)
        }
    }

    /// True if the state or the reason changed.
    pub(crate) fn transition(
        &self,
        id: &OfferId,
        next: Next,
        detail: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        self.write(|tx| self.change(tx, id, next, detail, now))
    }

    /// "I added it". Keeps the previous state to be able to restore it.
    pub(crate) fn declare(&self, id: &OfferId, now: DateTime<Utc>) -> Result<()> {
        self.write(|tx| {
            let (from, reason) = self.state(tx, id)?;
            self.change(tx, id, Next::AlreadyOwned, Some("declared"), now)?;
            tx.execute(
                "UPDATE offer SET declared_at = ?3, declared_from = ?4, declared_reason = ?5
                 WHERE account_id = ?1 AND offer_id = ?2",
                params![self.account.0, id.0, date(now), text(from)?, reason],
            )?;
            Ok(())
        })
    }

    /// Undoes a declaration, the only possible way back from `already_owned`: nothing had been
    /// verified. False if the offer is not declared or has ended. A click already recorded still
    /// is, so the offer is never clicked again.
    pub(crate) fn undeclare(&self, id: &OfferId, now: DateTime<Utc>) -> Result<bool> {
        self.write(|tx| {
            let undone = tx.execute(
                "UPDATE offer SET state = coalesce(declared_from, 'confirmed'),
                   reason = declared_reason, updated_at = ?3,
                   declared_at = NULL, declared_from = NULL, declared_reason = NULL
                 WHERE account_id = ?1 AND offer_id = ?2 AND state = 'already_owned'
                   AND declared_at IS NOT NULL AND (ends_at IS NULL OR ends_at > ?3)",
                params![self.account.0, id.0, date(now)],
            )?;
            if undone == 0 {
                return Ok(false);
            }
            self.log(tx, now, "info", "offer_undeclared", Some(id), None)?;
            // The user knows about it: do not announce it, even if that was not done yet.
            self.log(tx, now, "info", code::TOLD_AVAILABLE, Some(id), None)?;
            Ok(true)
        })
    }

    /// "Don't show again". Nothing else changes.
    pub(crate) fn dismiss(&self, id: &OfferId, now: DateTime<Utc>) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "UPDATE offer SET dismissed_at = coalesce(dismissed_at, ?3)
                 WHERE account_id = ?1 AND offer_id = ?2",
                params![self.account.0, id.0, date(now)],
            )?;
            self.log(tx, now, "info", "offer_dismissed", Some(id), None)?;
            // Once restored, it must not be announced, even if it had not been yet.
            self.log(tx, now, "info", code::TOLD_AVAILABLE, Some(id), None)
        })
    }

    /// False if the offer is not dismissed or has ended.
    pub(crate) fn restore(&self, id: &OfferId, now: DateTime<Utc>) -> Result<bool> {
        self.write(|tx| {
            let restored = tx.execute(
                "UPDATE offer SET dismissed_at = NULL
                 WHERE account_id = ?1 AND offer_id = ?2 AND dismissed_at IS NOT NULL
                   AND state <> 'expired'",
                [&self.account.0, &id.0],
            )?;
            if restored == 1 {
                self.log(tx, now, "info", "offer_restored", Some(id), None)?;
            }
            Ok(restored == 1)
        })
    }

    /// The user finished by themselves on the page: going through `action_required` is the only way
    /// to `acquired` without an attempt.
    pub(crate) fn acquired_by_user(&self, id: &OfferId, now: DateTime<Utc>) -> Result<()> {
        self.write(|tx| {
            if self.state(tx, id)?.0 != OfferState::ActionRequired {
                let pending = Next::Action(ActionReason::CheckPossession);
                self.change(tx, id, pending, None, now)?;
            }
            self.change(tx, id, Next::Acquired, Some("user"), now)?;
            Ok(())
        })
    }

    fn state(&self, tx: &Transaction, id: &OfferId) -> Result<(OfferState, Option<String>)> {
        let row: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT state, reason FROM offer WHERE account_id = ?1 AND offer_id = ?2",
                [&self.account.0, &id.0],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (state, reason) = row.ok_or(DbError::Missing)?;
        Ok((parse(state)?, reason))
    }

    /// The only write to `offer.state` outside discovery and the start of an attempt.
    fn change(
        &self,
        tx: &Transaction,
        id: &OfferId,
        next: Next,
        detail: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let (from, old_reason) = self.state(tx, id)?;
        let (to, reason) = (next.state(), next.reason()?);
        let same = from == to && old_reason == reason;
        // A repeated failure counts: this is what bounds the retries.
        if same && to != OfferState::Failed {
            return Ok(false);
        }
        if from != to && !from.can_become(to) {
            return Err(DbError::Transition { from, to });
        }
        tx.execute(
            "UPDATE offer SET state = ?3, reason = ?4, updated_at = ?5,
               acquired_at = CASE WHEN ?3 = 'acquired' THEN ?5 END,
               dismissed_at = CASE WHEN ?3 NOT IN ('acquired', 'already_owned')
                                   THEN dismissed_at END
             WHERE account_id = ?1 AND offer_id = ?2",
            params![self.account.0, id.0, text(to)?, reason, date(now)],
        )?;
        let level = match to {
            OfferState::Failed | OfferState::ActionRequired => "warn",
            _ => "info",
        };
        let detail = match (&reason, detail) {
            (Some(r), Some(d)) => Some(format!("{r} : {d}")),
            (Some(r), None) => Some(r.clone()),
            (None, d) => d.map(str::to_owned),
        };
        let code = format!("offer_{}", text(to)?);
        self.log(tx, now, level, &code, Some(id), detail.as_deref())?;
        Ok(!same)
    }

    // --- Attempts ---

    /// Opens an attempt and takes the offer to `claiming`, or does nothing. The database refuses a
    /// second open attempt.
    pub(crate) fn begin_attempt(&self, id: &OfferId, now: DateTime<Utc>) -> Result<i64> {
        self.write(|tx| {
            let (from, _) = self.state(tx, id)?;
            let to = OfferState::Claiming;
            if !from.can_become(to) {
                return Err(DbError::Transition { from, to });
            }
            let inserted = tx.execute(
                "INSERT INTO attempt (account_id, offer_id, cycle, started_at)
                 SELECT o.account_id, o.offer_id, o.cycle, ?3 FROM offer o
                 WHERE o.account_id = ?1 AND o.offer_id = ?2 AND o.kind <> 'mystery'
                   AND o.dismissed_at IS NULL
                   AND NOT EXISTS (SELECT 1 FROM attempt a WHERE a.account_id = o.account_id
                     AND a.offer_id = o.offer_id AND a.cycle = o.cycle
                     AND a.click_committed_at IS NOT NULL)",
                params![self.account.0, id.0, date(now)],
            )?;
            if inserted != 1 {
                return Err(DbError::Transition { from, to });
            }
            let attempt = tx.last_insert_rowid();
            tx.execute(
                "UPDATE offer SET state = 'claiming', reason = NULL, updated_at = ?3
                 WHERE account_id = ?1 AND offer_id = ?2",
                params![self.account.0, id.0, date(now)],
            )?;
            self.log(tx, now, "info", "attempt_started", Some(id), None)?;
            Ok(attempt)
        })
    }

    /// Writes the proof and the time of the click. Nothing allows a click before `Committed` is
    /// returned, hence before the transaction is committed.
    pub(crate) fn commit_click(
        &self,
        attempt: i64,
        proof: &FreeProof,
        now: DateTime<Utc>,
    ) -> Result<ClickCommit> {
        let proof = serde_json::to_string(proof)?;
        self.write(|tx| {
            let already: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM attempt a JOIN attempt b
                   ON a.account_id = b.account_id AND a.offer_id = b.offer_id AND a.cycle = b.cycle
                 WHERE b.attempt_id = ?1 AND a.click_committed_at IS NOT NULL)",
                [attempt],
                |r| r.get(0),
            )?;
            if already {
                return Ok(ClickCommit::AlreadyClicked);
            }
            let updated = tx.execute(
                "UPDATE attempt SET proof_json = ?2, click_committed_at = ?3
                 WHERE attempt_id = ?1 AND finished_at IS NULL AND click_committed_at IS NULL
                   AND EXISTS (SELECT 1 FROM offer o WHERE o.account_id = attempt.account_id
                     AND o.offer_id = attempt.offer_id AND o.cycle = attempt.cycle
                     AND o.state = 'claiming' AND o.kind <> 'mystery')",
                params![attempt, proof, date(now)],
            )?;
            if updated != 1 {
                return Err(DbError::Missing);
            }
            let id = self.attempt_offer(tx, attempt)?;
            self.log(tx, now, "info", "click_committed", Some(&id), None)?;
            Ok(ClickCommit::Committed)
        })
    }

    /// Was the offer clicked during another attempt, whatever the cycle?
    pub(crate) fn clicked_before(&self, attempt: i64) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM attempt a JOIN attempt b ON a.offer_id = b.offer_id
             WHERE b.attempt_id = ?1 AND a.attempt_id <> ?1 AND a.click_committed_at IS NOT NULL)",
            [attempt],
            |r| r.get(0),
        )?)
    }

    /// Simulation: keeps the proof that was read, without a click.
    pub(crate) fn save_proof(&self, attempt: i64, proof: &FreeProof) -> Result<()> {
        self.update_open(attempt, "proof_json", &serde_json::to_string(proof)?)
    }

    pub(crate) fn save_recovery(&self, attempt: i64, data: &RecoveryData) -> Result<()> {
        self.update_open(attempt, "recovery_json", &serde_json::to_string(data)?)
    }

    fn update_open(&self, attempt: i64, column: &'static str, json: &str) -> Result<()> {
        let updated = self.conn().execute(
            &format!(
                "UPDATE attempt SET {column} = ?2
                 WHERE attempt_id = ?1 AND finished_at IS NULL AND click_committed_at IS NULL"
            ),
            params![attempt, json],
        )?;
        if updated == 1 {
            Ok(())
        } else {
            Err(DbError::Missing)
        }
    }

    fn attempt_offer(&self, tx: &Transaction, attempt: i64) -> Result<OfferId> {
        Ok(OfferId(tx.query_row(
            "SELECT offer_id FROM attempt WHERE attempt_id = ?1",
            [attempt],
            |r| r.get(0),
        )?))
    }

    pub(crate) fn attempt(&self, id: i64) -> Result<Attempt> {
        self.find_attempt("attempt_id = ?1", id)?
            .ok_or(DbError::Missing)
    }

    /// There is one at most.
    pub(crate) fn open_attempt(&self) -> Result<Option<Attempt>> {
        self.find_attempt("finished_at IS NULL AND ?1 = 0", 0)
    }

    fn find_attempt(&self, filter: &'static str, value: i64) -> Result<Option<Attempt>> {
        let row: Option<(i64, String, bool, Option<String>)> = self
            .conn()
            .query_row(
                &format!(
                    "SELECT attempt_id, offer_id, click_committed_at IS NOT NULL, recovery_json
                     FROM attempt WHERE {filter}"
                ),
                [value],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        row.map(|(id, offer_id, clicked, recovery)| {
            Ok(Attempt {
                id,
                offer_id: OfferId(offer_id),
                clicked,
                recovery: match recovery {
                    Some(json) => serde_json::from_str(&json)?,
                    None => RecoveryData::default(),
                },
            })
        })
        .transpose()
    }

    /// Closes the attempt and takes the offer to `next` in the same transaction.
    pub(crate) fn finish_attempt(
        &self,
        attempt: i64,
        outcome: &str,
        next: Next,
        settled: bool,
        detail: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.write(|tx| {
            let updated = tx.execute(
                "UPDATE attempt SET finished_at = ?2, outcome = ?3,
                   settled_at = CASE WHEN ?4 THEN ?2 END
                 WHERE attempt_id = ?1 AND finished_at IS NULL",
                params![attempt, date(now), outcome, settled],
            )?;
            if updated != 1 {
                return Err(DbError::Missing);
            }
            let id = self.attempt_offer(tx, attempt)?;
            self.log(
                tx,
                now,
                "info",
                "attempt_finished",
                Some(&id),
                Some(outcome),
            )?;
            self.change(tx, &id, next, detail, now)?;
            Ok(())
        })
    }

    pub(crate) fn set_settled(&self, attempt: i64, now: DateTime<Utc>) -> Result<()> {
        self.conn().execute(
            "UPDATE attempt SET settled_at = ?2 WHERE attempt_id = ?1 AND finished_at IS NOT NULL",
            params![attempt, date(now)],
        )?;
        Ok(())
    }

    // --- Journal ---

    fn log(
        &self,
        conn: &Connection,
        now: DateTime<Utc>,
        level: &str,
        code: &str,
        offer: Option<&OfferId>,
        detail: Option<&str>,
    ) -> Result<()> {
        // The identifier starts with the store: `<store>:<product_ref>`.
        let store = offer.and_then(|o| o.0.split_once(':')).map(|(s, _)| s);
        conn.prepare_cached(
            "INSERT INTO journal (at, level, code, store, offer_id, detail)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?
        .execute(params![
            date(now),
            level,
            code,
            store,
            offer.map(|o| &o.0),
            detail
        ])?;
        Ok(())
    }

    pub(crate) fn warn(
        &self,
        code: &str,
        offer: Option<&OfferId>,
        detail: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.log(&self.conn(), now, "warn", code, offer, Some(detail))
    }

    pub(crate) fn info(&self, code: &str, detail: &str, now: DateTime<Utc>) -> Result<()> {
        self.log(&self.conn(), now, "info", code, None, Some(detail))
    }

    /// Number of `code` entries for this offer since the start of the current cycle.
    pub(crate) fn count(&self, code: &str, offer: &StoredOffer) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM journal WHERE code = ?1 AND offer_id = ?2 AND at >= ?3",
            params![code, offer.offer.id.0, date(offer.detected_at)],
            |r| r.get(0),
        )?)
    }

    /// Failures of the current cycle, since the last reset.
    pub(crate) fn failures(&self, offer: &StoredOffer) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM journal WHERE code = ?1 AND offer_id = ?2 AND at >= ?3
               AND id > (SELECT coalesce(max(id), 0) FROM journal WHERE code = ?4 AND offer_id = ?2)",
            params![
                code::FAILED,
                offer.offer.id.0,
                date(offer.detected_at),
                code::RETRIES_RESET
            ],
            |r| r.get(0),
        )?)
    }

    /// Records the running version. If it changed, failed offers get their retries back: the
    /// failure may have come from razzia. Never an offer already clicked, even in a past cycle.
    /// True if at least one offer is to be retried.
    pub(crate) fn started(&self, version: &str, now: DateTime<Utc>) -> Result<bool> {
        if self.setting("version")?.as_deref() == Some(version) {
            return Ok(false);
        }
        self.write(|tx| {
            let ids: Vec<String> = tx
                .prepare(
                    "SELECT o.offer_id FROM offer o
                     WHERE o.account_id = ?1 AND o.state = 'failed'
                       AND (o.ends_at IS NULL OR o.ends_at > ?2)
                       AND NOT EXISTS (SELECT 1 FROM attempt a WHERE a.offer_id = o.offer_id
                         AND a.click_committed_at IS NOT NULL)",
                )?
                .query_map([&self.account.0, &date(now)], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let reset = !ids.is_empty();
            for id in ids {
                let id = OfferId(id);
                self.log(
                    tx,
                    now,
                    "info",
                    code::RETRIES_RESET,
                    Some(&id),
                    Some(version),
                )?;
            }
            self.log(tx, now, "info", "version_started", None, Some(version))?;
            tx.execute(
                "INSERT INTO setting (key, value) VALUES ('version', ?1)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [version],
            )?;
            Ok(reset)
        })
    }

    /// Was a final click recorded for this offer, whatever the cycle?
    pub(crate) fn ever_clicked(&self, id: &OfferId) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM attempt
             WHERE offer_id = ?1 AND click_committed_at IS NOT NULL)",
            [&id.0],
            |r| r.get(0),
        )?)
    }

    /// Notification marks are kept: without them, an announcement would be sent again.
    pub(crate) fn purge_journal(&self, now: DateTime<Utc>) -> Result<()> {
        self.conn().execute(
            "DELETE FROM journal WHERE at < ?1 AND code NOT IN (?2, ?3)",
            params![
                date(now - TimeDelta::days(JOURNAL_DAYS)),
                code::TOLD_AVAILABLE,
                code::TOLD_ACQUIRED
            ],
        )?;
        Ok(())
    }

    /// Confirmed offers among `ids` not announced yet in this cycle. Marks them as announced:
    /// better an announcement lost than repeated.
    pub(crate) fn take_available(
        &self,
        ids: &[OfferId],
        now: DateTime<Utc>,
    ) -> Result<Vec<(StoreId, OfferKind, String)>> {
        self.write(|tx| {
            let mut out = vec![];
            for id in ids {
                let row: Option<(String, String, String)> = tx
                    .query_row(
                        "SELECT o.store, o.kind, o.title FROM offer o
                         WHERE o.account_id = ?1 AND o.offer_id = ?2 AND o.state = 'confirmed'
                           AND NOT EXISTS (SELECT 1 FROM journal j WHERE j.offer_id = o.offer_id
                             AND j.code = ?3 AND j.at >= o.detected_at)",
                        params![self.account.0, id.0, code::TOLD_AVAILABLE],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some((store, kind, title)) = row {
                    self.log(tx, now, "info", code::TOLD_AVAILABLE, Some(id), None)?;
                    out.push((parse(store)?, parse(kind)?, title));
                }
            }
            Ok(out)
        })
    }

    /// Acquired games and DLC never announced, even by a previous run. Marks them as announced.
    pub(crate) fn take_acquired(&self, now: DateTime<Utc>) -> Result<Vec<(OfferKind, String)>> {
        self.write(|tx| {
            let rows: Vec<(String, String, String)> = tx
                .prepare_cached(
                    "SELECT o.offer_id, o.kind, o.title FROM offer o
                     WHERE o.account_id = ?1 AND o.state = 'acquired'
                       AND NOT EXISTS (SELECT 1 FROM journal j WHERE j.offer_id = o.offer_id
                         AND j.code = ?2 AND j.at >= o.detected_at)
                     ORDER BY o.acquired_at, o.offer_id",
                )?
                .query_map([&self.account.0, code::TOLD_ACQUIRED], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            for (id, ..) in &rows {
                let id = OfferId(id.clone());
                self.log(tx, now, "info", code::TOLD_ACQUIRED, Some(&id), None)?;
            }
            rows.into_iter()
                .map(|(_, kind, title)| Ok((parse(kind)?, title)))
                .collect()
        })
    }

    pub(crate) fn mark_acquired_told(&self, id: &OfferId, now: DateTime<Utc>) -> Result<()> {
        self.log(
            &self.conn(),
            now,
            "info",
            code::TOLD_ACQUIRED,
            Some(id),
            None,
        )
    }

    // --- Game details ---

    /// `None` also for details that became unreadable: they will be requested again.
    pub(crate) fn details(&self, id: &OfferId, language: &str) -> Result<Option<CachedDetails>> {
        let row: Option<(Option<String>, String)> = self
            .conn()
            .query_row(
                "SELECT details_json, fetched_at FROM game_details
                 WHERE offer_id = ?1 AND language = ?2",
                [&id.0, language],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let read = |(json, at): (Option<String>, String)| -> Result<CachedDetails> {
            Ok(CachedDetails {
                details: json.map(|j| serde_json::from_str(&j)).transpose()?,
                fetched_at: parse_date(at)?,
            })
        };
        Ok(row.and_then(|row| read(row).ok()))
    }

    /// What the cache knows about genres, all languages together: they do not depend on the
    /// language. Details stored before the codes existed, or unreadable, are not included.
    pub(crate) fn sheets(&self) -> Result<HashMap<OfferId, Sheet>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT offer_id, fetched_at, details_json IS NULL,
               CASE WHEN json_valid(details_json)
                    THEN json_extract(details_json, '$.genre_codes') END,
               -- Epic never gives any: its details are up to date.
               offer_id NOT LIKE 'epic:%' AND json_valid(details_json)
                 AND json_type(details_json, '$.trailer') IS NULL
             FROM game_details ORDER BY details_json IS NOT NULL, fetched_at",
        )?;
        let mut rows = stmt.query([])?;
        let mut out = HashMap::new();
        while let Some(r) = rows.next()? {
            let codes: Option<String> = r.get(3)?;
            let sheet = match codes.map(|c| serde_json::from_str(&c)) {
                Some(Ok(genres)) => Sheet::Known {
                    genres,
                    outdated: r.get(4)?,
                },
                None if r.get(2)? => Sheet::Absent(parse_date(r.get(1)?)?),
                _ => continue,
            };
            out.insert(OfferId(r.get(0)?), sheet);
        }
        Ok(out)
    }

    pub(crate) fn save_details(
        &self,
        id: &OfferId,
        language: &str,
        details: Option<&GameDetails>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let json = details.map(serde_json::to_string).transpose()?;
        self.conn().execute(
            "INSERT INTO game_details (offer_id, language, details_json, fetched_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (offer_id, language) DO UPDATE
             SET details_json = excluded.details_json, fetched_at = excluded.fetched_at",
            params![id.0, language, json, date(now)],
        )?;
        Ok(())
    }

    // --- History ---

    pub(crate) fn history(&self) -> Result<Vec<HistoryItem>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT offer_id, store, title, cover_url, price_minor, price_currency,
               coalesce(acquired_at, declared_at) AS at,
               kind, base_ref, base_title, base_free, declared_at IS NOT NULL
             FROM offer
             WHERE account_id = ?1 AND (state = 'acquired' OR declared_at IS NOT NULL)
             ORDER BY at DESC, offer_id",
        )?;
        let mut rows = stmt.query([&self.account.0])?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            out.push(HistoryItem {
                id: OfferId(r.get(0)?),
                store: parse(r.get(1)?)?,
                title: r.get(2)?,
                cover_url: r.get(3)?,
                original_price: money(r.get(4)?, r.get(5)?),
                acquired_at: parse_date(r.get(6)?)?,
                genre_codes: vec![],
                declared: r.get(11)?,
                kind: parse(r.get(7)?)?,
                base_game: base_game(r)?,
            });
        }
        Ok(out)
    }
}

fn read_offer(r: &Row) -> Result<StoredOffer> {
    let state: OfferState = parse(r.get("state")?)?;
    let reason: Option<String> = r.get("reason")?;
    let sources: Option<String> = r.get("sources")?;
    let opt_date = |c: &str| -> Result<Option<DateTime<Utc>>> {
        r.get::<_, Option<String>>(c)?.map(parse_date).transpose()
    };
    Ok(StoredOffer {
        action: match (state, &reason) {
            (OfferState::ActionRequired, Some(r)) => Some(parse(r.clone())?),
            _ => None,
        },
        failure: match (state, &reason) {
            (OfferState::Failed, Some(r)) => Some(parse(r.clone())?),
            _ => None,
        },
        state,
        detected_at: parse_date(r.get("detected_at")?)?,
        declared: r.get("declared")?,
        dismissed: r.get("dismissed")?,
        clicked: r.get("clicked")?,
        unsettled: r.get("unsettled")?,
        offer: Offer {
            id: OfferId(r.get("offer_id")?),
            store: parse(r.get("store")?)?,
            kind: parse(r.get("kind")?)?,
            title: r.get("title")?,
            product_ref: r.get("product_ref")?,
            claim_ref: r.get("claim_ref")?,
            page_url: r.get("page_url")?,
            cover_url: r.get("cover_url")?,
            original_price: money(r.get("price_minor")?, r.get("price_currency")?),
            starts_at: opt_date("starts_at")?,
            ends_at: opt_date("ends_at")?,
            base_game: base_game(r)?,
            sources: sources
                .iter()
                .flat_map(|s| s.split(','))
                .map(|s| parse(s.to_owned()))
                .collect::<Result<_>>()?,
        },
    })
}

fn base_game(r: &Row) -> Result<Option<BaseGame>> {
    let known: (Option<String>, Option<String>) = (r.get("base_ref")?, r.get("base_title")?);
    let (Some(product_ref), Some(title)) = known else {
        return Ok(None);
    };
    Ok(Some(BaseGame {
        product_ref,
        title,
        is_free: r.get("base_free")?,
    }))
}

fn money(minor: Option<u32>, currency: Option<String>) -> Option<Money> {
    Some(Money {
        minor: minor?,
        currency: currency?,
    })
}

/// Fixed milliseconds and `Z`: dates compare as text.
fn date(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn parse_date(s: String) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(&s)
        .map(|d| d.to_utc())
        .map_err(|_| DbError::Unreadable)
}

/// The enums of the contracts are written in the database as in the JSON.
fn text(value: impl Serialize) -> Result<String> {
    Ok(serde_json::from_value(serde_json::to_value(value)?)?)
}

fn parse<T: DeserializeOwned>(s: String) -> Result<T> {
    Ok(serde_json::from_value(serde_json::Value::String(s))?)
}

#[cfg(test)]
mod tests;
