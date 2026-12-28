//! Un contrôle : reprise, recherche, puis chaque offre jusqu'à sa conclusion.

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

/// Une offre en échec est retentée trois fois au plus, à raison d'une par contrôle. Au-delà, un
/// contrôle manuel la retente une fois, et une nouvelle version remet le compte à zéro.
const MAX_RETRIES: i64 = 3;
/// Sans date de fin, une offre est finie après autant d'absences de suite dans la recherche.
const MISSING_REPORTS: i64 = 2;
/// Filet de sécurité : un connecteur bloqué ne doit pas figer l'application. Les fenêtres
/// ouvertes pour l'utilisateur n'ont pas de limite.
const STORE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Secondes entre deux relectures, soit 5 s, 15 s, 45 s, 2 min et 5 min après le clic : GOG a mis
/// environ une minute à lister un jeu dont la commande existait déjà.
const POSSESSION_DELAYS: [u64; 5] = [5, 10, 30, 75, 180];

type Result<T, E = DbError> = std::result::Result<T, E>;

pub(crate) async fn bounded<T>(
    call: impl Future<Output = Result<T, StoreError>>,
) -> Result<T, StoreError> {
    tokio::time::timeout(STORE_TIMEOUT, call)
        .await
        .unwrap_or(Err(StoreError::Internal("délai dépassé")))
}

/// Ce qu'un contrôle accumule.
#[derive(Default)]
struct Outcome {
    failing: BTreeSet<StoreId>,
    available: Vec<OfferId>,
}

