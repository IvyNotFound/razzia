//! Shared state, main loop and snapshot for the UI.

use crate::{
    clock::{Clock, SystemClock},
    db::{Db, DbError, Next, StoredOffer},
    details::{Requests, Shelf},
    schedule::{Plan, STARTUP_DELAY, still_recent},
    update::UpdateState,
};
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{
    api::*,
    offer::*,
    policy::{CLICK_POLICY, ClickPolicy},
    store::*,
    update::Updater,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::sync::{Mutex as AsyncMutex, Notify, watch};

/// What production never changes, and what tests replace.
pub struct Config {
    pub clock: Arc<dyn Clock>,
    /// Application version: a change gives failed offers their retries back.
    pub version: String,
    /// Windows language, BCP 47 tag, for the game details. The user's setting comes first; empty
    /// means English.
    pub language: String,
    /// `None`: this program does not update itself, and nothing is searched for.
    pub updater: Option<Arc<dyn Updater>>,
    /// Invisible outside the crate: production always keeps [`CLICK_POLICY`].
    pub(crate) policy: ClickPolicy,
}

impl Config {
    pub fn new(version: impl Into<String>) -> Self {
        Self {
            clock: Arc::new(SystemClock),
            version: version.into(),
            language: String::new(),
            updater: None,
            policy: CLICK_POLICY,
        }
    }
}

/// Engine of razzia. Shared through `Arc` between the commands ([`AppApi`]) and [`Engine::run`].
pub struct Engine {
    pub(crate) db: Db,
    pub(crate) discovery: Arc<dyn Discovery>,
    pub(crate) stores: BTreeMap<StoreId, Slot>,
    pub(crate) shell: Arc<dyn Shell>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) policy: ClickPolicy,
    pub(crate) account: AccountId,
    pub(crate) language: String,
    pub(crate) requests: Requests,
    pub(crate) shelf: Shelf,
    state: Mutex<State>,
    pub(crate) wake: Notify,
    pub(crate) updater: Option<Arc<dyn Updater>>,
    pub(crate) version: String,
    /// Wakes the update search, as `wake` does for the checks.
    pub(crate) update_wake: Notify,
    pub(crate) stop: watch::Sender<bool>,
    /// Held while sending: snapshots arrive in order.
    published: Mutex<Option<AppSnapshot>>,
    looping: AsyncMutex<()>,
}

pub(crate) struct Slot {
    pub store: Arc<dyn Store>,
    /// One use of the store at a time: a check or a user window.
    pub lock: AsyncMutex<()>,
}

pub(crate) struct State {
    pub settings: Settings,
    pub paused: bool,
    pub online: bool,
    pub running: Option<Running>,
    pub claiming: bool,
    /// Requests waiting for the loop.
    pub manual: bool,
    pub full: bool,
    pub known: BTreeSet<StoreId>,
    pub hold_until: DateTime<Utc>,
    pub last_full: Option<DateTime<Utc>>,
    pub last_check_at: Option<DateTime<Utc>>,
    pub retry_at: Option<DateTime<Utc>>,
    /// Details still to load before the next check.
    pub sheets_left: u32,
    pub failures: u32,
    pub failing: BTreeSet<StoreId>,
    /// Stores with a window open for the user, and among them the logins.
    pub windows: BTreeSet<StoreId>,
    pub logins: BTreeSet<StoreId>,
    /// Stores skipped by a check because their window was open.
    pub deferred: BTreeSet<StoreId>,
    pub update: UpdateState,
}

#[derive(Clone, Copy)]
pub(crate) struct Running {
    pub manual: bool,
}

impl State {
    fn interval(&self) -> TimeDelta {
        TimeDelta::minutes(self.settings.check_interval_minutes.into())
    }

    fn phase(&self) -> Phase {
        let manual = self.manual || self.running.is_some_and(|r| r.manual);
        if self.paused && !manual {
            Phase::Paused
        } else if !self.online {
            Phase::Offline
        } else if self.claiming {
            Phase::Claiming
        } else if manual || self.running.is_some() {
            Phase::Checking
        } else {
            Phase::Idle
        }
    }
}

