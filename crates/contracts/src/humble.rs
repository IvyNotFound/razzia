//! Clés d'un abonnement Humble Bundle. razzia lit la liste à la demande et prépare la page
//! d'activation. L'utilisateur révèle, accepte et valide toujours lui-même.

use crate::{
    offer::AccountId,
    site::{Account, SiteId},
    store::StoreError,
};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fmt, hint,
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use ts_rs::TS;

/// Une clé révélée ne reste pas en mémoire plus longtemps.
pub const KEY_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// Le presse-papiers est vidé après ce délai, si rien d'autre n'y a été copié.
pub const CLIPBOARD_LIFETIME: Duration = Duration::from_secs(60);

// --- Liste ---

/// Stable d'une lecture à l'autre. Jamais une clé, ni un lien d'activation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct HumbleItemId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum KeyPlatform {
    Steam,
    Gog,
    BattleNet,
    Unknown,
}

impl KeyPlatform {
    /// GOG : fermé tant que ses conditions d'utilisation ne sont pas vérifiées.
    pub fn allows_fill(self) -> bool {
        matches!(self, KeyPlatform::Steam | KeyPlatform::BattleNet)
    }

    pub fn site(self) -> Option<SiteId> {
        match self {
            KeyPlatform::Steam => Some(SiteId::Steam),
            KeyPlatform::Gog => Some(SiteId::Gog),
            KeyPlatform::BattleNet => Some(SiteId::BattleNet),
            KeyPlatform::Unknown => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum KeyExpiry {
    None,
    On {
        /// Dernier jour, tel qu'affiché par Humble.
        date: NaiveDate,
    },
    /// Une date est affichée, mais pas comprise.
    Unreadable,
}

/// Ce qui n'est sûrement pas un jeu n'est pas transmis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum KeyKind {
    Game,
    Unsure,
}

/// `Unknown` est affiché comme tel, jamais traité comme « non ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum Known {
    Yes,
    No,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct HumbleItem {
    pub id: HumbleItemId,
    pub title: String,
    /// Mois ou lot d'origine.
    pub from: Option<String>,
    pub platform: KeyPlatform,
    pub expiry: KeyExpiry,
    pub kind: KeyKind,
    /// Lot, groupe ou mois : ses jeux ne sont visibles qu'en l'ouvrant.
    pub bundle: bool,
    /// Sans clé : révéler ajoute aussitôt le jeu au compte lié chez Humble. À dire avant d'ouvrir.
    pub keyless: bool,
    /// Le jeu est déjà dans la bibliothèque de la plateforme.
    pub owned: Known,
}

/// Où en est un jeu, d'après ce que razzia a vu ou ce que l'utilisateur a répondu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum HumbleState {
    Available,
    /// Clé révélée, arrivée du jeu non prouvée : demander à l'utilisateur.
    ToCheck,
    /// Relu dans la bibliothèque, ou déclaré par l'utilisateur.
    Owned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct HumbleEntry {
    pub item: HumbleItem,
    pub state: HumbleState,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct HumbleList {
    /// Dernière lecture complète chez Humble. `None` : jamais lue.
    pub read_at: Option<DateTime<Utc>>,
    /// Dans l'ordre de Humble. Un jeu à vérifier reste, même si Humble ne le montre plus.
    pub entries: Vec<HumbleEntry>,
}

// --- Réglage de l'activation ---

/// Ce que razzia fait de la clé sur la page d'activation. Dans les deux cas, l'utilisateur coche et
/// valide lui-même.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum ActivationMode {
    /// La page s'ouvre nue, l'utilisateur copie et colle. razzia ne lit rien ensuite.
    #[default]
    Copy,
    /// razzia remplit le champ, puis relit la bibliothèque à la fermeture. Refusé pour GOG :
    /// [`KeyPlatform::allows_fill`].
    Fill,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export, export_to = "contract.ts")]
pub struct ActivationChoice {
    pub mode: ActivationMode,
    /// Accord donné pour `Fill` sur cette plateforme. Mêmes règles que
    /// [`crate::api::Settings::humble_consent_at`].
    pub consent_at: Option<DateTime<Utc>>,
}

/// Un choix et un accord par plateforme.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export, export_to = "contract.ts")]
pub struct ActivationChoices {
    pub steam: ActivationChoice,
    pub gog: ActivationChoice,
    pub battle_net: ActivationChoice,
}

impl ActivationChoices {
    /// Le réglage, borné par ce que la plateforme permet.
    pub fn mode(&self, platform: KeyPlatform) -> ActivationMode {
        if !platform.allows_fill() {
            return ActivationMode::Copy;
        }
        match platform {
            KeyPlatform::Steam => self.steam.mode,
            KeyPlatform::Gog => self.gog.mode,
            KeyPlatform::BattleNet => self.battle_net.mode,
            KeyPlatform::Unknown => ActivationMode::Copy,
        }
    }
}

/// Garde la première date d'un accord, et l'efface quand il est retiré.
pub(crate) fn date_consent(
    given: bool,
    known: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    given.then(|| known.unwrap_or(now))
}

// --- Instantané ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum HumbleTask {
    Listing,
    /// Fenêtre de la fiche ou de l'activation ouverte.
    Opening,
}

