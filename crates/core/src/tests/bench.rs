use crate::{Clock, Config, Db, Engine, Humble};
use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{
    api::*, humble::*, offer::*, policy::ClickPolicy, proof::FreeProof, site::SiteId, store::*,
};
use razzia_fakes::{Call, FakeDiscovery, FakeStore, Script, humble::FakeHumble, scenario};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{sync::Notify, task::JoinHandle, time::Instant};

/// Suit le temps simulé de tokio. `jump` avance l'heure seule, comme une mise en veille.
pub struct TestClock {
    base: DateTime<Utc>,
    start: Instant,
    jump: Mutex<TimeDelta>,
}

impl TestClock {
    pub fn jump(&self, by: TimeDelta) {
        *self.jump.lock().unwrap() += by;
    }
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        self.base + TimeDelta::from_std(self.start.elapsed()).unwrap() + *self.jump.lock().unwrap()
    }
}

pub struct Recorder {
    pub notices: Mutex<Vec<Notice>>,
    pub phases: Mutex<Vec<Phase>>,
    pub autostart: Mutex<Option<bool>>,
    /// Faux : le presse-papiers refuse.
    pub clipboard: Mutex<Result<Vec<String>, ()>>,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            notices: Mutex::default(),
            phases: Mutex::default(),
            autostart: Mutex::default(),
            clipboard: Mutex::new(Ok(vec![])),
        }
    }
}

impl Recorder {
    pub fn notices(&self) -> Vec<Notice> {
        self.notices.lock().unwrap().clone()
    }

    pub fn saw(&self, phase: Phase) -> bool {
        self.phases.lock().unwrap().contains(&phase)
    }
}

impl Shell for Recorder {
    fn snapshot_changed(&self, s: &AppSnapshot) {
        for o in s.current.iter().chain(&s.upcoming) {
            let (action, failed) = (OfferState::ActionRequired, OfferState::Failed);
            assert_eq!(o.action.is_some(), o.state == action, "{o:?}");
            assert_eq!(o.failure.is_some(), o.state == failed, "{o:?}");
        }
        self.phases.lock().unwrap().push(s.phase);
    }

    fn notify(&self, notice: Notice) {
        self.notices.lock().unwrap().push(notice);
    }

    fn set_autostart(&self, enabled: bool) {
        *self.autostart.lock().unwrap() = Some(enabled);
    }

    fn copy_key(&self, key: &Revealed) -> bool {
        match self.clipboard.lock().unwrap().as_mut() {
            Ok(copies) => {
                copies.push(key.expose().into());
                true
            }
            Err(()) => false,
        }
    }
}

#[derive(Default)]
pub struct CountingDiscovery {
    pub inner: FakeDiscovery,
    pub searches: AtomicUsize,
}

#[async_trait]
impl Discovery for CountingDiscovery {
    async fn discover(&self, now: DateTime<Utc>, stores: &[StoreId]) -> DiscoveryReport {
        self.searches.fetch_add(1, Ordering::Relaxed);
        self.inner.discover(now, stores).await
    }

    async fn confirm(&self, offer: &Offer, now: DateTime<Utc>) -> Result<Confirmation, StoreError> {
        self.inner.confirm(offer, now).await
    }

    async fn details(&self, offer: &Offer, language: &str) -> Result<GameDetails, StoreError> {
        self.inner.details(offer, language).await
    }
}

/// Étapes d'une tentative où le processus peut mourir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Point {
    Session,
    OwnsBeforeClaim,
    ClaimStarted,
    RecoverySaved,
    BeforePermit,
    /// Clic enregistré en base, mais pas encore effectué.
    PermitGiven,
    /// Clic effectué, réponse jamais reçue.
    Clicked,
    OwnsAfterClick,
    BeforeSettle,
    AfterSettle,
}

type Hook = Box<dyn FnMut() + Send>;

/// `FakeStore` qui peut se figer à une étape, ou exécuter un geste juste avant le permis.
pub struct Probe {
    pub fake: FakeStore,
    hang: Mutex<Option<Point>>,
    reached: Notify,
    before_permit: Mutex<Option<Hook>>,
    /// Relectures après le clic qui ne voient pas encore le jeu.
    pub late_reads: AtomicUsize,
}

impl Probe {
    fn new(id: StoreId, script: Script) -> Self {
        Self {
            fake: FakeStore::new(id, script),
            hang: Mutex::new(None),
            reached: Notify::new(),
            before_permit: Mutex::new(None),
            late_reads: AtomicUsize::new(0),
        }
    }

    pub fn hang_at(&self, point: Option<Point>) {
        *self.hang.lock().unwrap() = point;
    }

    pub async fn reached(&self) {
        self.reached.notified().await;
    }

    pub fn before_permit(&self, hook: impl FnMut() + Send + 'static) {
        *self.before_permit.lock().unwrap() = Some(Box::new(hook));
    }