impl Engine {
    /// Opens the existing state. An attempt interrupted before its click is closed here; a clicked
    /// attempt is resumed at the first check, once the network is available.
    pub fn new(
        db: Db,
        discovery: Arc<dyn Discovery>,
        stores: Vec<Arc<dyn Store>>,
        shell: Arc<dyn Shell>,
        config: Config,
    ) -> Result<Self, ApiError> {
        let now = config.clock.now();
        tracing::info!(policy = %config.policy, "final click");
        db.info("click_policy", &config.policy.to_string(), now)?;
        if db.started(&config.version, now)? {
            // The new version may succeed where the old one failed: do not wait.
            db.set_last_full(None)?;
        }
        if let Some(open) = db.open_attempt()?
            && !open.clicked
        {
            db.finish_attempt(open.id, "interrupted", Next::Confirmed, false, None, now)?;
        }
        // Click whose effect is still to be read: its store is resumed even without a full check.
        let known = match db.open_attempt()? {
            Some(open) => (db.offer(&open.offer_id)?.into_iter())
                .map(|o| o.offer.store)
                .collect(),
            None => BTreeSet::new(),
        };
        let state = State {
            settings: db.settings()?,
            paused: db.paused()?,
            online: true,
            running: None,
            claiming: false,
            manual: false,
            full: false,
            known,
            hold_until: now + STARTUP_DELAY,
            last_full: still_recent(db.last_full()?, now),
            last_check_at: db.last_check_at()?,
            retry_at: None,
            sheets_left: 0,
            failures: 0,
            failing: BTreeSet::new(),
            windows: BTreeSet::new(),
            logins: BTreeSet::new(),
            deferred: BTreeSet::new(),
            update: UpdateState::new(now + STARTUP_DELAY),
        };
        let shelf = Shelf::new(db.sheets()?);
        let slot = |store: Arc<dyn Store>| Slot {
            store,
            lock: AsyncMutex::new(()),
        };
        Ok(Self {
            db,
            discovery,
            stores: stores.into_iter().map(|s| (s.id(), slot(s))).collect(),
            shell,
            clock: config.clock,
            policy: config.policy,
            account: AccountId::default(),
            language: config.language,
            requests: Requests::default(),
            shelf,
            state: Mutex::new(state),
            wake: Notify::new(),
            updater: config.updater,
            version: config.version,
            update_wake: Notify::new(),
            stop: watch::Sender::new(false),
            published: Mutex::new(None),
            looping: AsyncMutex::new(()),
        })
    }

    /// Main loop, to be started once. Ends after [`SystemSignal::Shutdown`]. At rest, it sleeps
    /// until the next deadline or a signal.
    pub async fn run(&self) {
        let Ok(_only) = self.looping.try_lock() else {
            return;
        };
        self.publish();
        self.tell_installed();
        tokio::join!(self.run_checks(), self.watch_updates());
    }