/// Une clé attend en mémoire. L'interface sait qu'elle existe, jamais ce qu'elle contient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct KeyReady {
    pub item: HumbleItemId,
    pub platform: KeyPlatform,
    pub expires_at: DateTime<Utc>,
    /// Le champ de la page a été rempli. `None` tant qu'une page à remplir est ouverte ; `false`
    /// aussitôt en mode `copy`.
    pub filled: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct HumbleStatus {
    pub task: Option<HumbleTask>,
    pub key: Option<KeyReady>,
}

/// Résultat de `humble_open`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum Redeemed {
    /// Aucune clé révélée. Un jeu sans clé finit toujours ainsi.
    Nothing,
    ToCheck,
    /// La page demandait de payer : razzia l'a fermée. La clé reste à copier, et le jeu à vérifier.
    PaymentShown,
    /// Seulement après relecture de la bibliothèque.
    Owned,
}

// --- Secrets ---

/// Clé d'activation. Ni clonable, ni sérialisable, ni affichable, effacée à la destruction. Elle ne
/// traverse jamais l'IPC et n'atteint ni la base, ni le journal, ni une adresse.
///
/// ```compile_fail,E0599
/// let key = razzia_contracts::humble::SecretKey::new("AAAAA-BBBBB".into()).unwrap();
/// let copy = key.clone();
/// ```
/// ```compile_fail,E0277
/// fn send<T: serde::Serialize>(_: T) {}
/// send(razzia_contracts::humble::SecretKey::new("AAAAA-BBBBB".into()).unwrap());
/// ```
/// ```compile_fail,E0277
/// let key = razzia_contracts::humble::SecretKey::new("AAAAA-BBBBB".into()).unwrap();
/// println!("{key}");
/// ```
pub struct SecretKey(Secret);

impl SecretKey {
    /// `None` si ce n'est pas une clé plausible. La forme exacte dépend de la plateforme, et se
    /// vérifie avant. Le texte refusé est effacé aussi.
    pub fn new(key: String) -> Option<Self> {
        let key = Secret::new(key);
        let plain = |c: u8| c.is_ascii_alphanumeric() || c == b'-';
        let text = key.0.as_slice();
        ((5..=64).contains(&text.len()) && text.iter().all(|c| plain(*c))).then_some(Self(key))
    }

    /// Pour remplir le champ de la page ou le presse-papiers. Ne garde pas de copie.
    pub fn expose(&self) -> &str {
        self.0.expose()
    }
}

/// Lien qui active le jeu à lui seul. Aussi secret qu'une clé.
///
/// ```compile_fail,E0277
/// fn send<T: serde::Serialize>(_: T) {}
/// send(razzia_contracts::humble::ActivationLink::new("https://example.test/x".into()).unwrap());
/// ```
pub struct ActivationLink(Secret);

impl ActivationLink {
    /// `None` hors `https`. L'hôte et le chemin se vérifient avant.
    pub fn new(link: String) -> Option<Self> {
        let link = Secret::new(link);
        let plain = link.0.iter().all(u8::is_ascii_graphic);
        (link.0.starts_with(b"https://") && plain).then_some(Self(link))
    }

    pub fn expose(&self) -> &str {
        self.0.expose()
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey(masquée)")
    }
}

impl fmt::Debug for ActivationLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ActivationLink(masqué)")
    }
}

struct Secret(Vec<u8>);

impl Secret {
    /// Reprend le tampon du texte, sans le copier.
    fn new(text: String) -> Self {
        Self(text.into_bytes())
    }

    fn expose(&self) -> &str {
        // Toujours de l'UTF-8 : le contenu vient d'un `String` et ne change pas.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }

    fn erase(&mut self) {
        // Toute la capacité, pas seulement le texte.
        self.0.clear();
        self.0.resize(self.0.capacity(), 0);
        // Sans cela, le compilateur pourrait supprimer une écriture que personne ne relit.
        hint::black_box(&mut self.0);
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.erase();
    }
}

#[derive(Debug)]
pub enum Revealed {
    Link(ActivationLink),
    Code(SecretKey),
}

impl Revealed {
    pub fn expose(&self) -> &str {
        match self {
            Revealed::Link(link) => link.expose(),
            Revealed::Code(key) => key.expose(),
        }
    }
}

/// Clé en attente, partagée entre `core` et la page d'activation. `core` peut l'effacer à tout
/// moment, même pendant que la page est ouverte.
#[derive(Debug)]
pub struct HeldKey(Mutex<Option<Revealed>>);

impl HeldKey {
    pub fn new(key: Revealed) -> Self {
        Self(Mutex::new(Some(key)))
    }