    pub fn count(&self, call: Call) -> usize {
        self.fake.calls().iter().filter(|c| **c == call).count()
    }

    async fn pass(&self, point: Point) {
        if *self.hang.lock().unwrap() == Some(point) {
            self.reached.notify_one();
            std::future::pending::<()>().await;
        }
    }
}

struct ProbeGuard<'a> {
    probe: &'a Probe,
    inner: &'a dyn ClaimGuard,
}

#[async_trait]
impl ClaimGuard for ProbeGuard<'_> {
    async fn authorize_final_click(&self, proof: &FreeProof) -> Result<FinalClickPermit, Refusal> {
        self.probe.pass(Point::BeforePermit).await;
        if let Some(hook) = self.probe.before_permit.lock().unwrap().as_mut() {
            hook();
        }
        let permit = self.inner.authorize_final_click(proof).await?;
        self.probe.pass(Point::PermitGiven).await;
        Ok(permit)
    }

    async fn save_recovery(&self, data: &RecoveryData) -> Result<(), Refusal> {
        self.inner.save_recovery(data).await?;
        self.probe.pass(Point::RecoverySaved).await;
        Ok(())
    }
}

#[async_trait]
impl Store for Probe {
    fn id(&self) -> StoreId {
        self.fake.id()
    }

    async fn session(&self, a: &AccountId) -> Result<SessionStatus, StoreError> {
        self.pass(Point::Session).await;
        self.fake.session(a).await
    }

    async fn login(&self, a: &AccountId) -> Result<SessionStatus, StoreError> {
        self.fake.login(a).await
    }

    async fn logout(&self, a: &AccountId) -> Result<(), StoreError> {
        self.fake.logout(a).await
    }

    async fn inspect(&self, a: &AccountId, o: &Offer) -> Result<Confirmation, StoreError> {
        self.fake.inspect(a, o).await
    }

    async fn owns(&self, a: &AccountId, o: &Offer) -> Result<Ownership, StoreError> {
        let clicked = self.fake.final_clicks() > 0;
        self.pass(if clicked {
            Point::OwnsAfterClick
        } else {
            Point::OwnsBeforeClaim
        })
        .await;
        let seen = self.fake.owns(a, o).await;
        let late = self.late_reads.load(Ordering::Relaxed);
        if clicked && late > 0 {
            self.late_reads.store(late - 1, Ordering::Relaxed);
            return Ok(Ownership::NotOwned);
        }
        seen
    }

    async fn claim(
        &self,
        a: &AccountId,
        o: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError> {
        self.pass(Point::ClaimStarted).await;
        let guard = ProbeGuard {
            probe: self,
            inner: guard,
        };
        let out = self.fake.claim(a, o, &guard).await;
        self.pass(Point::Clicked).await;
        out
    }

    async fn settle(&self, a: &AccountId, d: &RecoveryData) -> Result<(), StoreError> {
        self.pass(Point::BeforeSettle).await;
        let out = self.fake.settle(a, d).await;
        self.pass(Point::AfterSettle).await;
        out
    }

    async fn open_for_user(
        &self,
        a: &AccountId,
        o: Option<&Offer>,
        r: Option<ActionReason>,
    ) -> Result<(), StoreError> {
        self.fake.open_for_user(a, o, r).await
    }
}

/// Le monde extérieur : il survit à un crash du moteur.
pub struct World {
    pub epic: Arc<Probe>,
    pub gog: Arc<Probe>,
    pub steam: Arc<Probe>,
    pub discovery: Arc<CountingDiscovery>,
    pub shell: Arc<Recorder>,
    pub clock: Arc<TestClock>,
    pub policy: ClickPolicy,
    pub version: &'static str,
    /// Langue de Windows.
    pub language: &'static str,
    pub humble: Arc<FakeHumble>,
    /// Pages d'activation de Steam, GOG et Battle.net.
    pub activations: [Arc<FakeHumble>; 3],
}

impl World {
    pub fn new() -> Self {
        let probe = |id| Arc::new(Probe::new(id, Script::default()));
        Self {
            epic: probe(StoreId::Epic),
            gog: probe(StoreId::Gog),
            steam: probe(StoreId::Steam),
            discovery: Arc::default(),
            shell: Arc::default(),
            clock: Arc::new(TestClock {
                base: Utc::now(),
                start: Instant::now(),
                jump: Mutex::new(TimeDelta::zero()),
            }),
            policy: ClickPolicy::Tous,
            version: "1",
            language: "fr-FR",
            humble: Arc::new(FakeHumble::new(SiteId::Humble)),
            activations: [SiteId::Steam, SiteId::Gog, SiteId::BattleNet]
                .map(|site| Arc::new(FakeHumble::new(site))),
        }
    }

    /// Offre de dix jours : assez pour plusieurs contrôles.
    pub fn offer(&self, store: StoreId, product_ref: &str) -> Offer {
        Offer {
            ends_at: Some(self.clock.now() + TimeDelta::days(10)),
            ..scenario::offer(store, product_ref)
        }
    }

