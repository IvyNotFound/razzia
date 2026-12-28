use crate::{
    money::Money,
    offer::{
        ActionReason, BaseGame, FailureReason, Genre, OfferId, OfferKind, OfferState, StoreId,
    },
    product::ProductRef,
    update::UpdateView,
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

/// Où s'ouvre un jeu que l'utilisateur veut seulement regarder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum OpenIn {
    /// Le logiciel de la boutique s'il est installé, sinon la page web.
    #[default]
    Client,
    Web,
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
    #[serde(default)]
    pub open_in: OpenIn,
    /// Inclure les DLC de Steam. Faux : ni listés, ni annoncés, ni ajoutés ; ceux déjà acquis
    /// restent dans l'historique.
    #[serde(default)]
    pub include_dlc: bool,
    /// Chercher une nouvelle version de razzia au démarrage, puis chaque jour.
    #[serde(default = "enabled")]
    pub search_updates: bool,
}

fn enabled() -> bool {
    true
}

impl Settings {
    pub const MIN_INTERVAL: u32 = 60;
    pub const MAX_INTERVAL: u32 = 24 * 60;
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
            open_in: OpenIn::Client,
            include_dlc: false,
            search_updates: true,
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
    pub store: StoreId,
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
    /// Pour un DLC, si la boutique le nomme.
    pub base_game: Option<BaseGame>,
    pub cover_url: Option<String>,
    pub original_price: Option<Money>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    /// Pour filtrer. Vide tant que la fiche du jeu n'est pas connue, ou sans genre reconnu.
    pub genre_codes: Vec<Genre>,
    pub state: OfferState,
    /// Ajouté d'après l'utilisateur, sans preuve : seul cas que `unmark_owned` annule.
    pub declared: bool,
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
    pub accounts: Vec<AccountView>,
    /// Boutiques dont le logiciel est installé.
    pub clients: Vec<StoreId>,
    pub settings: Settings,
    /// `None` : ce programme ne se met pas à jour lui-même.
    pub update: Option<UpdateView>,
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
    /// Noms de la boutique, pour l'affichage.
    pub genres: Vec<String>,
    /// Pour filtrer, dans l'ordre de [`Genre`]. Vide : genre inconnu, ou fiche retenue avant ce
    /// champ.
    #[serde(default)]
    pub genre_codes: Vec<Genre>,
    /// `AAAA-MM-JJ`.
    pub released: Option<String>,
    /// Six au plus, sur les domaines d'images des boutiques.
    pub screenshots: Vec<String>,
    /// Première bande-annonce que donne la boutique du jeu. Clé absente du JSON : fiche retenue
    /// avant ce champ. Clé à `null` : la boutique n'en donne pas.
    #[serde(default)]
    pub trailer: Option<Trailer>,
}

/// Bande-annonce. Rien n'est chargé avant le clic, sauf `poster`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum Trailer {
    /// Steam : liste HLS que `<video>` lit seule, et son image. Toutes deux en https sur
    /// `*.steamstatic.com`.
    Stream { url: String, poster: Option<String> },
    /// GOG : à ouvrir dans le navigateur, jamais dans l'application. L'identifiant passe
    /// [`is_youtube_id`], à revérifier avant d'en faire une adresse.
    Youtube { video_id: String },
}