    /// À appeler au dernier moment. `None` si la clé a été effacée.
    pub fn read<T>(&self, f: impl FnOnce(&Revealed) -> T) -> Option<T> {
        self.lock().as_ref().map(f)
    }

    pub fn erase(&self) {
        self.lock().take();
    }

    fn lock(&self) -> MutexGuard<'_, Option<Revealed>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// --- Connecteurs ---

/// Humble. Toute webview créée par une méthode est détruite avant son retour, erreurs comprises.
#[async_trait]
pub trait KeyLibrary: Account {
    /// Caché, seulement à la demande de l'utilisateur. Une liste incomplète est une erreur, une
    /// session expirée aussi : [`StoreError::Action`], jamais une liste vide.
    async fn list(&self, account: &AccountId) -> Result<Vec<HumbleItem>, StoreError>;

    /// Visible. L'utilisateur révèle lui-même. Rend la main dès qu'une clé sûre est affichée, ou à
    /// la fermeture : `None`.
    async fn open_item(
        &self,
        account: &AccountId,
        item: &HumbleItem,
    ) -> Result<Option<Revealed>, StoreError>;
}

/// Mode d'une activation. En `Copy`, le connecteur ne reçoit pas la clé : il ne peut pas remplir.
#[derive(Debug, Clone, Copy)]
pub enum ActivateWith<'a> {
    Copy,
    Fill(&'a HeldKey),
}

/// Page d'activation d'une plateforme.
#[async_trait]
pub trait Activation: Account {
    /// Visible. `Copy` : ouvre la page exacte, sans aucun script qui la lise ou la modifie, et rend
    /// [`Filled::No`]. `Fill` : attend la connexion, puis remplit le champ s'il est vide. Ne coche
    /// et ne valide jamais rien : l'utilisateur termine, et la méthode rend la main à la fermeture.
    async fn activate(
        &self,
        account: &AccountId,
        with: ActivateWith<'_>,
    ) -> Result<Filled, StoreError>;

    /// Appelé seulement après un `Fill`. `Yes` ou `No` seulement si un seul jeu du catalogue porte exactement ce titre.
    async fn owns_title(&self, account: &AccountId, title: &str) -> Result<Known, StoreError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filled {
    Yes,
    No,
    /// La page affiche un montant ou un moyen de paiement. Le connecteur l'a fermée aussitôt, sans
    /// rien y lire d'autre.
    PaymentShown,
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "AAAAA-BBBBB-CCCCC";

    fn code() -> SecretKey {
        SecretKey::new(KEY.into()).unwrap()
    }

    #[test]
    fn a_secret_never_shows_up_in_a_log() {
        let link = "https://example.test/activer?code=AAAAA";
        let link = Revealed::Link(ActivationLink::new(link.into()).unwrap());
        let held = HeldKey::new(Revealed::Code(code()));
        for text in [format!("{link:?}"), format!("{held:#?}")] {
            assert!(text.contains("masqu"), "{text}");
            assert!(!text.contains("AAAAA"), "{text}");
        }
    }

    #[test]
    fn a_secret_is_erased_with_its_whole_buffer() {
        let mut text = String::with_capacity(64);
        text.push_str(KEY);
        let mut secret = Secret::new(text);
        assert_eq!(secret.expose(), KEY);
        secret.erase();
        assert_eq!(secret.0.len(), secret.0.capacity());
        assert!(secret.0.iter().all(|b| *b == 0));
    }

    #[test]
    fn implausible_secrets_are_refused() {
        for bad in [
            "",
            "ABC",
            "AAAAA BBBBB",
            "clé-éééé",
            "https://example.test/",
        ] {
            assert!(SecretKey::new(bad.into()).is_none(), "{bad}");
        }
        for bad in ["http://example.test/", "https://a b", "javascript:1"] {
            assert!(ActivationLink::new(bad.into()).is_none(), "{bad}");
        }
    }

    #[test]
    fn an_erased_key_cannot_be_read() {
        let held = HeldKey::new(Revealed::Code(code()));
        assert_eq!(held.read(|k| k.expose().len()), Some(KEY.len()));
        held.erase();
        assert!(held.read(|_| ()).is_none());
    }
}
