//! Base SQLite. Chaque écriture est une transaction, chaque transition passe par
//! [`OfferState::can_become`], sauf l'annulation d'une déclaration.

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

/// La version de la base est le nombre de migrations appliquées. Une migration livrée ne change plus.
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
    #[error("sqlite : {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("valeur illisible : {0}")]
    Value(#[from] serde_json::Error),
    #[error("base créée par une version plus récente (schéma {0})")]
    Newer(i64),
    #[error("fichier abîmé ou étranger à razzia")]
    Unreadable,
    #[error("transition interdite : {from:?} vers {to:?}")]
    Transition { from: OfferState, to: OfferState },
    #[error("ligne attendue absente")]
    Missing,
}

type Result<T, E = DbError> = std::result::Result<T, E>;

pub struct Db {
    conn: Mutex<Connection>,
    account: AccountId,
}

/// Où mener une offre. La raison voyage avec l'état, comme l'exige le schéma.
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
    /// L'utilisateur dit l'avoir ajouté.
    pub declared: bool,
    /// Écartée par l'utilisateur : ni montrée, ni annoncée, ni tentée.
    pub dismissed: bool,
    /// Un clic final est enregistré pour le cycle en cours : ne plus jamais cliquer.
    pub clicked: bool,
    /// Tentative cliquée et close dont `settle` n'a pas abouti.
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
        /// Vide si la boutique ne donne aucun genre connu.
        genres: Vec<Genre>,
        /// Gardée avant l'arrivée des bandes-annonces : à relire une fois.
        outdated: bool,
    },
    Absent(DateTime<Utc>),
}