    async fn run_checks(&self) {
        while !self.stopping() {
            if self.state().update.blocks() {
                self.wake.notified().await;
                continue;
            }
            let now = self.clock.now();
            let next = match self.db.offers() {
                Ok(offers) => self.plan(now, &offers).next(),
                Err(e) => {
                    tracing::error!("scheduling without the announced offers: {e}");
                    self.plan(now, &[]).next()
                }
            };
            match next {
                Some((at, job)) if at <= now => self.check(job).await,
                Some((at, _)) => {
                    let wait = (at - now).to_std().unwrap_or_default();
                    tokio::select! {
                        () = self.wake.notified() => {}
                        () = tokio::time::sleep(wait.max(Duration::from_millis(1))) => {}
                        // Dropped as soon as a check is due: never during a claim.
                        () = self.load_next_sheet(), if self.state().sheets_left > 0 => {}
                    }
                }
                None => self.wake.notified().await,
            }
        }
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn stopping(&self) -> bool {
        *self.stop.borrow()
    }

    pub(crate) fn mode(&self, store: StoreId) -> StoreMode {
        self.state().settings.modes.get(store)
    }

    /// True when the running check must stop at the next step.
    pub(crate) fn cancelled(&self) -> bool {
        let s = self.state();
        self.stopping() || !s.online || (s.paused && !s.running.is_some_and(|r| r.manual))
    }

    /// Conditions of a claim other than the proof that it is free. Read again by the guard just
    /// before the click.
    pub(crate) fn may_claim(&self, offer: &Offer) -> bool {
        let s = self.state();
        !self.stopping()
            && offer.kind != OfferKind::Mystery
            && wanted(&s.settings, offer)
            && s.online
            && !s.paused
            // Before the first run is over, the user has not chosen their modes yet.
            && s.settings.onboarding_done
            && s.settings.modes.get(offer.store) == StoreMode::Auto
    }

    fn plan(&self, now: DateTime<Utc>, offers: &[StoredOffer]) -> Plan {
        let s = self.state();
        Plan {
            now,
            online: s.online,
            paused: s.paused,
            manual: s.manual,
            full_requested: s.full,
            known_requested: !s.known.is_empty(),
            hold_until: s.hold_until,
            last_full: s.last_full,
            interval: s.interval(),
            retry_at: s.retry_at,
            starts: offers
                .iter()
                .filter(|o| {
                    o.state != OfferState::Expired && !o.dismissed && wanted(&s.settings, &o.offer)
                })
                .filter_map(|o| o.offer.starts_at)
                .collect(),
        }
    }

    pub(crate) fn snapshot(&self) -> Result<AppSnapshot, DbError> {
        let now = self.clock.now();
        let offers = self.db.offers()?;
        let mut accounts = vec![];
        for store in StoreId::ALL {
            let (state, checked_at) = self
                .db
                .account(store)?
                .unwrap_or((AccountState::Disconnected, None));
            accounts.push((store, state, checked_at));
        }
        let mut clients = StoreId::ALL.to_vec();
        clients.retain(|store| self.shell.client_installed(*store));
        let next_check_at = self.plan(now, &offers).next().map(|(at, _)| at);

        let s = self.state();
        let shown = |o: &&StoredOffer| !o.dismissed && wanted(&s.settings, &o.offer);
        let shown_view = |o: &StoredOffer| view(o, self.shelf.genres(&o.offer.id));
        let upcoming = |o: &StoredOffer| o.offer.starts_at.is_some_and(|at| at > now);
        let mut current: Vec<_> = offers
            .iter()
            .filter(shown)
            .filter(|o| {
                let live = o.state != OfferState::Expired && o.offer.is_live(now);
                live || outlives_its_offer(o)
            })
            .map(shown_view)
            .collect();
        current.sort_by_key(|o| (o.ends_at.is_none(), o.ends_at));
        let mut later: Vec<_> = offers
            .iter()
            .filter(shown)
            .filter(|o| o.state != OfferState::Expired && upcoming(o) && !outlives_its_offer(o))
            .map(shown_view)
            .collect();
        later.sort_by_key(|o| o.starts_at);
        Ok(AppSnapshot {
            phase: s.phase(),
            last_check_at: s.last_check_at,
            next_check_at,
            failing_stores: s.failing.iter().copied().collect(),
            current,
            upcoming: later,
            accounts: accounts
                .into_iter()
                .map(|(store, state, checked_at)| AccountView {
                    store,
                    state,
                    checked_at,
                    busy: s.logins.contains(&store),
                })
                .collect(),
            clients,
            settings: s.settings.clone(),
            update: self.update_view(&s.update),
            dry_run: self.policy.dry_run(),
        })
    }

    /// Notifies the UI if something changed. `Shell::snapshot_changed` must not call the engine
    /// back synchronously.
    pub(crate) fn publish(&self) {
        self.send(false);
    }

    /// Even if the snapshot is identical: the history changed, and is not part of it.
    pub(crate) fn publish_anyway(&self) {
        self.send(true);
    }

    fn send(&self, anyway: bool) {
        let mut last = self.published.lock().unwrap_or_else(|e| e.into_inner());
        match self.snapshot() {
            Ok(snapshot) if anyway || last.as_ref() != Some(&snapshot) => {
                self.shell.snapshot_changed(&snapshot);
                *last = Some(snapshot);
            }
            Ok(_) => {}
            Err(e) => tracing::error!("snapshot unavailable: {e}"),
        }
    }
}

/// The user wants to see this offer: active store, and DLC only if they included them.
pub(crate) fn wanted(settings: &Settings, offer: &Offer) -> bool {
    let dlc = settings.include_dlc && offer.store.offers_dlc();
    settings.modes.get(offer.store) != StoreMode::Off && (offer.kind != OfferKind::Dlc || dlc)
}

/// Stays visible after the offer ends: ownership or marketing still to be settled.
fn outlives_its_offer(o: &StoredOffer) -> bool {
    (o.state == OfferState::ActionRequired && o.clicked) || marketing_left(o)
}

/// Acquired game, but `settle` failed. The stored state stays `acquired`, and the UI shows the
/// action to take.
pub(crate) fn marketing_left(o: &StoredOffer) -> bool {
    o.state == OfferState::Acquired && o.unsettled.is_some()
}

fn view(o: &StoredOffer, genre_codes: Vec<Genre>) -> OfferView {
    let (state, action) = if marketing_left(o) {
        (
            OfferState::ActionRequired,
            Some(ActionReason::MarketingOptOut),
        )
    } else {
        (o.state, o.action)
    };
    let offer = &o.offer;
    OfferView {
        id: offer.id.clone(),
        store: offer.store,
        kind: offer.kind,
        title: offer.title.clone(),
        base_game: offer.base_game.clone(),
        cover_url: offer.cover_url.clone(),
        original_price: offer.original_price.clone(),
        starts_at: offer.starts_at,
        ends_at: offer.ends_at,
        genre_codes,
        declared: o.declared,
        state,
        action,
        failure: o.failure,
    }
}
