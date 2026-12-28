//! Humble fictif : connecteurs pour `core`, et ce que `FakeApi` montre pour chaque scénario.

use crate::{lock, scenario::Scenario};
use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{
    api::ApiError,
    humble::*,
    offer::AccountId,
    site::{Account, SiteId},
    store::{SessionStatus, StoreError},
};
use std::{sync::Mutex, time::Duration};

/// Clé fictive : aucune plateforme ne la connaît.
pub const KEY: &str = "FAUSS-ECLEF-00000";

pub fn item(id: &str, title: &str, platform: KeyPlatform) -> HumbleItem {
    HumbleItem {
        id: HumbleItemId(id.into()),
        title: title.into(),
        from: Some("Décembre 2026".into()),
        platform,
        expiry: KeyExpiry::None,
        kind: KeyKind::Game,
        bundle: false,
        keyless: false,
        owned: Known::Unknown,
    }
}

// --- Connecteurs ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HumbleCall {
    Session,
    Login,
    Logout,
    List,
    Open,
    Activate,
    OwnsTitle,
}

/// Comportement commun aux deux connecteurs. Tout est modifiable en cours de test.
#[derive(Debug, Clone)]
pub struct HumbleScript {
    pub login: Result<SessionStatus, StoreError>,
    pub list: Result<Vec<HumbleItem>, StoreError>,
    /// Clé que l'utilisateur révèle. `None` : il ferme la fiche.
    pub reveals: Result<Option<&'static str>, StoreError>,
    pub activate: Result<Filled, StoreError>,
    pub owns: Result<Known, StoreError>,
    /// Temps que chaque fenêtre ou lecture reste ouverte.
    pub delay: Duration,
}

impl Default for HumbleScript {
    fn default() -> Self {
        Self {
            login: Ok(SessionStatus::Connected),
            list: Ok(vec![item("1", "Le Phare", KeyPlatform::Steam)]),
            reveals: Ok(Some(KEY)),
            activate: Ok(Filled::Yes),
            owns: Ok(Known::Unknown),
            delay: Duration::ZERO,
        }
    }
}

/// `KeyLibrary` et `Activation` à la fois : le site choisit le rôle.
pub struct FakeHumble {
    site: SiteId,
    pub script: Mutex<HumbleScript>,
    calls: Mutex<Vec<HumbleCall>>,
    /// Ce que la page d'activation a reçu dans son champ.
    pub filled: Mutex<Vec<String>>,
}

impl FakeHumble {
    pub fn new(site: SiteId) -> Self {
        Self {
            site,
            script: Mutex::default(),
            calls: Mutex::default(),
            filled: Mutex::default(),
        }
    }

    pub fn edit(&self, f: impl FnOnce(&mut HumbleScript)) {
        f(&mut lock(&self.script));
    }

    pub fn calls(&self) -> Vec<HumbleCall> {
        lock(&self.calls).clone()
    }

    async fn enter(&self, call: HumbleCall) -> HumbleScript {
        lock(&self.calls).push(call);
        let script = lock(&self.script).clone();
        if !script.delay.is_zero() {
            tokio::time::sleep(script.delay).await;
        }
        script
    }
}

#[async_trait]
impl Account for FakeHumble {
    fn site(&self) -> SiteId {
        self.site
    }

    async fn session(&self, _: &AccountId) -> Result<SessionStatus, StoreError> {
        self.enter(HumbleCall::Session).await.login
    }

    async fn login(&self, _: &AccountId) -> Result<SessionStatus, StoreError> {
        self.enter(HumbleCall::Login).await.login
    }

    async fn logout(&self, _: &AccountId) -> Result<(), StoreError> {
        self.enter(HumbleCall::Logout).await;
        Ok(())
    }
}

#[async_trait]
impl KeyLibrary for FakeHumble {
    async fn list(&self, _: &AccountId) -> Result<Vec<HumbleItem>, StoreError> {
        self.enter(HumbleCall::List).await.list
    }

    async fn open_item(
        &self,
        _: &AccountId,
        _: &HumbleItem,
    ) -> Result<Option<Revealed>, StoreError> {
        let key = self.enter(HumbleCall::Open).await.reveals?;
        Ok(key.and_then(|k| SecretKey::new(k.into()).map(Revealed::Code)))
    }
}

