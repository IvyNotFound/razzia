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

/// The only event sent to the UI: its payload is a complete [`AppSnapshot`].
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

/// Where to open a game the user only wants to look at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum OpenIn {
    /// The store's own client if it is installed, otherwise the web page.
    #[default]
    Client,
    Web,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct Settings {
    pub autostart: bool,
    /// Between [`Settings::MIN_INTERVAL`] and [`Settings::MAX_INTERVAL`].
    pub check_interval_minutes: u32,
    pub notify_acquired: bool,
    pub notify_action: bool,
    pub modes: StoreModes,
    pub onboarding_done: bool,
    /// BCP 47 tag chosen by the user. `None`: the Windows language.
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub open_in: OpenIn,
    /// Include Steam DLC. False: not listed, not announced, not added; those already acquired stay
    /// in the history.
    #[serde(default)]
    pub include_dlc: bool,
    /// Look for a new version of razzia at startup, then every day.
    #[serde(default = "enabled")]
    pub search_updates: bool,
    /// Install by itself the version found at startup. No effect without `search_updates`.
    #[serde(default = "enabled")]
    pub install_updates: bool,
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
            // Steam's terms forbid automation: the user decides.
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
            install_updates: true,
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
    /// Never connected, or disconnected by the user.
    Disconnected,
    /// Was connected, the store asks for a new login.
    Expired,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct AccountView {
    pub store: StoreId,
    pub state: AccountState,
    pub checked_at: Option<DateTime<Utc>>,
    /// Login window open.
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct OfferView {
    pub id: OfferId,
    pub store: StoreId,
    pub kind: OfferKind,
    pub title: String,
    /// For a DLC, if the store names it.
    pub base_game: Option<BaseGame>,
    pub cover_url: Option<String>,
    pub original_price: Option<Money>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    /// For filtering. Empty while the game's details are unknown, or without a recognized genre.
    pub genre_codes: Vec<Genre>,
    pub state: OfferState,
    /// Added according to the user, without proof: the only case `unmark_owned` undoes.
    pub declared: bool,
    /// Set if and only if `state` is `action_required`.
    pub action: Option<ActionReason>,
    /// Set if and only if `state` is `failed`.
    pub failure: Option<FailureReason>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct AppSnapshot {
    pub phase: Phase,
    pub last_check_at: Option<DateTime<Utc>>,
    pub next_check_at: Option<DateTime<Utc>>,
    /// Stores whose last search failed.
    pub failing_stores: Vec<StoreId>,
    /// Current offers, including those that need an action.
    pub current: Vec<OfferView>,
    pub upcoming: Vec<OfferView>,
    pub accounts: Vec<AccountView>,
    /// Stores whose client is installed.
    pub clients: Vec<StoreId>,
    pub settings: Settings,
    /// `None`: this program does not update itself.
    pub update: Option<UpdateView>,
    /// No final click is allowed in this build.
    pub dry_run: bool,
}

/// Details of a game. Everything but the title may be missing: the UI adapts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct GameDetails {
    pub id: OfferId,
    pub title: String,
    /// Plain text, paragraphs separated by a blank line. Never HTML.
    pub description: Option<String>,
    /// Actual language of `description`, BCP 47 tag.
    pub language: Option<String>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    /// Names given by the store, for display.
    pub genres: Vec<String>,
    /// For filtering, in the order of [`Genre`]. Empty: unknown genre, or details stored before
    /// this field existed.
    #[serde(default)]
    pub genre_codes: Vec<Genre>,
    /// `YYYY-MM-DD`.
    pub released: Option<String>,
    /// Six at most, on the stores' image domains.
    pub screenshots: Vec<String>,
    /// First trailer given by the game's store. Key missing from the JSON: details stored before
    /// this field existed. Key set to `null`: the store has none.
    #[serde(default)]
    pub trailer: Option<Trailer>,
}

/// Trailer. Nothing is loaded before the click, except `poster`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum Trailer {
    /// Steam: HLS playlist that `<video>` plays by itself, and its image. Both in https on
    /// `*.steamstatic.com`.
    Stream { url: String, poster: Option<String> },
    /// GOG: to open in the browser, never in the application. The identifier passes
    /// [`is_youtube_id`], to be checked again before building an address from it.
    Youtube { video_id: String },
}

/// Eleven characters among `A-Z a-z 0-9 _ -`.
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
    /// Date of the proof, or of the declaration.
    pub acquired_at: DateTime<Utc>,
    /// Declared by the user, and not verified by razzia.
    pub declared: bool,
    /// For filtering. Empty while the game's details are unknown, or without a recognized genre.
    pub genre_codes: Vec<Genre>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct History {
    /// Most recent first.
    pub items: Vec<HistoryItem>,
    /// One line per currency.
    pub saved: Vec<Money>,
}

/// The UI turns these codes into "what happened, what to do".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum ApiError {
    #[error("network unavailable")]
    Offline,
    #[error("operation already running")]
    Busy,
    #[error("unknown offer")]
    UnknownOffer,
    #[error("invalid setting")]
    InvalidSettings,
    #[error("window closed before the end")]
    ClosedByUser,
    /// The identity provider, Google for example, refuses to log in inside this window.
    #[error("login refused by the identity provider")]
    LoginRefused,
    #[error("unexpected store page")]
    StoreChanged,
    /// A claim is still waiting for its proof of ownership.
    #[error("claim not concluded")]
    ClaimPending,
    /// The update is not signed by the author, or is damaged. Nothing was installed.
    #[error("update refused")]
    UpdateRefused,
    #[error("unreadable database")]
    Storage,
    #[error("internal error")]
    Internal,
}