/// Passage chez une boutique. La session n'est lue qu'une fois, et seulement si une offre
/// en a besoin.
struct Visit<'a> {
    slot: &'a Slot,
    store: StoreId,
    mode: StoreMode,
    /// Les échecs ne sont retentés qu'aux contrôles complets, pas aux reprises rapprochées.
    retry_failed: bool,
    /// Demandé par l'utilisateur.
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
        // Une mise à jour vient de commencer : le contrôle attendra.
        let Some(targets) = self.start(job) else {
            return;
        };
        self.publish();
        let mut out = Outcome::default();
        // Coupé en route, par un arrêt brutal aussi, il sera refait au prochain démarrage.
        if job == Job::Full {
            self.note_full(None);
        }
        let result = self.work(job, &targets, &mut out).await;
        let broken = result.is_err();
        let complete = match result {
            Ok(complete) => complete,
            Err(e) => {
                tracing::error!("contrôle interrompu : {e}");
                true
            }
        };
        if let Err(e) = self.tell(&out.available) {
            tracing::error!("notifications perdues : {e}");
        }
        self.finish(job, targets, out.failing, complete);
        if broken {
            self.note_full(None);
        }
        self.publish();
    }

    /// `None` si une mise à jour a pris la place.
    fn start(&self, job: Job) -> Option<BTreeSet<StoreId>> {
        let now = self.clock.now();
        let mut s = self.state();
        if s.update.blocks() {
            return None;
        }
        s.running = Some(Running {
            // Seul un contrôle complet répond à la demande : sinon elle reste en attente.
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

    /// Ce que le prochain démarrage saura du dernier contrôle complet.
    pub(crate) fn note_full(&self, at: Option<DateTime<Utc>>) {
        if let Err(e) = self.db.set_last_full(at) {
            tracing::error!("contrôle complet non noté : {e}");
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
            // Coupé par une pause ou le réseau : à refaire dès que possible.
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
        // Une reprise réussie refait la recherche et les boutiques en panne : elle complète le
        // contrôle complet qui avait échoué.
        if !failed && job != Job::Known {
            s.sheets_left = SHEETS_PER_CHECK;
            let last = s.last_full.filter(|_| !s.full);
            drop(s);
            self.note_full(last);
        }
    }

    /// Faux si le contrôle a été coupé avant la fin.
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

    // --- Recherche ---

    /// Enregistre ce que la recherche a trouvé. Renvoie les boutiques injoignables, dont les
    /// offres attendront : un réseau coupé ne doit pas user leurs nouvelles tentatives.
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
            // L'identifiant porte le dédoublonnage : une offre incohérente est ignorée.
            if !enabled.contains(&offer.store)
                || offer.id != OfferId::new(offer.store, &offer.product_ref)
                || (offer.kind == OfferKind::Dlc && !offer.store.offers_dlc())
            {
                continue;
            }
            seen.insert(&offer.id);
            // Un DLC non voulu reste inconnu. Déjà en base, il est tenu à jour, mais caché.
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
            // Une offre datée et en cours reste : `confirm` tranchera. Les autres n'ont plus
            // rien pour les retenir.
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
                    .warn(code::MISSING, Some(&offer.id), "absente", now)?;
                if !self.gone(&known)? {
                    continue;
                }
            }
            // Après un clic, `recheck` relit d'abord la possession.
            if !known.clicked {
                self.db
                    .transition(&offer.id, Next::Expired, Some("disparue"), now)?;
            }
        }
        Ok(unreachable)
    }

    /// Offre sans date de fin que la recherche ne trouve plus.
    fn gone(&self, known: &StoredOffer) -> Result<bool> {
        Ok(
            known.offer.ends_at.is_none()
                && self.db.count(code::MISSING, known)? >= MISSING_REPORTS,
        )
    }

    // --- Boutique ---

    /// Faux si le contrôle a été coupé.
    async fn visit(&self, job: Job, store: StoreId, out: &mut Outcome) -> Result<bool> {
        let Some(slot) = self.stores.get(&store) else {
            return Ok(true);
        };
        let _lock = match slot.lock.try_lock() {
            Ok(lock) => lock,
            // Sa fenêtre peut rester ouverte longtemps : repasser à sa fermeture.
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
        // DLC que l'utilisateur ne veut plus. Un clic déjà fait reste suivi jusqu'à sa preuve.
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
            // `already_owned` aussi : un clic non prouvé, puis déclaré par l'utilisateur, a pu
            // activer le marketing.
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
            // Une webview par inspection : à la première détection, puis juste avant l'ajout.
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
                        // Jamais lue : elle attend la connexion, annoncée pour la boutique.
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
                let detail = Some("confirmation incohérente");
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

    /// Offre confirmée que razzia n'ajoutera pas lui-même : demander ou signaler.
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
            // Mode notification, ou compte jamais connecté : signaler suffit.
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

    /// La boutique dit « non connecté ». Vrai si le compte l'était : la session a expiré.
    /// Une seule notification par expiration, quel que soit le nombre d'offres touchées.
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
                // En mode notification, l'utilisateur n'attend rien de razzia sur cette page.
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
        // L'expiration de session est annoncée une fois pour toute la boutique.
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

    /// Action en attente : l'utilisateur a pu terminer lui-même. Jamais de nouvel ajout ici.
    /// Offre écartée par l'utilisateur : rien jusqu'à sa fin. Si un ajout a pu aboutir, sa
    /// possession est alors lue une dernière fois, sans rien annoncer.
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
            // Après un clic, seule une réponse claire de la boutique permet d'abandonner.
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

    /// Possession relue hors tentative, après un geste de l'utilisateur ou un clic ancien.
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

    // --- Tentative ---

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

        // La base fait foi, pas la réponse du connecteur : elle peut se perdre après le clic.
        let recorded = self.db.attempt(attempt)?;
        if recorded.clicked || result == Ok(ClaimOutcome::Clicked) {
            if !recorded.clicked {
                let detail = "clic annoncé sans permis";
                let id = Some(&offer.offer.id);
                self.db
                    .warn("click_without_permit", id, detail, self.clock.now())?;
            }
            // La boutique attend un geste de l'utilisateur, ou refuse : le dire vaut mieux que
            // patienter.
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

    /// Après un clic : relire la possession, remettre en état, conclure. Ne clique jamais.
    /// Faux si un arrêt survient : la tentative reste ouverte et sera reprise au démarrage.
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
        // Même sans preuve : le clic a pu activer le marketing.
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

    /// `None` si un arrêt survient avant la réponse.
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

    /// Rejoue `settle` pour une tentative close.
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

    // --- Reprise ---

    /// Conclut une tentative laissée ouverte par un arrêt brutal. Faux si un arrêt survient.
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

    /// `slot` absent : boutique désactivée ou occupée. Conclure sans la contacter, le contrôle
    /// suivant relira la possession.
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

    /// Une annonce groupée par sorte et par contrôle.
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

/// GamerPower n'est qu'un signal : sa panne n'est pas celle d'une boutique.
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

/// Les messages de `StoreError` sont des constantes : aucun contenu de page.
fn describe(store: StoreId, error: &StoreError) -> String {
    format!("{} : {error}", store.as_str())
}
