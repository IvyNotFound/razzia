//! A check: recovery, search, then each offer up to its conclusion.

use crate::{
    db::{Attempt, DbError, Next, StoredOffer, code},
    details::SHEETS_PER_CHECK,
    engine::{Engine, Running, Slot, wanted},
    guard::Guard,
    schedule::{Job, backoff},
};
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{api::*, offer::*, store::*};
use std::{
    collections::{BTreeSet, HashSet},
    time::Duration,
};

/// A failed offer is retried three times at most, once per check. After that, a manual check
/// retries it once, and a new version resets the count.
const MAX_RETRIES: i64 = 3;
/// Without an end date, an offer is over after this many absences in a row from the search.
const MISSING_REPORTS: i64 = 2;
/// Safety net: a stuck connector must not freeze the application. Windows opened for the user have
/// no limit.
const STORE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Seconds between two readings, that is 5 s, 15 s, 45 s, 2 min and 5 min after the click: GOG took
/// about a minute to list a game whose order already existed.
const POSSESSION_DELAYS: [u64; 5] = [5, 10, 30, 75, 180];

type Result<T, E = DbError> = std::result::Result<T, E>;

pub(crate) async fn bounded<T>(
    call: impl Future<Output = Result<T, StoreError>>,
) -> Result<T, StoreError> {
    tokio::time::timeout(STORE_TIMEOUT, call)
        .await
        .unwrap_or(Err(StoreError::Internal("timed out")))
}

/// What a check accumulates.
#[derive(Default)]
struct Outcome {
    failing: BTreeSet<StoreId>,
    available: Vec<OfferId>,
}

/// Visit to a store. The session is read only once, and only if an offer needs it.
struct Visit<'a> {
    slot: &'a Slot,
    store: StoreId,
    mode: StoreMode,
    /// Failures are retried only by full checks, not by close retries.
    retry_failed: bool,
    /// Requested by the user.
    manual: bool,
    session: Option<Session>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Session {
    On,
    Off { expired: bool },
    Blocked(ActionReason),
    Down,
}

#[derive(PartialEq, Eq)]
enum Step {
    Next,
    StoreDown,
}

impl Engine {
    pub(crate) async fn check(&self, job: Job) {
        // An update just started: the check will wait.
        let Some(targets) = self.start(job) else {
            return;
        };
        self.publish();
        let mut out = Outcome::default();
        // If interrupted, even by a crash, it will be done again at the next startup.
        if job == Job::Full {
            self.note_full(None);
        }
        let result = self.work(job, &targets, &mut out).await;
        let broken = result.is_err();
        let complete = match result {
            Ok(complete) => complete,
            Err(e) => {
                tracing::error!("check interrupted: {e}");
                true
            }
        };
        if let Err(e) = self.tell(&out.available) {
            tracing::error!("notifications lost: {e}");
        }
        self.finish(job, targets, out.failing, complete);
        self.update_wake.notify_one();
        if broken {
            self.note_full(None);
        }
        self.publish();
    }

    /// `None` if an update took its place.
    fn start(&self, job: Job) -> Option<BTreeSet<StoreId>> {
        let now = self.clock.now();
        let mut s = self.state();
        if s.update.blocks() {
            return None;
        }
        s.running = Some(Running {
            // Only a full check answers the request: otherwise it stays pending.
            manual: job == Job::Full && std::mem::take(&mut s.manual),
        });
        Some(match job {
            Job::Full => {
                (s.full, s.last_full, s.retry_at) = (false, Some(now), None);
                s.known.clear();
                StoreId::ALL.into()
            }
            Job::Retry => {
                s.retry_at = None;
                s.failing.clone()
            }
            Job::Known => std::mem::take(&mut s.known),
        })
    }

    /// What the next startup will know about the last full check.
    pub(crate) fn note_full(&self, at: Option<DateTime<Utc>>) {
        if let Err(e) = self.db.set_last_full(at) {
            tracing::error!("full check not recorded: {e}");
        }
    }

