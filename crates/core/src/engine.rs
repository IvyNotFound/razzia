//! État partagé, boucle principale et instantané pour l'interface.

use crate::{
    clock::{Clock, SystemClock},
    db::{Db, DbError, Next, StoredOffer},
    details::Requests,
    humble::{Desk, Humble},
    schedule::{Plan, STARTUP_DELAY},
};
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{
    api::*,
    offer::*,
    policy::{CLICK_POLICY, ClickPolicy},
    store::*,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::sync::{Mutex as AsyncMutex, Notify, watch};

/// Ce que la production ne change jamais, et que les tests remplacent.
pub struct Config {
    pub clock: Arc<dyn Clock>,
    /// Version de l'application : un changement rend leurs tentatives aux offres en échec.
    pub version: String,
    /// Langue de Windows, étiquette BCP 47, pour les fiches des jeux. Le réglage de l'utilisateur
    /// passe avant ; vide, c'est l'anglais.
    pub language: String,
    /// `None` : les commandes Humble rendent `Internal`.
    pub humble: Option<Humble>,
    /// Invisible hors du crate : la production garde toujours [`CLICK_POLICY`].
    pub(crate) policy: ClickPolicy,
}

impl Config {
    pub fn new(version: impl Into<String>) -> Self {
        Self {
            clock: Arc::new(SystemClock),
            version: version.into(),
            language: String::new(),
            humble: None,
            policy: CLICK_POLICY,
        }
    }
}

/// Moteur de razzia. Partagé par `Arc` entre les commandes ([`AppApi`]) et [`Engine::run`].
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
    pub(crate) humble: Desk,
    state: Mutex<State>,
    pub(crate) wake: Notify,
    pub(crate) stop: watch::Sender<bool>,
    /// Tenu pendant l'envoi : les instantanés arrivent dans l'ordre.
    published: Mutex<Option<AppSnapshot>>,
    looping: AsyncMutex<()>,
}

pub(crate) struct Slot {
    pub store: Arc<dyn Store>,
    /// Un seul usage de la boutique à la fois : contrôle ou fenêtre de l'utilisateur.
    pub lock: AsyncMutex<()>,
}