#[async_trait]
impl Activation for FakeHumble {
    /// Le champ est rempli à la fin de l'attente, comme après une connexion.
    async fn activate(&self, _: &AccountId, with: ActivateWith<'_>) -> Result<Filled, StoreError> {
        let filled = self.enter(HumbleCall::Activate).await.activate?;
        if filled == Filled::PaymentShown {
            return Ok(filled);
        }
        let ActivateWith::Fill(key) = with else {
            return Ok(Filled::No);
        };
        match key.read(|k| k.expose().to_owned()) {
            Some(text) if filled == Filled::Yes => {
                lock(&self.filled).push(text);
                Ok(Filled::Yes)
            }
            _ => Ok(Filled::No),
        }
    }

    async fn owns_title(&self, _: &AccountId, _: &str) -> Result<Known, StoreError> {
        self.enter(HumbleCall::OwnsTitle).await.owns
    }
}

// --- Écrans ---

/// Tous les cas d'affichage : plateformes, expirations, états, lot, sans clé, déjà possédé.
fn varied(now: DateTime<Utc>) -> Vec<HumbleEntry> {
    let day = |days| KeyExpiry::On {
        date: (now + TimeDelta::days(days)).date_naive(),
    };
    let entry = |item, state| HumbleEntry { item, state };
    let new = |item| entry(item, HumbleState::Available);
    vec![
        new(item("phare", "Le Phare", KeyPlatform::Steam)),
        new(HumbleItem {
            expiry: day(5),
            owned: Known::No,
            ..item("orion", "Cap sur Orion", KeyPlatform::Gog)
        }),
        new(HumbleItem {
            keyless: true,
            ..item("forge", "Petite Forge", KeyPlatform::BattleNet)
        }),
        new(HumbleItem {
            owned: Known::Yes,
            ..item("taupe", "Turbo Taupe", KeyPlatform::Steam)
        }),
        entry(
            item("tram", "Le Dernier Tram", KeyPlatform::Steam),
            HumbleState::ToCheck,
        ),
        entry(
            item("jardins", "Les Jardins de Brume", KeyPlatform::Gog),
            HumbleState::Owned,
        ),
        new(HumbleItem {
            expiry: day(-3),
            ..item("memento", "Memento Quest", KeyPlatform::Steam)
        }),
        new(HumbleItem {
            expiry: KeyExpiry::Unreadable,
            kind: KeyKind::Unsure,
            from: None,
            ..item("inconnu", "Bande originale ?", KeyPlatform::Unknown)
        }),
        new(HumbleItem {
            bundle: true,
            from: None,
            ..item("novembre", "Novembre 2026", KeyPlatform::Unknown)
        }),
    ]
}

/// Dernière liste connue, et réponse à une nouvelle lecture.
pub fn list(scenario: Scenario, now: DateTime<Utc>) -> (HumbleList, Option<ApiError>) {
    let full = HumbleList {
        read_at: Some(now - TimeDelta::hours(3)),
        entries: varied(now),
    };
    match scenario {
        Scenario::HumbleEmpty => (
            HumbleList {
                entries: vec![],
                ..full
            },
            None,
        ),
        Scenario::HumbleDisconnected => (HumbleList::default(), Some(ApiError::Disconnected)),
        // L'ancienne liste reste lisible.
        Scenario::HumbleChanged => (full, Some(ApiError::StoreChanged)),
        Scenario::Humble | Scenario::HumbleKey | Scenario::HumbleKeyExpired => (full, None),
        _ => (HumbleList::default(), None),
    }
}

/// La clé du « Dernier Tram », prête ou déjà trop ancienne.
pub fn key(scenario: Scenario, now: DateTime<Utc>) -> Option<KeyReady> {
    let expires_at = match scenario {
        Scenario::HumbleKey => now + TimeDelta::seconds(272),
        Scenario::HumbleKeyExpired => now - TimeDelta::seconds(1),
        _ => return None,
    };
    Some(KeyReady {
        item: HumbleItemId("tram".into()),
        platform: KeyPlatform::Steam,
        expires_at,
        filled: Some(false),
    })
}