    pub fn publish(&self, offers: impl Into<Vec<Offer>>) {
        self.discovery.inner.report.lock().unwrap().offers = offers.into();
    }

    pub fn sources_fail(&self, failures: Vec<SourceFailure>) {
        self.discovery.inner.report.lock().unwrap().failures = failures;
    }

    pub fn searches(&self) -> usize {
        self.discovery.searches.load(Ordering::Relaxed)
    }

    pub fn stores(&self) -> [&Arc<Probe>; 3] {
        [&self.epic, &self.gog, &self.steam]
    }

    pub fn clicks(&self) -> usize {
        self.stores().iter().map(|s| s.fake.final_clicks()).sum()
    }

    pub fn engine(&self, db: Db) -> Arc<Engine> {
        let stores = self.stores().map(|s| s.clone() as Arc<dyn Store>).into();
        let config = Config {
            clock: self.clock.clone(),
            policy: self.policy,
            version: self.version.into(),
            language: self.language.into(),
            humble: Some(Humble {
                library: self.humble.clone(),
                activations: (self.activations.iter())
                    .map(|a| a.clone() as Arc<dyn Activation>)
                    .collect(),
            }),
        };
        let engine = Engine::new(
            db,
            self.discovery.clone(),
            stores,
            self.shell.clone(),
            config,
        );
        Arc::new(engine.unwrap())
    }

    /// Premier lancement terminé, boucle démarrée.
    pub fn start(self) -> Bench {
        self.start_with(|_| ())
    }

    pub fn start_with(self, edit: impl FnOnce(&mut Settings)) -> Bench {
        let db = Db::open_in_memory().unwrap();
        db.save_settings(&settings(edit)).unwrap();
        let engine = self.engine(db);
        Bench {
            task: spawn(&engine),
            engine,
            world: self,
        }
    }
}

pub fn settings(edit: impl FnOnce(&mut Settings)) -> Settings {
    let mut settings = Settings {
        onboarding_done: true,
        ..Settings::default()
    };
    edit(&mut settings);
    settings
}

pub fn spawn(engine: &Arc<Engine>) -> JoinHandle<()> {
    let engine = engine.clone();
    tokio::spawn(async move { engine.run().await })
}

pub struct Bench {
    pub world: World,
    pub engine: Arc<Engine>,
    pub task: JoinHandle<()>,
}

impl std::ops::Deref for Bench {
    type Target = World;
    fn deref(&self) -> &World {
        &self.world
    }
}

impl Bench {
    /// Laisse passer le premier contrôle, relectures après clic comprises.
    pub async fn first_check(&self) {
        minutes(8).await;
    }

    /// Laisse passer un contrôle normal.
    pub async fn next_check(&self) {
        minutes(6 * 60 + 3).await;
    }

    pub async fn snapshot(&self) -> AppSnapshot {
        self.engine.get_snapshot().await.unwrap()
    }

    pub fn state(
        &self,
        offer: &Offer,
    ) -> (OfferState, Option<ActionReason>, Option<FailureReason>) {
        let stored = self.engine.db.offer(&offer.id).unwrap().unwrap();
        (stored.state, stored.action, stored.failure)
    }

    pub async fn acquired(&self) -> Vec<OfferId> {
        let history = self.engine.get_history().await.unwrap();
        history.items.into_iter().map(|i| i.id).collect()
    }
}

pub fn state(state: OfferState) -> (OfferState, Option<ActionReason>, Option<FailureReason>) {
    (state, None, None)
}

pub fn action(reason: ActionReason) -> (OfferState, Option<ActionReason>, Option<FailureReason>) {
    (OfferState::ActionRequired, Some(reason), None)
}

pub fn failed(reason: FailureReason) -> (OfferState, Option<ActionReason>, Option<FailureReason>) {
    (OfferState::Failed, None, Some(reason))
}

/// Temps simulé : aucune attente réelle.
pub async fn minutes(n: u64) {
    tokio::time::sleep(Duration::from_secs(60 * n)).await;
}

/// Dossier des bases d'un test.
pub struct TempDb(PathBuf);

impl TempDb {
    pub fn open(&self, name: &str) -> Db {
        Db::open(&self.0.join(format!("{name}.db"))).unwrap()
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let removed = fs::remove_dir_all(&self.0);
        if !std::thread::panicking() {
            removed.unwrap();
        }
    }
}

/// Test sur disque, en temps simulé. Le dossier est supprimé après le runtime, donc après les
/// tâches qui tiennent encore la base : Windows refuse de supprimer un fichier ouvert.
pub fn on_disk(name: &str, test: impl AsyncFnOnce(&TempDb)) {
    let dir = std::env::temp_dir().join(format!("razzia-core-{}-{name}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = TempDb(dir);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    runtime.block_on(test(&file));
}