    fn finish(
        &self,
        job: Job,
        targets: BTreeSet<StoreId>,
        failing: BTreeSet<StoreId>,
        complete: bool,
    ) {
        let now = self.clock.now();
        let mut s = self.state();
        (s.running, s.claiming) = (None, false);
        if !complete {
            // Interrupted by a pause or the network: to be done again as soon as possible.
            match job {
                Job::Full => s.full = true,
                Job::Retry => s.retry_at = Some(now),
                Job::Known => s.known.extend(targets),
            }
            return;
        }
        let failed = !failing.is_empty();
        if job == Job::Known {
            s.failing.retain(|f| !targets.contains(f));
            s.failing.extend(failing);
        } else {
            s.failing = failing;
        }
        if failed {
            s.failures += 1;
            let interval = TimeDelta::minutes(s.settings.check_interval_minutes.into());
            s.retry_at = Some(now + backoff(s.failures, interval));
        } else if s.failing.is_empty() {
            (s.failures, s.retry_at) = (0, None);
        }
        // A successful retry repeats the search and the failing stores: it completes the full check
        // that had failed.
        if !failed && job != Job::Known {
            s.sheets_left = SHEETS_PER_CHECK;
            let last = s.last_full.filter(|_| !s.full);
            drop(s);
            self.note_full(last);
        }
    }

