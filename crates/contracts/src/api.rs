use crate::{
    humble::{
        ActivationChoices, ActivationMode, HumbleItemId, HumbleList, HumbleStatus, Redeemed,
        Revealed, date_consent,
    },
    money::Money,
    offer::{ActionReason, FailureReason, OfferId, OfferKind, OfferState, StoreId},
    site::SiteId,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Événement unique vers l'interface : la charge utile est un [`AppSnapshot`] complet.
pub const SNAPSHOT_EVENT: &str = "snapshot";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum StoreMode {
    Auto,
    Notify,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct StoreModes {
    pub epic: StoreMode,
    pub gog: StoreMode,
    pub steam: StoreMode,
}

impl StoreModes {
    pub fn get(&self, store: StoreId) -> StoreMode {
        match store {
            StoreId::Epic => self.epic,
            StoreId::Gog => self.gog,
            StoreId::Steam => self.steam,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct Settings {
    pub autostart: bool,
    /// Entre [`Settings::MIN_INTERVAL`] et [`Settings::MAX_INTERVAL`].
    pub check_interval_minutes: u32,
    pub notify_acquired: bool,
    pub notify_action: bool,
    pub modes: StoreModes,
    pub onboarding_done: bool,
    /// Étiquette BCP 47 choisie par l'utilisateur. `None` : celle de Windows.
    #[serde(default)]
    pub language: Option<String>,
    /// Faux tant que l'utilisateur n'a pas lu l'avertissement et accepté.
    #[serde(default)]
    pub humble_enabled: bool,
    /// Date de cet accord. Écrite par `core` quand `humble_enabled` devient vrai, effacée quand il
    /// redevient faux : la valeur envoyée par l'interface est ignorée.
    #[serde(default)]
    pub humble_consent_at: Option<DateTime<Utc>>,
    /// Ce que razzia fait d'une clé révélée, plateforme par plateforme. Absent : tout en `copy`.
    #[serde(default)]
    pub humble_activation: ActivationChoices,
    /// Place réservée au rappel mensuel, qui demandera son propre accord. Non branché : `core`
    /// garde toujours `false`.
    #[serde(default)]
    pub humble_reminder: bool,
}

impl Settings {
    pub const MIN_INTERVAL: u32 = 60;
    pub const MAX_INTERVAL: u32 = 24 * 60;

    /// Faux : à refuser, [`ApiError::InvalidSettings`].
    pub fn is_valid(&self) -> bool {
        (Self::MIN_INTERVAL..=Self::MAX_INTERVAL).contains(&self.check_interval_minutes)
            && self.humble_activation.gog.mode == ActivationMode::Copy
    }

    /// À appliquer avant d'enregistrer. Chaque accord est daté ici, à partir des réglages connus ;
    /// les dates envoyées par l'interface sont ignorées. Le rappel mensuel reste éteint.
    pub fn date_consents(&mut self, known: &Settings, now: DateTime<Utc>) {
        self.humble_consent_at = date_consent(self.humble_enabled, known.humble_consent_at, now);
        let (new, old) = (&mut self.humble_activation, &known.humble_activation);
        for (new, old) in [
            (&mut new.steam, &old.steam),
            (&mut new.gog, &old.gog),
            (&mut new.battle_net, &old.battle_net),
        ] {
            new.consent_at = date_consent(new.mode == ActivationMode::Fill, old.consent_at, now);
        }
        self.humble_reminder = false;
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autostart: true,
            check_interval_minutes: 6 * 60,
            notify_acquired: true,
            notify_action: true,
            // Steam interdit l'automatisation dans ses conditions : l'utilisateur choisit.
            modes: StoreModes {
                epic: StoreMode::Auto,
                gog: StoreMode::Auto,
                steam: StoreMode::Notify,
            },
            onboarding_done: false,
            language: None,
            humble_enabled: false,
            humble_consent_at: None,
            humble_activation: ActivationChoices::default(),
            humble_reminder: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum Phase {
    Idle,
    Checking,
    Claiming,
    Paused,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum AccountState {
    Connected,
    /// Jamais connecté, ou déconnecté par l'utilisateur.
    Disconnected,
    /// Était connecté, la boutique redemande une connexion.
    Expired,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct AccountView {
    pub site: SiteId,
    pub state: AccountState,
    pub checked_at: Option<DateTime<Utc>>,
    /// Fenêtre de connexion ouverte.
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct OfferView {
    pub id: OfferId,
    pub store: StoreId,
    pub kind: OfferKind,
    pub title: String,
    pub cover_url: Option<String>,
    pub original_price: Option<Money>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub state: OfferState,
    /// Renseigné si et seulement si `state` vaut `action_required`.
    pub action: Option<ActionReason>,
    /// Renseigné si et seulement si `state` vaut `failed`.
    pub failure: Option<FailureReason>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct AppSnapshot {
    pub phase: Phase,
    pub last_check_at: Option<DateTime<Utc>>,
    pub next_check_at: Option<DateTime<Utc>>,
    /// Boutiques dont la dernière recherche a échoué.
    pub failing_stores: Vec<StoreId>,
    /// Offres en cours, celles qui demandent une action comprises.
    pub current: Vec<OfferView>,
    pub upcoming: Vec<OfferView>,
    /// Les trois boutiques, puis Humble et Battle.net s'ils sont utilisés.
    pub accounts: Vec<AccountView>,
    pub humble: HumbleStatus,
    pub settings: Settings,
    /// Aucun clic final n'est autorisé dans ce build.
    pub dry_run: bool,
}

/// Fiche d'un jeu. Tout peut manquer sauf le titre : l'interface s'adapte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct GameDetails {
    pub id: OfferId,
    pub title: String,
    /// Texte brut, paragraphes séparés par une ligne vide. Jamais de HTML.
    pub description: Option<String>,
    /// Langue réelle de `description`, étiquette BCP 47.
    pub language: Option<String>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    pub genres: Vec<String>,
    /// `AAAA-MM-JJ`.
    pub released: Option<String>,
    /// Six au plus, sur les domaines d'images des boutiques.
    pub screenshots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct HistoryItem {
    pub id: OfferId,
    pub store: StoreId,
    pub title: String,
    pub cover_url: Option<String>,
    pub original_price: Option<Money>,
    pub acquired_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct History {
    /// Du plus récent au plus ancien.
    pub items: Vec<HistoryItem>,
    /// Une ligne par devise.
    pub saved: Vec<Money>,
}

/// L'interface traduit ces codes en « ce qui s'est passé, quoi faire ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum ApiError {
    #[error("réseau indisponible")]
    Offline,
    #[error("opération déjà en cours")]
    Busy,
    #[error("offre inconnue")]
    UnknownOffer,
    #[error("réglage invalide")]
    InvalidSettings,
    #[error("fenêtre fermée avant la fin")]
    ClosedByUser,
    /// Le fournisseur d'identité, Google par exemple, refuse la connexion dans cette fenêtre.
    #[error("connexion refusée par le fournisseur d'identité")]
    LoginRefused,
    #[error("page de boutique inattendue")]
    StoreChanged,
    /// Le site demande une connexion : passer par `login`.
    #[error("connexion nécessaire")]
    Disconnected,
    /// Aucune clé en mémoire : jamais révélée, trop ancienne ou effacée.
    #[error("clé effacée")]
    KeyExpired,
    #[error("base de données illisible")]
    Storage,
    #[error("erreur interne")]
    Internal,
}

/// Implémenté par `razzia-core`, exposé à la fenêtre locale par `src-tauri`.
/// Chaque méthode, sauf `signal`, est une commande Tauri du même nom.
#[async_trait]
pub trait AppApi: Send + Sync {
    async fn get_snapshot(&self) -> Result<AppSnapshot, ApiError>;
    async fn get_history(&self) -> Result<History, ApiError>;
    /// Rend la main dès que le contrôle est lancé.
    async fn check_now(&self) -> Result<(), ApiError>;
    async fn set_paused(&self, paused: bool) -> Result<(), ApiError>;
    async fn login(&self, site: SiteId) -> Result<(), ApiError>;
    async fn logout(&self, site: SiteId) -> Result<(), ApiError>;
    /// Ouvre la page de l'offre, puis relit la possession à la fermeture.
    async fn open_offer(&self, offer: OfferId) -> Result<(), ApiError>;
    /// « Je l'ai ajouté » : déclaré par l'utilisateur, donc `already_owned`, hors historique et
    /// économies. Seulement en mode `Notify` ou sans compte connecté, sinon `Internal` ; `Busy`
    /// pendant une tentative ou un contrôle de cette boutique.
    async fn mark_owned(&self, offer: OfferId) -> Result<(), ApiError>;
    /// Fiche d'un jeu connu, offre en cours ou historique. Lue en base, sinon demandée une fois.
    async fn get_details(&self, _offer: OfferId) -> Result<GameDetails, ApiError> {
        Err(ApiError::Internal)
    }
    async fn save_settings(&self, settings: Settings) -> Result<(), ApiError>;

    // Humble. `Internal` si `humble_enabled` est faux. Une seule opération à la fois, connexion à
    // Humble comprise : `Busy` sinon. Ni un contrôle ni un ajout n'attendent une de ces opérations.

    /// `refresh` faux : dernière liste connue, sans réseau. Vrai : relue chez Humble, cachée.
    async fn humble_list(&self, _refresh: bool) -> Result<HumbleList, ApiError> {
        Err(ApiError::Internal)
    }
    /// Ouvre la fiche. Si l'utilisateur révèle une clé, ouvre ensuite la page d'activation, champ
    /// rempli. Rend la main à la fermeture de la dernière fenêtre ; [`AppSnapshot::humble`] dit
    /// entre-temps qu'une clé est prête.
    async fn humble_open(&self, _item: HumbleItemId) -> Result<Redeemed, ApiError> {
        Err(ApiError::Internal)
    }
    /// Copie la clé en attente. Possible pendant `humble_open`. `KeyExpired` s'il n'y en a plus.
    async fn humble_copy_key(&self) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }
    /// Efface la clé en attente. Sans clé : rien.
    async fn humble_forget_key(&self) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }
    /// Réponse à « Le jeu est bien arrivé ? ». Non : la clé peut être rouverte depuis la fiche.
    async fn humble_confirm(&self, _item: HumbleItemId, _arrived: bool) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }

    async fn signal(&self, signal: SystemSignal);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemSignal {
    Resumed,
    NetworkUp,
    NetworkDown,
    /// Session Windows verrouillée : une clé en attente est effacée.
    Locked,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// Une seule notification pour tous les jeux acquis pendant un contrôle.
    Acquired { titles: Vec<String> },
    Action {
        store: StoreId,
        title: Option<String>,
        reason: ActionReason,
    },
    /// Mode « notification seule ».
    Available { offers: Vec<(StoreId, String)> },
}

/// Implémenté par `src-tauri`, appelé par `core`.
pub trait Shell: Send + Sync {
    fn snapshot_changed(&self, snapshot: &AppSnapshot);
    fn notify(&self, notice: Notice);
    fn set_autostart(&self, enabled: bool);
    /// Copie une clé, hors de l'historique (Win+V) et de la synchronisation, puis vide le
    /// presse-papiers après [`crate::humble::CLIPBOARD_LIFETIME`] si rien d'autre n'y a été copié.
    /// Faux si la copie a échoué. `key` ne se garde pas et ne se journalise pas.
    fn copy_key(&self, _key: &Revealed) -> bool {
        false
    }
}