/// Implemented by `razzia-core`, exposed to the local window by `src-tauri`. Every method except
/// `signal` is a Tauri command of the same name.
#[async_trait]
pub trait AppApi: Send + Sync {
    async fn get_snapshot(&self) -> Result<AppSnapshot, ApiError>;
    async fn get_history(&self) -> Result<History, ApiError>;
    /// Returns as soon as the check has started.
    async fn check_now(&self) -> Result<(), ApiError>;
    async fn set_paused(&self, paused: bool) -> Result<(), ApiError>;
    async fn login(&self, store: StoreId) -> Result<(), ApiError>;
    async fn logout(&self, store: StoreId) -> Result<(), ApiError>;
    /// Opens the offer's page, then reads ownership again when it closes.
    ///
    /// With [`OpenIn::Client`] and the store's client installed, a game that is acquired, already
    /// owned or upcoming opens there, and so does any Steam game outside `Auto` mode: the call then
    /// returns at once, without reading anything again. An offer to finish at Epic, GOG or Steam in
    /// `Auto` mode always stays in razzia's window.
    async fn open_offer(&self, offer: OfferId) -> Result<(), ApiError>;
    /// "I added it": declared by the user. The offer becomes `already_owned` with `declared`, and
    /// counts in the history and the savings. Only in `Notify` mode or without a connected account,
    /// otherwise `Internal`; `Busy` during an attempt or a check of this store. No effect on a game
    /// the store already reports as owned.
    async fn mark_owned(&self, offer: OfferId) -> Result<(), ApiError>;
    /// Undoes "I added it": the offer gets its previous state back and leaves the history, without
    /// a new notification. `Internal` if the offer is not `declared` or has ended; `Busy` like
    /// `mark_owned`.
    async fn unmark_owned(&self, _offer: OfferId) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }
    /// "Don't show again": the offer leaves the snapshot, and is no longer announced, attempted or
    /// read again until it ends. The same game offered later shows up again. Allowed if the offer
    /// requires an action, has failed, or is for the user to add (like `mark_owned`), otherwise
    /// `Internal`; `Busy` during an attempt or a check of this store.
    ///
    /// Only exception: if ownership is observed, the game enters the history.
    async fn dismiss_offer(&self, _offer: OfferId) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }
    /// Undoes `dismiss_offer`: the offer comes back exactly as it was, without a new notification.
    /// `Internal` if it is not dismissed, or if it has ended.
    async fn restore_offer(&self, _offer: OfferId) -> Result<(), ApiError> {
        Err(ApiError::Internal)
    }
    /// Details of a known game, from a current offer or the history. Read from the database,
    /// otherwise requested once.
    async fn get_details(&self, _offer: OfferId) -> Result<GameDetails, ApiError> {
        Err(ApiError::Internal)
    }
    async fn save_settings(&self, settings: Settings) -> Result<(), ApiError>;

    /// "Search". The version found, or `None` if razzia is up to date. `Offline` if the releases
    /// cannot be reached, `Busy` if a search or an installation is running, `Internal` if
    /// [`AppSnapshot::update`] is `None`. Also works with `search_updates` set to false.
    ///
    /// Unreadable database (`get_snapshot` returns `Storage`): this command and `install_update`
    /// still work, and are the only ones.
    async fn search_update(&self) -> Result<Option<String>, ApiError> {
        Err(ApiError::Internal)
    }
    /// "Update". Without it, only the version found at startup is installed, if
    /// [`Settings::install_updates`] allows it. The application closes before any answer, so an
    /// answer is always an error, and nothing has changed then. `Busy` during a check, a claim or
    /// while a store window is open; `ClaimPending` after a final click whose attempt is not
    /// closed; `Offline` or `UpdateRefused` if the download fails.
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
    /// A single notification for all the games and DLC acquired during a check.
    Acquired { items: Vec<(OfferKind, String)> },
    Action {
        store: StoreId,
        /// `None`: the whole store is concerned, for example an expired session.
        item: Option<(OfferKind, String)>,
        reason: ActionReason,
    },
    /// "Notify only" mode.
    Available {
        offers: Vec<(StoreId, OfferKind, String)>,
    },
    /// New version of razzia. Once per version, restarts included.
    Update { version: String },
    /// First start of the version that razzia installed by itself.
    Updated { version: String },
}

/// Implemented by `src-tauri`, called by `core`.
pub trait Shell: Send + Sync {
    fn snapshot_changed(&self, snapshot: &AppSnapshot);
    fn notify(&self, notice: Notice);
    fn set_autostart(&self, enabled: bool);
    /// The store's client is installed. Read for every snapshot: the answer must be fast.
    fn client_installed(&self, _store: StoreId) -> bool {
        false
    }
    /// Shows the game in its store's client, without waiting. False if nothing opened.
    fn open_client(&self, _product: &ProductRef) -> bool {
        false
    }
}