pub(crate) struct State {
    pub settings: Settings,
    pub paused: bool,
    pub online: bool,
    pub running: Option<Running>,
    pub claiming: bool,
    /// Demandes en attente de la boucle.
    pub manual: bool,
    pub full: bool,
    pub known: BTreeSet<StoreId>,
    pub hold_until: DateTime<Utc>,
    pub last_full: Option<DateTime<Utc>>,
    pub last_check_at: Option<DateTime<Utc>>,
    pub retry_at: Option<DateTime<Utc>>,
    pub failures: u32,
    pub failing: BTreeSet<StoreId>,
    /// Boutiques avec une fenêtre ouverte pour l'utilisateur, et parmi elles les connexions.
    pub windows: BTreeSet<StoreId>,
    pub logins: BTreeSet<StoreId>,
    /// Boutiques sautées par un contrôle parce que leur fenêtre était ouverte.
    pub deferred: BTreeSet<StoreId>,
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
    /// Ouvre l'état existant. Une tentative interrompue avant son clic est close ici ; une
    /// tentative cliquée est reprise au premier contrôle, une fois le réseau disponible.
    pub fn new(
        db: Db,
        discovery: Arc<dyn Discovery>,
        stores: Vec<Arc<dyn Store>>,
        shell: Arc<dyn Shell>,
        config: Config,
    ) -> Result<Self, ApiError> {
        let now = config.clock.now();
        tracing::info!(politique = %config.policy, "clic final");
        db.info("click_policy", &config.policy.to_string(), now)?;
        db.started(&config.version, now)?;
        if let Some(open) = db.open_attempt()?
            && !open.clicked
        {
            db.finish_attempt(open.id, "interrupted", Next::Confirmed, false, None, now)?;
        }
        let state = State {
            settings: db.settings()?,
            paused: db.paused()?,
            online: true,
            running: None,
            claiming: false,
            manual: false,
            full: false,
            known: BTreeSet::new(),
            hold_until: now + STARTUP_DELAY,
            last_full: None,
            last_check_at: db.last_check_at()?,
            retry_at: None,
            failures: 0,
            failing: BTreeSet::new(),
            windows: BTreeSet::new(),
            logins: BTreeSet::new(),
            deferred: BTreeSet::new(),
        };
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
            humble: Desk::new(config.humble),
            state: Mutex::new(state),
            wake: Notify::new(),
            stop: watch::Sender::new(false),
            published: Mutex::new(None),
            looping: AsyncMutex::new(()),
        })
    }

    /// Boucle principale, à lancer une fois. Se termine après [`SystemSignal::Shutdown`].
    /// Au repos, elle dort jusqu'à la prochaine échéance ou un signal.
    pub async fn run(&self) {
        let Ok(_only) = self.looping.try_lock() else {
            return;
        };
        self.publish();
        while !self.stopping() {
            let now = self.clock.now();
            let next = match self.db.offers() {
                Ok(offers) => self.plan(now, &offers).next(),
                Err(e) => {
                    tracing::error!("planification sans les offres annoncées : {e}");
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
        used_mode(&self.state().settings, store)
    }

    /// Vrai quand le contrôle en cours doit s'arrêter à la prochaine étape.
    pub(crate) fn cancelled(&self) -> bool {
        let s = self.state();
        self.stopping() || !s.online || (s.paused && !s.running.is_some_and(|r| r.manual))
    }

    /// Conditions d'un ajout hors preuve de gratuité. Relu par le garde juste avant le clic.
    pub(crate) fn may_claim(&self, store: StoreId) -> bool {
        let s = self.state();
        !self.stopping()
            && s.online
            && !s.paused
            // Avant la fin du premier lancement, l'utilisateur n'a pas encore choisi ses modes.
            && s.settings.onboarding_done
            && used_mode(&s.settings, store) == StoreMode::Auto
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
                    o.state != OfferState::Expired
                        && s.settings.modes.get(o.offer.store) != StoreMode::Off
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
        let extra = self.extra_accounts()?;
        let humble = self.humble_status();
        let next_check_at = self.plan(now, &offers).next().map(|(at, _)| at);

        let s = self.state();
        let shown = |o: &&StoredOffer| s.settings.modes.get(o.offer.store) != StoreMode::Off;
        let upcoming = |o: &StoredOffer| o.offer.starts_at.is_some_and(|at| at > now);
        let mut current: Vec<_> = offers
            .iter()
            .filter(shown)
            .filter(|o| {
                let live = o.state != OfferState::Expired && o.offer.is_live(now);
                live || outlives_its_offer(o)
            })
            .map(view)
            .collect();
        current.sort_by_key(|o| (o.ends_at.is_none(), o.ends_at));
        let mut later: Vec<_> = offers
            .iter()
            .filter(shown)
            .filter(|o| o.state != OfferState::Expired && upcoming(o) && !outlives_its_offer(o))
            .map(view)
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
                    site: store.into(),
                    state,
                    checked_at,
                    busy: s.logins.contains(&store),
                })
                .chain(extra)
                .collect(),
            humble,
            settings: s.settings.clone(),
            dry_run: self.policy.dry_run(),
        })
    }

    /// Prévient l'interface si quelque chose a changé. `Shell::snapshot_changed` ne doit pas
    /// rappeler le moteur de façon synchrone.
    pub(crate) fn publish(&self) {
        let mut last = self.published.lock().unwrap_or_else(|e| e.into_inner());
        match self.snapshot() {
            Ok(snapshot) if last.as_ref() != Some(&snapshot) => {
                self.shell.snapshot_changed(&snapshot);
                *last = Some(snapshot);
            }
            Ok(_) => {}
            Err(e) => tracing::error!("instantané indisponible : {e}"),
        }
    }
}

/// Le réglage, borné par ce que la boutique permet. Tout ajout passe par ici.
fn used_mode(settings: &Settings, store: StoreId) -> StoreMode {
    match settings.modes.get(store) {
        StoreMode::Auto if !store.allows_auto() => StoreMode::Notify,
        mode => mode,
    }
}

/// Reste affichée après la fin de l'offre : possession ou marketing encore à régler.
fn outlives_its_offer(o: &StoredOffer) -> bool {
    (o.state == OfferState::ActionRequired && o.clicked) || marketing_left(o)
}

/// Jeu acquis, mais `settle` a échoué. L'état en base reste `acquired`, et l'interface montre
/// l'action à faire.
pub(crate) fn marketing_left(o: &StoredOffer) -> bool {
    o.state == OfferState::Acquired && o.unsettled.is_some()
}

fn view(o: &StoredOffer) -> OfferView {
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
        cover_url: offer.cover_url.clone(),
        original_price: offer.original_price.clone(),
        starts_at: offer.starts_at,
        ends_at: offer.ends_at,
        state,
        action,
        failure: o.failure,
    }
}
