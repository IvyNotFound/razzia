//! États d'écran, tous fictifs. Exportés en JSON pour l'interface :
//! `cargo test -p razzia-fakes` réécrit `ui/src/contract/fixtures/`.

use crate::humble;
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{
    api::*,
    humble::{ActivationChoice, ActivationMode, HumbleStatus},
    money::Money,
    offer::*,
    site::SiteId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    /// Premier lancement, aucun compte.
    Onboarding,
    /// Tout est à jour, aucune offre.
    Empty,
    /// Offres en cours et à venir, rien à faire.
    Active,
    /// Captcha, session expirée, possession à vérifier, marketing GOG.
    ActionRequired,
    /// Échecs et boutique en panne.
    Failures,
    Checking,
    Claiming,
    Paused,
    Offline,
    /// Titres longs, sans jaquette, beaucoup d'offres.
    Crowded,
    /// Humble activé : tous les cas d'une liste.
    Humble,
    HumbleEmpty,
    HumbleDisconnected,
    /// La dernière lecture a échoué, l'ancienne liste reste.
    HumbleChanged,
    /// Une clé attend, son champ n'a pas été rempli.
    HumbleKey,
    /// La même, dont le délai vient de passer.
    HumbleKeyExpired,
}

impl Scenario {
    pub const ALL: [(&'static str, Scenario); 16] = [
        ("onboarding", Scenario::Onboarding),
        ("empty", Scenario::Empty),
        ("active", Scenario::Active),
        ("action_required", Scenario::ActionRequired),
        ("failures", Scenario::Failures),
        ("checking", Scenario::Checking),
        ("claiming", Scenario::Claiming),
        ("paused", Scenario::Paused),
        ("offline", Scenario::Offline),
        ("crowded", Scenario::Crowded),
        ("humble", Scenario::Humble),
        ("humble_empty", Scenario::HumbleEmpty),
        ("humble_disconnected", Scenario::HumbleDisconnected),
        ("humble_changed", Scenario::HumbleChanged),
        ("humble_key", Scenario::HumbleKey),
        ("humble_key_expired", Scenario::HumbleKeyExpired),
    ];

    pub fn uses_humble(self) -> bool {
        matches!(
            self,
            Scenario::Humble
                | Scenario::HumbleEmpty
                | Scenario::HumbleDisconnected
                | Scenario::HumbleChanged
                | Scenario::HumbleKey
                | Scenario::HumbleKeyExpired
        )
    }

    pub fn snapshot(self, now: DateTime<Utc>) -> AppSnapshot {
        let first_run = self == Scenario::Onboarding;
        let account = |store: StoreId, state| AccountView {
            site: store.into(),
            state,
            checked_at: (!first_run).then_some(now),
            busy: false,
        };
        let connected = if first_run {
            AccountState::Disconnected
        } else {
            AccountState::Connected
        };
        let mut s = AppSnapshot {
            phase: Phase::Idle,
            last_check_at: (!first_run).then(|| now - TimeDelta::minutes(12)),
            next_check_at: (!first_run).then(|| now + TimeDelta::minutes(348)),
            failing_stores: vec![],
            current: vec![],
            upcoming: vec![],
            accounts: StoreId::ALL.map(|id| account(id, connected)).into(),
            humble: HumbleStatus {
                task: None,
                key: humble::key(self, now),
            },
            settings: Settings {
                onboarding_done: !first_run,
                ..Settings::default()
            },
            dry_run: false,
        };
        if self.uses_humble() {
            s.settings.humble_enabled = true;
            let consent = Some(now - TimeDelta::days(2));
            s.settings.humble_consent_at = consent;
            // Les deux modes, pour l'interface : Steam remplit, les autres copient.
            s.settings.humble_activation.steam = ActivationChoice {
                mode: ActivationMode::Fill,
                consent_at: consent,
            };
            for (site, state) in [
                (SiteId::Humble, AccountState::Connected),
                (SiteId::BattleNet, AccountState::Disconnected),
            ] {
                let expired = self == Scenario::HumbleDisconnected && site == SiteId::Humble;
                s.accounts.push(AccountView {
                    site,
                    state: if expired {
                        AccountState::Expired
                    } else {
                        state
                    },
                    checked_at: Some(now),
                    busy: false,
                });
            }
        }
        let live = |id, title, h, state| view(now, id, title, h, state);
        match self {
            Scenario::Onboarding
            | Scenario::Empty
            | Scenario::Humble
            | Scenario::HumbleEmpty
            | Scenario::HumbleDisconnected
            | Scenario::HumbleChanged
            | Scenario::HumbleKey
            | Scenario::HumbleKeyExpired => {}
            Scenario::Active
            | Scenario::Checking
            | Scenario::Claiming
            | Scenario::Paused
            | Scenario::Offline => {
                s.current = vec![
                    live(
                        StoreId::Epic,
                        "Les Jardins de Brume",
                        22,
                        OfferState::Acquired,
                    ),
                    live(StoreId::Gog, "Memento Quest", 41, OfferState::Confirmed),
                    live(StoreId::Steam, "Turbo Taupe", 65, OfferState::AlreadyOwned),
                ];
                s.upcoming = vec![mystery(now, 22), mystery(now, 46)];
                s.phase = match self {
                    Scenario::Checking => Phase::Checking,
                    Scenario::Claiming => Phase::Claiming,
                    Scenario::Paused => Phase::Paused,
                    Scenario::Offline => Phase::Offline,
                    _ => Phase::Idle,
                };
                if self == Scenario::Claiming {
                    s.current[1].state = OfferState::Claiming;
                }
                if matches!(self, Scenario::Paused | Scenario::Offline) {
                    s.next_check_at = None;
                }
            }
            Scenario::ActionRequired => {
                let act = |id, title, h, reason| OfferView {
                    action: Some(reason),
                    ..live(id, title, h, OfferState::ActionRequired)
                };
                s.current = vec![
                    act(
                        StoreId::Epic,
                        "Les Jardins de Brume",
                        3,
                        ActionReason::Captcha,
                    ),
                    act(
                        StoreId::Gog,
                        "Memento Quest",
                        41,
                        ActionReason::MarketingOptOut,
                    ),
                    act(
                        StoreId::Steam,
                        "Turbo Taupe",
                        65,
                        ActionReason::SessionExpired,
                    ),
                    act(
                        StoreId::Epic,
                        "Cap sur Orion",
                        70,
                        ActionReason::CheckPossession,
                    ),
                    act(StoreId::Epic, "Petite Forge", 90, ActionReason::TwoFactor),
                    act(
                        StoreId::Epic,
                        "Le Dernier Tram",
                        94,
                        ActionReason::AcceptTerms,
                    ),
                ];
                s.accounts[2].state = AccountState::Expired;
            }
            Scenario::Failures => {
                let fail = |id, title, reason| OfferView {
                    failure: Some(reason),
                    ..live(id, title, 30, OfferState::Failed)
                };
                s.current = vec![
                    fail(
                        StoreId::Epic,
                        "Les Jardins de Brume",
                        FailureReason::TotalNotZero,
                    ),
                    fail(
                        StoreId::Epic,
                        "Cap sur Orion",
                        FailureReason::TotalUnreadable,
                    ),
                    fail(StoreId::Gog, "Memento Quest", FailureReason::ProofMismatch),
                    fail(StoreId::Steam, "Turbo Taupe", FailureReason::StoreChanged),
                    fail(StoreId::Steam, "Petite Forge", FailureReason::Network),
                ];
                s.failing_stores = vec![StoreId::Gog];
                s.accounts[1].state = AccountState::Unknown;
            }
            Scenario::Crowded => {
                let long = "Les Chroniques interminables de la Forteresse oubliée : Édition définitive du vingtième anniversaire";
                s.current = (0..14)
                    .map(|i| {
                        let store = StoreId::ALL[i % 3];
                        let title = if i % 4 == 0 {
                            format!("{long} {i}")
                        } else {
                            format!("Jeu {i}")
                        };
                        let state = [
                            OfferState::Acquired,
                            OfferState::Confirmed,
                            OfferState::AlreadyOwned,
                        ][i % 3];
                        view(now, store, &title, 2 + 9 * i as i64, state)
                    })
                    .collect();
                s.upcoming = (1..5).map(|d| mystery(now, 24 * d)).collect();
            }
        }
        s
    }

    pub fn history(self, now: DateTime<Utc>) -> History {
        if matches!(self, Scenario::Onboarding | Scenario::Empty) {
            return History {
                items: vec![],
                saved: vec![],
            };
        }
        let games = [
            (StoreId::Epic, "Les Jardins de Brume", 1999),
            (StoreId::Gog, "Le Phare", 999),
            (StoreId::Epic, "Cap sur Orion", 2499),
        ];
        let items: Vec<_> = (0i64..)
            .zip(games)
            .map(|(i, (store, title, minor))| HistoryItem {
                id: OfferId::new(store, &slug(title)),
                store,
                title: title.into(),
                cover_url: None,
                original_price: Some(eur(minor)),
                acquired_at: now - TimeDelta::days(7 * i),
            })
            .collect();
        History {
            items,
            saved: vec![eur(games.iter().map(|g| g.2).sum())],
        }
    }
}

fn eur(minor: u32) -> Money {
    Money {
        minor,
        currency: "EUR".into(),
    }
}

fn slug(title: &str) -> String {
    title
        .to_lowercase()
        .replace(|c: char| !c.is_alphanumeric(), "-")
}

fn view(
    now: DateTime<Utc>,
    store: StoreId,
    title: &str,
    hours: i64,
    state: OfferState,
) -> OfferView {
    OfferView {
        id: OfferId::new(store, &slug(title)),
        store,
        kind: OfferKind::Game,
        title: title.into(),
        cover_url: None,
        original_price: Some(eur(1999)),
        starts_at: Some(now - TimeDelta::hours(2)),
        ends_at: Some(now + TimeDelta::hours(hours)),
        state,
        action: None,
        failure: None,
    }
}

fn mystery(now: DateTime<Utc>, hours: i64) -> OfferView {
    OfferView {
        kind: OfferKind::Mystery,
        original_price: None,
        starts_at: Some(now + TimeDelta::hours(hours)),
        ends_at: Some(now + TimeDelta::hours(hours + 24)),
        ..view(
            now,
            StoreId::Epic,
            &format!("Mystery Game {hours}"),
            0,
            OfferState::Detected,
        )
    }
}

/// Offre confirmable, en cours pendant 24 h.
pub fn offer(store: StoreId, product_ref: &str) -> Offer {
    let now = Utc::now();
    Offer {
        id: OfferId::new(store, product_ref),
        store,
        kind: OfferKind::Game,
        title: format!("Jeu {product_ref}"),
        product_ref: product_ref.into(),
        claim_ref: None,
        page_url: "https://example.test/".into(),
        cover_url: None,
        original_price: Some(eur(1999)),
        starts_at: Some(now - TimeDelta::hours(1)),
        ends_at: Some(now + TimeDelta::hours(24)),
        sources: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::details;
    use std::{fs, path::Path};

    #[test]
    fn views_carry_a_reason_exactly_when_needed() {
        for (name, scenario) in Scenario::ALL {
            for o in scenario.snapshot(Utc::now()).current {
                assert_eq!(
                    o.action.is_some(),
                    o.state == OfferState::ActionRequired,
                    "{name}"
                );
                assert_eq!(o.failure.is_some(), o.state == OfferState::Failed, "{name}");
            }
        }
    }

    /// Une fiche ou une erreur par jeu, et le temps de réponse.
    fn details(snapshot: &AppSnapshot, history: &History) -> serde_json::Value {
        let offers = snapshot.current.iter().chain(&snapshot.upcoming);
        let games = offers
            .map(|o| (&o.id, &o.title))
            .chain(history.items.iter().map(|i| (&i.id, &i.title)));
        games
            .map(|(id, title)| {
                let fake = details::of(id, title);
                let answer = serde_json::json!({
                    "delay_ms": fake.delay.as_millis() as u64,
                    "details": fake.answer.as_ref().ok(),
                    "error": fake.answer.as_ref().err(),
                });
                (id.0.clone(), answer)
            })
            .collect::<serde_json::Map<_, _>>()
            .into()
    }

    #[test]
    fn export_fixtures() {
        let now = "2026-12-27T18:00:00Z".parse().unwrap();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/contract/fixtures");
        fs::create_dir_all(&dir).unwrap();
        for (name, s) in Scenario::ALL {
            let (snapshot, history) = (s.snapshot(now), s.history(now));
            let json = serde_json::json!({
                "now": now, "details": details(&snapshot, &history),
                "snapshot": snapshot, "history": history,
                "humble": s.uses_humble().then(|| {
                    let (list, refresh_error) = humble::list(s, now);
                    serde_json::json!({ "list": list, "refresh_error": refresh_error })
                }),
            });
            fs::write(
                dir.join(format!("{name}.json")),
                serde_json::to_string_pretty(&json).unwrap() + "\n",
            )
            .unwrap();
        }
    }
}