#[derive(Debug)]
pub(crate) struct CachedDetails {
    /// `None` : la boutique n'a rien sur ce jeu.
    pub details: Option<GameDetails>,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ClickCommit {
    Committed,
    AlreadyClicked,
}

/// Codes du journal relus par `core`. Les autres ne servent qu'à l'utilisateur.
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
    /// Crée la base si le fichier est absent ou vide, et met à jour une base plus ancienne. Un
    /// fichier illisible, étranger ou plus récent est refusé sans être modifié.
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(Connection::open(path)?, MIGRATIONS)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?, MIGRATIONS)
    }

    fn prepare(mut conn: Connection, migrations: &[&str]) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(2))?;
        // Un second processus ne peut pas ouvrir la base : pas d'ajout en double.
        conn.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        // En WAL, seul FULL garantit que l'écriture d'un clic survit à une coupure de courant.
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
            // Tout ou rien, numéro de version compris : un échec ou une coupure rend la base d'avant.
            // Refaire une table exige de couper les clés étrangères, ce qu'une transaction interdit.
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
        // Un panic pendant une transaction l'annule : la connexion reste saine.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    // --- Réglages et comptes ---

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

    /// Début du dernier contrôle complet, s'il a réussi et que rien n'en demande un autre depuis.
    pub(crate) fn last_full(&self) -> Result<Option<DateTime<Utc>>> {
        let at = self.setting("last_full_at")?.filter(|at| !at.is_empty());
        at.map(parse_date).transpose()
    }

    pub(crate) fn set_last_full(&self, at: Option<DateTime<Utc>>) -> Result<()> {
        self.put_setting("last_full_at", &at.map(date).unwrap_or_default())
    }

    /// Version de razzia déjà annoncée à l'utilisateur.
    pub(crate) fn update_told(&self) -> Result<Option<String>> {
        self.setting("update_told")
    }

    pub(crate) fn set_update_told(&self, version: &str) -> Result<()> {
        self.put_setting("update_told", version)
    }

    /// Vide le journal WAL dans la base avant que le programme soit remplacé.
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

    /// `None` tant que la boutique n'a jamais été interrogée.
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

    // --- Offres ---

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

    /// Enregistre une offre vue par la recherche. Une offre expirée qui revient ouvre un cycle.
    pub(crate) fn record_discovered(&self, offer: &Offer, now: DateTime<Utc>) -> Result<()> {
        if offer.ends_at.is_some_and(|e| e <= now) {
            return Ok(());
        }
        self.write(|tx| {
            let mut old = self.find_offer(tx, &offer.id)?;
            // Écartée, finie sans que razzia l'ait vu, puis offerte de nouveau : autre période.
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
                    // Après un clic, seule une nouvelle période peut rouvrir un cycle : une
                    // horloge déréglée ou une source instable ne doit pas autoriser un second clic.
                    let same_period = offer.ends_at.is_none_or(|new| {
                        old.offer.ends_at.is_some_and(|old| date(old) == date(new))
                    });
                    if old.clicked && same_period {
                        return Ok(());
                    }
                    // Sans date, avoir disparu suffit : c'est une nouvelle offre.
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

    /// Complète une offre confirmée par la boutique et la mène à `confirmed`.
    pub(crate) fn record_confirmed(&self, offer: &Offer, now: DateTime<Utc>) -> Result<()> {
        self.write(|tx| {
            self.update_fields(tx, offer, now)?;
            self.change(tx, &offer.id, Next::Confirmed, None, now)?;
            Ok(())
        })
    }

    /// Une valeur absente ne remplace jamais une valeur connue. L'historique garde son prix.
    fn update_fields(&self, tx: &Transaction, o: &Offer, now: DateTime<Utc>) -> Result<()> {
        let mut stmt = tx.prepare_cached(
            "UPDATE offer SET
               -- Un DLC le reste : au moindre doute, la règle la plus stricte.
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

    /// Vrai si l'état ou la raison a changé.
    pub(crate) fn transition(
        &self,
        id: &OfferId,
        next: Next,
        detail: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        self.write(|tx| self.change(tx, id, next, detail, now))
    }

    /// « Je l'ai ajouté ». Garde l'état d'avant pour pouvoir le rendre.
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

    /// Annule une déclaration, seul retour possible depuis `already_owned` : rien n'avait été
    /// vérifié. Faux si l'offre n'est pas déclarée ou si elle est finie. Un clic déjà enregistré
    /// l'est toujours, donc l'offre n'est jamais recliquée.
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
            // L'utilisateur la connaît : ne pas la lui annoncer, même si ce n'était pas encore fait.
            self.log(tx, now, "info", code::TOLD_AVAILABLE, Some(id), None)?;
            Ok(true)
        })
    }

    /// « Ne plus afficher ». Rien d'autre ne change.
    pub(crate) fn dismiss(&self, id: &OfferId, now: DateTime<Utc>) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "UPDATE offer SET dismissed_at = coalesce(dismissed_at, ?3)
                 WHERE account_id = ?1 AND offer_id = ?2",
                params![self.account.0, id.0, date(now)],
            )?;
            self.log(tx, now, "info", "offer_dismissed", Some(id), None)?;
            // Rétablie, elle ne doit pas être annoncée, même si elle ne l'avait pas encore été.
            self.log(tx, now, "info", code::TOLD_AVAILABLE, Some(id), None)
        })
    }

    /// Faux si l'offre n'est pas écartée ou si elle est finie.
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

    /// L'utilisateur a terminé lui-même sur la page : le passage par `action_required` est la
    /// seule voie vers `acquired` sans tentative.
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

    /// Unique écriture de `offer.state` hors découverte et début de tentative.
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
        // Un échec répété compte : c'est ce qui borne les nouvelles tentatives.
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

    // --- Tentatives ---

    /// Ouvre une tentative et passe l'offre à `claiming`, ou rien. La base refuse une seconde
    /// tentative ouverte.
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

    /// Écrit la preuve et l'instant du clic. Rien n'autorise un clic avant le retour de
    /// `Committed`, donc avant la validation de la transaction.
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

    /// L'offre a-t-elle été cliquée lors d'une autre tentative, quel que soit le cycle ?
    pub(crate) fn clicked_before(&self, attempt: i64) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM attempt a JOIN attempt b ON a.offer_id = b.offer_id
             WHERE b.attempt_id = ?1 AND a.attempt_id <> ?1 AND a.click_committed_at IS NOT NULL)",
            [attempt],
            |r| r.get(0),
        )?)
    }

    /// Simulation : garde la preuve lue, sans clic.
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

    /// Il y en a une au plus.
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

    /// Clôt la tentative et mène l'offre à `next` dans la même transaction.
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
        // L'identifiant commence par la boutique : `<boutique>:<product_ref>`.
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

    /// Nombre d'entrées `code` pour cette offre depuis le début du cycle en cours.
    pub(crate) fn count(&self, code: &str, offer: &StoredOffer) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM journal WHERE code = ?1 AND offer_id = ?2 AND at >= ?3",
            params![code, offer.offer.id.0, date(offer.detected_at)],
            |r| r.get(0),
        )?)
    }

    /// Échecs du cycle en cours, depuis la dernière remise à zéro.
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

    /// Note la version lancée. Si elle a changé, les offres en échec retrouvent leurs tentatives :
    /// la panne venait peut-être de razzia. Jamais une offre déjà cliquée, même dans un cycle passé.
    /// Vrai si une offre au moins est à retenter.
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

    /// Un clic final a-t-il été enregistré pour cette offre, quel que soit le cycle ?
    pub(crate) fn ever_clicked(&self, id: &OfferId) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM attempt
             WHERE offer_id = ?1 AND click_committed_at IS NOT NULL)",
            [&id.0],
            |r| r.get(0),
        )?)
    }

    /// Les marques de notification sont gardées : sans elles, une annonce repartirait.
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

    /// Offres confirmées de `ids` pas encore annoncées dans ce cycle. Les marque annoncées :
    /// mieux vaut une annonce perdue que répétée.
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

    /// Jeux et DLC acquis jamais annoncés, même par une exécution précédente. Les marque annoncés.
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

    // --- Fiches ---

    /// `None` aussi pour une fiche devenue illisible : elle sera redemandée.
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

    /// Ce que le cache sait des genres, toutes langues confondues : ils n'en dépendent pas. Une
    /// fiche gardée avant l'arrivée des codes, ou illisible, n'y figure pas.
    pub(crate) fn sheets(&self) -> Result<HashMap<OfferId, Sheet>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT offer_id, fetched_at, details_json IS NULL,
               CASE WHEN json_valid(details_json)
                    THEN json_extract(details_json, '$.genre_codes') END,
               -- Epic n'en donne jamais : ses fiches sont à jour.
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

    // --- Historique ---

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

/// Millisecondes et `Z` fixes : les dates se comparent comme du texte.
fn date(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn parse_date(s: String) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(&s)
        .map(|d| d.to_utc())
        .map_err(|_| DbError::Unreadable)
}

/// Les énumérations des contrats s'écrivent en base comme dans le JSON.
fn text(value: impl Serialize) -> Result<String> {
    Ok(serde_json::from_value(serde_json::to_value(value)?)?)
}

fn parse<T: DeserializeOwned>(s: String) -> Result<T> {
    Ok(serde_json::from_value(serde_json::Value::String(s))?)
}

#[cfg(test)]
mod tests;
