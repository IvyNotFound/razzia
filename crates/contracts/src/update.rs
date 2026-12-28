//! Mise à jour de razzia lui-même, depuis ses releases GitHub.
//!
//! `core` décide quand : recherche au démarrage, puis une fois par jour au plus ; jamais
//! d'installation sans demande, ni pendant qu'un contrôle ou un ajout est en cours. `src-tauri`
//! télécharge, vérifie la signature et installe.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use ts_rs::TS;

/// Écart entre deux recherches automatiques tant que l'application tourne.
pub const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum UpdateStage {
    Idle,
    Searching,
    /// Téléchargement et vérification. Aucun contrôle ni ajout ne commence.
    Downloading,
    /// L'application va se fermer, puis revenir.
    Installing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct UpdateView {
    /// Version qui tourne.
    pub current: String,
    /// Version plus récente, trouvée et pas encore installée.
    pub available: Option<String>,
    pub stage: UpdateStage,
}

/// Aucune de ces erreurs ne s'affiche après une recherche automatique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    /// Hors ligne, GitHub en panne ou qui refuse, délai dépassé ou téléchargement coupé.
    #[error("releases injoignables")]
    Network,
    /// Signature absente ou fausse, fichier abîmé, ou version signée différente de celle annoncée.
    #[error("mise à jour refusée : signature invalide")]
    Refused,
    #[error("installation impossible")]
    Internal,
}

/// Implémenté par `src-tauri`, appelé par `core`. Absent d'un build d'essai et d'un programme qui
/// n'a pas été installé : rien n'est alors cherché.
#[async_trait]
pub trait Updater: Send + Sync {
    /// Version plus récente que celle qui tourne. `None` : la dernière release n'est pas plus récente.
    /// Sans aucune release, `None` aussi. GitHub joint mais en panne : `Network`.
    async fn find(&self) -> Result<Option<String>, UpdateError>;

    /// Télécharge et vérifie la version rendue par `find`. Rien n'est lancé ni écrit.
    async fn download(&self) -> Result<(), UpdateError>;

    /// Lance l'installation, puis ferme l'application : ne rend la main qu'en cas d'échec. `core` a
    /// déjà rangé son état comme pour [`crate::api::SystemSignal::Shutdown`]. Au retour, la fenêtre
    /// ne s'ouvre que si elle l'était.
    fn install(&self) -> UpdateError;
}