    /// False if the check was interrupted before the end.
    async fn work(&self, job: Job, targets: &BTreeSet<StoreId>, out: &mut Outcome) -> Result<bool> {
        if !self.recover().await? {
            return Ok(false);
        }
        let enabled: Vec<StoreId> = StoreId::ALL
            .into_iter()
            .filter(|s| self.mode(*s) != StoreMode::Off)
            .collect();
        let mut unreachable = BTreeSet::new();
        if job != Job::Known && !enabled.is_empty() {
            let now = self.clock.now();
            let report =
                tokio::time::timeout(STORE_TIMEOUT, self.discovery.discover(now, &enabled)).await;
            if self.cancelled() {
                return Ok(false);
            }
            match report {
                Ok(report) => unreachable = self.absorb(report, &enabled, out)?,
                Err(_) => {
                    out.failing.extend(&enabled);
                    unreachable.extend(&enabled);
                }
            }
            self.db.set_last_check_at(now)?;
            self.db.purge_journal(now)?;
            self.state().last_check_at = Some(now);
            self.publish();
        }
        for store in enabled {
            if !targets.contains(&store) || unreachable.contains(&store) {
                continue;
            }
            if !self.visit(job, store, out).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // --- Search ---

    /// Records what the search found. Returns the unreachable stores, whose offers will wait: a
    /// network cut must not use up their retries.
    fn absorb(
        &self,
        report: DiscoveryReport,
        enabled: &[StoreId],
        out: &mut Outcome,
    ) -> Result<BTreeSet<StoreId>> {
        let now = self.clock.now();
        let mut unreachable = BTreeSet::new();
        for failure in &report.failures {
            let detail = format!("{:?} : {:?}", failure.source, failure.reason);
            self.db.warn("source_failed", None, &detail, now)?;
            if let Some(store) = store_of(failure.source)
                && enabled.contains(&store)
            {
                out.failing.insert(store);
                if failure.reason == FailureReason::Network {
                    unreachable.insert(store);
                }
            }
        }
        let mut seen = HashSet::new();
        for offer in &report.offers {
            // The identifier carries the deduplication: an inconsistent offer is ignored.
            if !enabled.contains(&offer.store)
                || offer.id != OfferId::new(offer.store, &offer.product_ref)
                || (offer.kind == OfferKind::Dlc && !offer.store.offers_dlc())
            {
                continue;
            }
            seen.insert(&offer.id);
            // An unwanted DLC stays unknown. If already stored, it is kept up to date, but hidden.
            if self.wants(offer) || self.db.offer(&offer.id)?.is_some() {
                self.db.record_discovered(offer, now)?;
            }
        }
        for known in self.db.offers()? {
            let offer = &known.offer;
            let sources_ok = !report.failures.iter().any(|f| {
                if offer.sources.is_empty() {
                    store_of(f.source).is_none_or(|s| s == offer.store)
                } else {
                    offer.sources.contains(&f.source)
                }
            });
            // A dated offer that is still running stays: `confirm` will decide. Nothing holds the
            // others anymore.
            let loose = offer.kind == OfferKind::Mystery
                || offer.ends_at.is_none()
                || offer.starts_at.is_some_and(|s| s > now);
            if !enabled.contains(&offer.store)
                || seen.contains(&offer.id)
                || !sources_ok
                || !loose
                || !known.state.can_become(OfferState::Expired)
            {
                continue;
            }
            if offer.ends_at.is_none() {
                self.db
                    .warn(code::MISSING, Some(&offer.id), "missing", now)?;
                if !self.gone(&known)? {
                    continue;
                }
            }
            // After a click, `recheck` reads ownership again first.
            if !known.clicked {
                self.db
                    .transition(&offer.id, Next::Expired, Some("gone"), now)?;
            }
        }
        Ok(unreachable)
    }

    /// Offer without an end date that the search no longer finds.
    fn gone(&self, known: &StoredOffer) -> Result<bool> {
        Ok(
            known.offer.ends_at.is_none()
                && self.db.count(code::MISSING, known)? >= MISSING_REPORTS,
        )
    }

    // --- Store ---

    /// False if the check was interrupted.
    async fn visit(&self, job: Job, store: StoreId, out: &mut Outcome) -> Result<bool> {
        let Some(slot) = self.stores.get(&store) else {
            return Ok(true);
        };
        let _lock = match slot.lock.try_lock() {
            Ok(lock) => lock,
            // Its window may stay open for a long time: come back when it closes.
            Err(_) if self.defer(store) => return Ok(true),
            Err(_) => slot.lock.lock().await,
        };
        let mut visit = Visit {
            slot,
            store,
            mode: self.mode(store),
            retry_failed: job == Job::Full,
            manual: self.state().running.is_some_and(|r| r.manual),
            session: None,
        };
        for known in self.db.offers()? {
            if known.offer.store != store {
                continue;
            }
            if self.cancelled() {
                return Ok(false);
            }
            let step = self.process(&mut visit, known, out).await?;
            self.publish();
            if step == Step::StoreDown {
                out.failing.insert(store);
                break;
            }
        }
        Ok(!self.cancelled())
    }

    fn defer(&self, store: StoreId) -> bool {
        let mut s = self.state();
        let open = s.windows.contains(&store);
        if open {
            s.deferred.insert(store);
        }
        open
    }

    async fn process(
        &self,
        visit: &mut Visit<'_>,
        known: StoredOffer,
        out: &mut Outcome,
    ) -> Result<Step> {
        let now = self.clock.now();
        let id = known.offer.id.clone();
        // DLC the user no longer wants. A click already made is followed until its proof.
        if !self.wants(&known.offer) && !known.clicked {
            if ended(&known.offer, now) && known.state.can_become(OfferState::Expired) {
                self.db.transition(&id, Next::Expired, None, now)?;
            }
            return Ok(Step::Next);
        }
        if known.dismissed {
            return self.last_look(visit, &known).await;
        }
        match known.state {
            // `already_owned` too: an unproven click, then declared by the user, may have enabled
            // the marketing.
            OfferState::Acquired | OfferState::AlreadyOwned => {
                return self.retry_settle(visit, &known).await;
            }
            OfferState::Expired | OfferState::Claiming => return Ok(Step::Next),
            OfferState::ActionRequired if known.action != Some(ActionReason::SessionExpired) => {
                return self.recheck(visit, &known).await;
            }
            _ => {}
        }
        if ended(&known.offer, now) {
            self.db.transition(&id, Next::Expired, None, now)?;
            return Ok(Step::Next);
        }
        if known.offer.kind == OfferKind::Mystery || !known.offer.is_live(now) {
            return Ok(Step::Next);
        }
        match known.state {
            OfferState::ActionRequired => match self.session(visit).await? {
                Session::On => {}
                Session::Down => return Ok(Step::StoreDown),
                Session::Off { .. } | Session::Blocked(_) => return Ok(Step::Next),
            },
            OfferState::Failed if !self.may_retry(visit, &known)? => return Ok(Step::Next),
            _ => {}
        }

        let account = &self.account;
        let confirmation = match bounded(self.discovery.confirm(&known.offer, now)).await {
            // One webview per inspection: at the first detection, then just before the claim.
            Ok(Confirmation::NeedsStorePage) => {
                let session = self.session(visit).await?;
                let claimable = visit.mode == StoreMode::Auto && self.may_claim(&known.offer);
                match session {
                    Session::Down => return Ok(Step::StoreDown),
                    Session::On if claimable || known.state != OfferState::Confirmed => {
                        bounded(visit.slot.store.inspect(account, &known.offer)).await
                    }
                    Session::On if visit.mode == StoreMode::Auto => return Ok(Step::Next),
                    _ => {
                        if known.state == OfferState::Confirmed {
                            self.without_claim(visit, &known, session, out)?;
                        } else if let Session::Blocked(reason) = session
                            && visit.mode == StoreMode::Auto
                        {
                            self.require_action(&known, reason)?;
                        }
                        // Never read: it waits for the login, announced for the store.
                        return Ok(Step::Next);
                    }
                }
            }
            other => other,
        };
        let now = self.clock.now();
        match confirmation {
            Ok(Confirmation::Confirmed(offer))
                if offer.id == id
                    && offer.store == visit.store
                    && (offer.kind == OfferKind::Game
                        || (offer.kind == OfferKind::Dlc && offer.store.offers_dlc())) =>
            {
                self.db.record_confirmed(&offer, now)?;
            }
            Ok(Confirmation::Confirmed(_) | Confirmation::NeedsStorePage) => {
                let next = Next::Failed(FailureReason::StoreChanged);
                let detail = Some("inconsistent confirmation");
                self.db.transition(&id, next, detail, now)?;
                return Ok(Step::Next);
            }
            Ok(Confirmation::Rejected(reason)) => {
                self.db.transition(&id, Next::Failed(reason), None, now)?;
                return Ok(Step::Next);
            }
            Ok(Confirmation::AlreadyOwned) => {
                self.db.transition(&id, Next::AlreadyOwned, None, now)?;
                return Ok(Step::Next);
            }
            Err(e) => return self.store_error(visit, &known, e),
        }

        let offer = self.db.offer(&id)?.ok_or(DbError::Missing)?;
        if ended(&offer.offer, now) {
            self.db.transition(&id, Next::Expired, None, now)?;
            return Ok(Step::Next);
        }
        if !offer.offer.is_live(now) {
            return Ok(Step::Next);
        }
        let session = self.session(visit).await?;
        match session {
            Session::On => match bounded(visit.slot.store.owns(account, &offer.offer)).await {
                Ok(Ownership::Owned) => {
                    let now = self.clock.now();
                    self.db.transition(&id, Next::AlreadyOwned, None, now)?;
                    return Ok(Step::Next);
                }
                Ok(Ownership::NotOwned) => {}
                Err(e) => return self.store_error(visit, &offer, e),
            },
            Session::Down => return Ok(Step::StoreDown),
            Session::Blocked(_) | Session::Off { .. } => {}
        }

        if visit.mode != StoreMode::Auto || session != Session::On {
            self.without_claim(visit, &offer, session, out)?;
        } else if self.may_claim(&offer.offer) {
            if offer.clicked {
                self.require_action(&offer, ActionReason::CheckPossession)?;
            } else {
                self.claim(visit, &offer).await?;
            }
        }
        Ok(Step::Next)
    }

    fn wants(&self, offer: &Offer) -> bool {
        wanted(&self.state().settings, offer)
    }

    fn may_retry(&self, visit: &Visit<'_>, known: &StoredOffer) -> Result<bool> {
        if !visit.retry_failed {
            return Ok(false);
        }
        Ok(self.db.failures(known)? <= MAX_RETRIES
            || (visit.manual && !self.db.ever_clicked(&known.offer.id)?))
    }

    /// Confirmed offer that razzia will not add by itself: ask or tell.
    fn without_claim(
        &self,
        visit: &Visit<'_>,
        offer: &StoredOffer,
        session: Session,
        out: &mut Outcome,
    ) -> Result<()> {
        if !self.state().settings.onboarding_done || self.cancelled() {
            return Ok(());
        }
        match (visit.mode, session) {
            (StoreMode::Auto, Session::Off { expired: true }) => {
                self.require_action(offer, ActionReason::SessionExpired)
            }
            (StoreMode::Auto, Session::Blocked(reason)) => self.require_action(offer, reason),
            // Notify mode, or an account never connected: telling is enough.
            _ => {
                out.available.push(offer.offer.id.clone());
                Ok(())
            }
        }
    }

    async fn session(&self, visit: &mut Visit<'_>) -> Result<Session> {
        if let Some(known) = visit.session {
            return Ok(known);
        }
        let session = match bounded(visit.slot.store.session(&self.account)).await {
            Ok(SessionStatus::Connected) => {
                let now = self.clock.now();
                self.db
                    .set_account(visit.store, AccountState::Connected, now)?;
                Session::On
            }
            Ok(SessionStatus::Disconnected)
            | Err(StoreError::Action(ActionReason::SessionExpired)) => Session::Off {
                expired: self.disconnected(visit.store)?,
            },
            Err(StoreError::Action(reason)) => Session::Blocked(reason),
            Err(e) => {
                let now = self.clock.now();
                self.db
                    .warn("session_unreadable", None, &describe(visit.store, &e), now)?;
                if self.db.account(visit.store)?.is_none() {
                    self.db
                        .set_account(visit.store, AccountState::Unknown, now)?;
                }
                Session::Down
            }
        };
        visit.session = Some(session);
        Ok(session)
    }

    /// The store says "not connected". True if the account was: the session has expired. A single
    /// notification per expiry, whatever the number of offers affected.
    pub(crate) fn disconnected(&self, store: StoreId) -> Result<bool> {
        let before = self.db.account(store)?.map(|(state, _)| state);
        let expired = matches!(
            before,
            Some(AccountState::Connected | AccountState::Expired)
        );
        let state = if expired {
            AccountState::Expired
        } else {
            AccountState::Disconnected
        };
        self.db.set_account(store, state, self.clock.now())?;
        if before == Some(AccountState::Connected) {
            self.db
                .info("logged_out", store.as_str(), self.clock.now())?;
        }
        if before == Some(AccountState::Connected) && self.mode(store) == StoreMode::Auto {
            self.notify_action(store, None, ActionReason::SessionExpired);
        }
        Ok(expired)
    }

    fn store_error(
        &self,
        visit: &mut Visit<'_>,
        offer: &StoredOffer,
        error: StoreError,
    ) -> Result<Step> {
        if self.cancelled() {
            return Ok(Step::Next);
        }
        let id = &offer.offer.id;
        match error {
            StoreError::Action(ActionReason::SessionExpired) => {
                let expired = self.disconnected(visit.store)?;
                visit.session = Some(Session::Off { expired });
                if expired && visit.mode == StoreMode::Auto {
                    self.require_action(offer, ActionReason::SessionExpired)?;
                }
            }
            StoreError::Action(reason) => {
                // In notify mode, the user expects nothing from razzia on this page.
                if visit.mode == StoreMode::Auto {
                    self.require_action(offer, reason)?;
                }
            }
            e => {
                let detail = describe(visit.store, &e);
                let next = Next::Failed(failure_of(&e));
                self.db
                    .transition(id, next, Some(&detail), self.clock.now())?;
            }
        }
        Ok(Step::Next)
    }

    fn require_action(&self, offer: &StoredOffer, reason: ActionReason) -> Result<()> {
        let id = &offer.offer.id;
        let changed = self
            .db
            .transition(id, Next::Action(reason), None, self.clock.now())?;
        // The session expiry is announced once for the whole store.
        if changed && reason != ActionReason::SessionExpired {
            self.notify_action(offer.offer.store, Some(&offer.offer), reason);
        }
        Ok(())
    }

    fn notify_action(&self, store: StoreId, offer: Option<&Offer>, reason: ActionReason) {
        if self.state().settings.notify_action {
            self.shell.notify(Notice::Action {
                store,
                item: offer.map(|o| (o.kind, o.title.clone())),
                reason,
            });
        }
    }

    /// Pending action: the user may have finished by themselves. Never a new claim here. Offer
    /// dismissed by the user: nothing until it ends. If a claim may have succeeded, its ownership
    /// is then read one last time, without any announcement.
    async fn last_look(&self, visit: &mut Visit<'_>, known: &StoredOffer) -> Result<Step> {
        let id = &known.offer.id;
        let over = ended(&known.offer, self.clock.now()) || self.gone(known)?;
        if !over || !known.state.can_become(OfferState::Expired) {
            return Ok(Step::Next);
        }
        let maybe = known.clicked
            || (known.state == OfferState::ActionRequired
                && known.action != Some(ActionReason::SessionExpired));
        if maybe {
            let session = self.session(visit).await?;
            if session == Session::Down {
                return Ok(Step::StoreDown);
            }
            let store = &visit.slot.store;
            if session == Session::On
                && bounded(store.owns(&self.account, &known.offer)).await == Ok(Ownership::Owned)
            {
                self.acquired(visit.slot, known).await?;
                self.db.mark_acquired_told(id, self.clock.now())?;
                return Ok(Step::Next);
            }
        }
        self.db
            .transition(id, Next::Expired, None, self.clock.now())?;
        Ok(Step::Next)
    }

    async fn recheck(&self, visit: &mut Visit<'_>, known: &StoredOffer) -> Result<Step> {
        let owned = match self.session(visit).await? {
            Session::On => bounded(visit.slot.store.owns(&self.account, &known.offer))
                .await
                .ok(),
            Session::Down => return Ok(Step::StoreDown),
            Session::Off { .. } | Session::Blocked(_) => None,
        };
        let now = self.clock.now();
        let over = ended(&known.offer, now) || self.gone(known)?;
        match owned {
            Some(Ownership::Owned) => self.acquired(visit.slot, known).await?,
            // After a click, only a clear answer from the store allows giving up.
            Some(Ownership::NotOwned) if over => {
                self.db
                    .transition(&known.offer.id, Next::Expired, None, now)?;
            }
            None if over && !known.clicked => {
                self.db
                    .transition(&known.offer.id, Next::Expired, None, now)?;
            }
            _ => {}
        }
        Ok(Step::Next)
    }

    /// Ownership read again outside an attempt, after a user's action or an old click.
    pub(crate) async fn acquired(&self, slot: &Slot, known: &StoredOffer) -> Result<()> {
        let settled = match known.unsettled {
            Some(attempt) => self.settle(slot, attempt).await?,
            None => true,
        };
        self.db
            .acquired_by_user(&known.offer.id, self.clock.now())?;
        if !settled && !known.dismissed {
            let offer = &known.offer;
            self.notify_action(offer.store, Some(offer), ActionReason::MarketingOptOut);
        }
        Ok(())
    }

    // --- Attempt ---

    async fn claim(&self, visit: &mut Visit<'_>, offer: &StoredOffer) -> Result<()> {
        let attempt = self.db.begin_attempt(&offer.offer.id, self.clock.now())?;
        self.state().claiming = true;
        self.publish();
        let result = self.attempt(visit, offer, attempt).await;
        self.state().claiming = false;
        result
    }

    async fn attempt(
        &self,
        visit: &mut Visit<'_>,
        offer: &StoredOffer,
        attempt: i64,
    ) -> Result<()> {
        let allowed = || self.may_claim(&offer.offer);
        let guard = Guard {
            db: &self.db,
            clock: &*self.clock,
            policy: self.policy,
            attempt,
            offer: &offer.offer,
            allowed: &allowed,
        };
        let store = &visit.slot.store;
        let result = bounded(store.claim(&self.account, &offer.offer, &guard)).await;

        // The database is the authority, not the connector's answer: that one may be lost after the
        // click.
        let recorded = self.db.attempt(attempt)?;
        if recorded.clicked || result == Ok(ClaimOutcome::Clicked) {
            if !recorded.clicked {
                let detail = "click reported without a permit";
                let id = Some(&offer.offer.id);
                self.db
                    .warn("click_without_permit", id, detail, self.clock.now())?;
            }
            // The store waits for the user, or refuses: better to say so than to keep waiting.
            let waiting = match result {
                Err(StoreError::Action(
                    r @ (ActionReason::Captcha
                    | ActionReason::TwoFactor
                    | ActionReason::AcceptTerms
                    | ActionReason::StoreRefused),
                )) => Some(r),
                _ => None,
            };
            self.conclude(visit.slot, &offer.offer, recorded, waiting)
                .await?;
            return Ok(());
        }

        let now = self.clock.now();
        let mut detail = None;
        let (outcome, next) = match result {
            Ok(ClaimOutcome::AlreadyOwned) => ("already_owned", Next::AlreadyOwned),
            Ok(ClaimOutcome::Stopped(refusal)) => match refusal {
                Refusal::DryRun => ("dry_run", Next::Confirmed),
                Refusal::Cancelled => ("cancelled", Next::Confirmed),
                Refusal::AlreadyClicked => (
                    "already_clicked",
                    Next::Action(ActionReason::CheckPossession),
                ),
                Refusal::NotFree(_) if ended(&offer.offer, now) => ("ended", Next::Expired),
                Refusal::NotFree(reason) => ("not_free", Next::Failed(reason)),
                Refusal::NotRecorded => ("not_recorded", Next::Failed(FailureReason::Internal)),
            },
            Err(_) if self.cancelled() => ("cancelled", Next::Confirmed),
            Err(StoreError::Action(reason)) => {
                if reason == ActionReason::SessionExpired {
                    let expired = self.disconnected(visit.store)?;
                    visit.session = Some(Session::Off { expired });
                }
                ("action_required", Next::Action(reason))
            }
            Err(e) => {
                detail = Some(describe(visit.store, &e));
                ("failed", Next::Failed(failure_of(&e)))
            }
            Ok(ClaimOutcome::Clicked) => ("unproven", Next::Action(ActionReason::CheckPossession)),
        };
        self.db
            .finish_attempt(attempt, outcome, next, false, detail.as_deref(), now)?;
        if let Next::Action(reason) = next
            && reason != ActionReason::SessionExpired
        {
            self.notify_action(visit.store, Some(&offer.offer), reason);
        }
        Ok(())
    }

    /// After a click: read ownership again, restore the state, conclude. Never clicks. False if a
    /// shutdown happens: the attempt stays open and will be resumed at startup.
    async fn conclude(
        &self,
        slot: &Slot,
        offer: &Offer,
        attempt: Attempt,
        waiting: Option<ActionReason>,
    ) -> Result<bool> {
        let reads = waiting.map_or(POSSESSION_DELAYS.len(), |_| 1);
        let unproven = waiting.unwrap_or(ActionReason::CheckPossession);
        let Some(owned) = self.prove(slot, offer, reads).await? else {
            return Ok(false);
        };
        // Even without proof: the click may have enabled the marketing.
        let settled = self
            .run_settle(slot, &attempt.offer_id, &attempt.recovery)
            .await?;
        let (outcome, next) = if owned {
            ("acquired", Next::Acquired)
        } else {
            ("unproven", Next::Action(unproven))
        };
        let now = self.clock.now();
        self.db
            .finish_attempt(attempt.id, outcome, next, owned && settled, None, now)?;
        let left = match (owned, settled) {
            (true, true) => return Ok(true),
            (true, false) => ActionReason::MarketingOptOut,
            (false, _) => unproven,
        };
        self.notify_action(offer.store, Some(offer), left);
        Ok(true)
    }

    /// `None` if a shutdown happens before the answer.
    async fn prove(&self, slot: &Slot, offer: &Offer, reads: usize) -> Result<Option<bool>> {
        let mut stop = self.stop.subscribe();
        for &delay in &POSSESSION_DELAYS[..reads] {
            tokio::select! {
                biased;
                _ = stop.wait_for(|s| *s) => return Ok(None),
                () = tokio::time::sleep(Duration::from_secs(delay)) => {}
            }
            match bounded(slot.store.owns(&self.account, offer)).await {
                Ok(Ownership::Owned) => return Ok(Some(true)),
                Err(StoreError::Action(ActionReason::SessionExpired)) => {
                    self.disconnected(offer.store)?;
                    break;
                }
                Ok(Ownership::NotOwned) | Err(_) => {}
            }
        }
        Ok(Some(false))
    }

    async fn run_settle(&self, slot: &Slot, id: &OfferId, data: &RecoveryData) -> Result<bool> {
        match bounded(slot.store.settle(&self.account, data)).await {
            Ok(()) => Ok(true),
            Err(e) => {
                let detail = describe(slot.store.id(), &e);
                self.db
                    .warn(code::SETTLE_FAILED, Some(id), &detail, self.clock.now())?;
                Ok(false)
            }
        }
    }

    /// Replays `settle` for a closed attempt.
    pub(crate) async fn settle(&self, slot: &Slot, attempt: i64) -> Result<bool> {
        let attempt = self.db.attempt(attempt)?;
        let done = self
            .run_settle(slot, &attempt.offer_id, &attempt.recovery)
            .await?;
        if done {
            self.db.set_settled(attempt.id, self.clock.now())?;
        }
        Ok(done)
    }

    async fn retry_settle(&self, visit: &mut Visit<'_>, known: &StoredOffer) -> Result<Step> {
        let Some(attempt) = known.unsettled else {
            return Ok(Step::Next);
        };
        if !visit.retry_failed || self.db.count(code::SETTLE_FAILED, known)? > MAX_RETRIES {
            return Ok(Step::Next);
        }
        match self.session(visit).await? {
            Session::On => {
                self.settle(visit.slot, attempt).await?;
            }
            Session::Down => return Ok(Step::StoreDown),
            Session::Off { .. } | Session::Blocked(_) => {}
        }
        Ok(Step::Next)
    }

    // --- Recovery ---

    /// Concludes an attempt left open by a crash. False if a shutdown happens.
    async fn recover(&self) -> Result<bool> {
        let Some(open) = self.db.open_attempt()? else {
            return Ok(true);
        };
        let offer = self
            .db
            .offer(&open.offer_id)?
            .ok_or(DbError::Missing)?
            .offer;
        let slot = self
            .stores
            .get(&offer.store)
            .filter(|_| self.mode(offer.store) != StoreMode::Off);
        let lock = slot.and_then(|s| s.lock.try_lock().ok());
        let resumed = self
            .resume(slot.filter(|_| lock.is_some()), &offer, open)
            .await?;
        self.publish();
        Ok(resumed)
    }

    /// No `slot`: store disabled or busy. Conclude without contacting it, the next check will read
    /// ownership again.
    pub(crate) async fn resume(
        &self,
        slot: Option<&Slot>,
        offer: &Offer,
        open: Attempt,
    ) -> Result<bool> {
        if !open.clicked {
            let now = self.clock.now();
            self.db
                .finish_attempt(open.id, "interrupted", Next::Confirmed, false, None, now)?;
            return Ok(true);
        }
        if let Some(slot) = slot {
            return self.conclude(slot, offer, open, None).await;
        }
        let next = Next::Action(ActionReason::CheckPossession);
        let now = self.clock.now();
        self.db
            .finish_attempt(open.id, "unproven", next, false, None, now)?;
        Ok(true)
    }

    // --- Notifications ---

    /// One grouped announcement per kind and per check.
    fn tell(&self, available: &[OfferId]) -> Result<()> {
        let now = self.clock.now();
        let offers = self.db.take_available(available, now)?;
        if !offers.is_empty() {
            self.shell.notify(Notice::Available { offers });
        }
        let items = self.db.take_acquired(now)?;
        if !items.is_empty() && self.state().settings.notify_acquired {
            self.shell.notify(Notice::Acquired { items });
        }
        Ok(())
    }
}

pub(crate) fn ended(offer: &Offer, now: DateTime<Utc>) -> bool {
    offer.ends_at.is_some_and(|e| e <= now)
}

/// GamerPower is only a hint: its failure is not that of a store.
fn store_of(source: SourceId) -> Option<StoreId> {
    match source {
        SourceId::EpicFeed => Some(StoreId::Epic),
        SourceId::GogSections => Some(StoreId::Gog),
        SourceId::SteamSearch => Some(StoreId::Steam),
        SourceId::GamerPower => None,
    }
}

fn failure_of(error: &StoreError) -> FailureReason {
    match error {
        StoreError::Network => FailureReason::Network,
        StoreError::StoreChanged { .. } => FailureReason::StoreChanged,
        StoreError::Action(_)
        | StoreError::ClosedByUser
        | StoreError::LoginRefused
        | StoreError::Internal(_) => FailureReason::Internal,
    }
}

/// The messages of `StoreError` are constants: no page content.
fn describe(store: StoreId, error: &StoreError) -> String {
    format!("{}: {error}", store.as_str())
}