/// Onze caractères parmi `A-Z a-z 0-9 _ -`.
pub fn is_youtube_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct HistoryItem {
    pub id: OfferId,
    pub store: StoreId,
    pub kind: OfferKind,
    pub title: String,
    pub base_game: Option<BaseGame>,
    pub cover_url: Option<String>,
    pub original_price: Option<Money>,
    /// Date de la preuve, ou de la déclaration.
    pub acquired_at: DateTime<Utc>,
    /// Déclaré par l'utilisateur, et non vérifié par razzia.
    pub declared: bool,
    /// Pour filtrer. Vide tant que la fiche du jeu n'est pas connue, ou sans genre reconnu.
    pub genre_codes: Vec<Genre>,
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
    /// Un ajout attend encore sa preuve de possession.
    #[error("ajout non conclu")]
    ClaimPending,
    /// La mise à jour n'est pas signée par l'auteur, ou elle est abîmée. Rien n'a été installé.
    #[error("mise à jour refusée")]
    UpdateRefused,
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
    async fn login(&self, store: StoreId) -> Result<(), ApiError>;
    async fn logout(&self, store: StoreId) -> Result<(), ApiError>;
    /// Ouvre la page de l'offre, puis relit la possession à la fermeture.
    ///
    /// Avec [`OpenIn::Client`] et le logiciel de la boutique installé, un jeu acquis, déjà possédé
    /// ou à venir s'y ouvre, de même que tout jeu Steam hors mode `Auto` : l'appel rend alors la
    /// main aussitôt, sans rien relire. Une offre à terminer chez Epic, GOG ou Steam en mode `Auto`
    /// reste toujours dans la fenêtre de razzia.
    async fn open_offer(&self, offer: OfferId) -> Result<(), ApiError>;
    /// « Je l'ai ajouté » : déclaré par l'utilisateur. L'offre devient `already_owned` avec
    /// `declared`, et compte dans l'historique et les économies. Seulement en mode `Notify` ou sans
    /// compte connecté, sinon `Internal` ; `Busy` pendant une tentative ou un contrôle de cette
    /// boutique. Sans effet sur un jeu que la boutique dit déjà possédé.
    async fn mark_owned(&self, offer: OfferId) -> Result<(), ApiError>;
    /// Annule « Je l'ai ajouté » : l'offre retrouve son état d'avant et quitte l'historique, sans
    /// nouvelle notification. `Internal` si l'offre n'est pas `declared` ou si elle est finie ;
    /// `Busy` comme `mark_owned`.
    async fn unmark_owned(&self, _offer: OfferId) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }
    /// « Ne plus afficher » : l'offre quitte l'instantané, n'est plus annoncée, tentée ni relue
    /// jusqu'à sa fin. Le même jeu offert plus tard réapparaît. Permis si l'offre est en action
    /// requise, en échec, ou à récupérer soi-même (comme `mark_owned`), sinon `Internal` ; `Busy`
    /// pendant une tentative ou un contrôle de cette boutique.
    ///
    /// Seule exception : si la possession est constatée, le jeu entre dans l'historique.
    async fn dismiss_offer(&self, _offer: OfferId) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }
    /// Annule `dismiss_offer` : l'offre revient exactement comme elle était, sans nouvelle
    /// notification. `Internal` si elle n'est pas écartée, ou si elle est finie.
    async fn restore_offer(&self, _offer: OfferId) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }
    /// Fiche d'un jeu connu, offre en cours ou historique. Lue en base, sinon demandée une fois.
    async fn get_details(&self, _offer: OfferId) -> Result<GameDetails, ApiError> {
        Err(ApiError::Internal)
    }
    async fn save_settings(&self, settings: Settings) -> Result<(), ApiError>;

    /// « Rechercher ». La version trouvée, ou `None` si razzia est à jour. `Offline` si les releases
    /// sont injoignables, `Busy` si une recherche ou une installation est en cours, `Internal` si
    /// [`AppSnapshot::update`] vaut `None`. Fonctionne aussi avec `search_updates` à faux.
    ///
    /// Base illisible (`get_snapshot` rend `Storage`) : cette commande et `install_update` marchent
    /// quand même, et sont les seules.
    async fn search_update(&self) -> Result<Option<String>, ApiError> {
        Err(ApiError::Internal)
    }
    /// « Mettre à jour » : seul appel qui installe. L'application se ferme avant toute réponse ; une
    /// réponse est donc toujours une erreur, et rien n'a alors changé. `Busy` pendant un contrôle, un
    /// ajout ou une fenêtre de boutique ; `ClaimPending` après un clic final dont la tentative n'est
    /// pas close ; `Offline` ou `UpdateRefused` si le téléchargement échoue.
    async fn install_update(&self) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }

    async fn signal(&self, signal: SystemSignal);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemSignal {
    Resumed,
    NetworkUp,
    NetworkDown,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// Une seule notification pour tous les jeux et DLC acquis pendant un contrôle.
    Acquired { items: Vec<(OfferKind, String)> },
    Action {
        store: StoreId,
        /// `None` : toute la boutique est concernée, par exemple une session expirée.
        item: Option<(OfferKind, String)>,
        reason: ActionReason,
    },
    /// Mode « notification seule ».
    Available {
        offers: Vec<(StoreId, OfferKind, String)>,
    },
    /// Nouvelle version de razzia. Une seule fois par version, redémarrages compris.
    Update { version: String },
}

/// Implémenté par `src-tauri`, appelé par `core`.
pub trait Shell: Send + Sync {
    fn snapshot_changed(&self, snapshot: &AppSnapshot);
    fn notify(&self, notice: Notice);
    fn set_autostart(&self, enabled: bool);
    /// Le logiciel de la boutique est installé. Lu à chaque instantané : la réponse doit être rapide.
    fn client_installed(&self, _store: StoreId) -> bool {
        false
    }
    /// Montre le jeu dans le logiciel de sa boutique, sans attendre. Faux si rien ne s'est ouvert.
    fn open_client(&self, _product: &ProductRef) -> bool {
        false
    }
}
