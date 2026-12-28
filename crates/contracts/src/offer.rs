use crate::money::Money;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum StoreId {
    Epic,
    Gog,
    Steam,
}

impl StoreId {
    pub const ALL: [StoreId; 3] = [StoreId::Epic, StoreId::Gog, StoreId::Steam];

    /// Seules boutiques dont un DLC est accepté. Ailleurs, `core` l'ignore et la base le refuse.
    pub fn offers_dlc(self) -> bool {
        self == StoreId::Steam
    }

    /// Valeur écrite en base et dans les identifiants.
    pub fn as_str(self) -> &'static str {
        match self {
            StoreId::Epic => "epic",
            StoreId::Gog => "gog",
            StoreId::Steam => "steam",
        }
    }
}

/// La v1 n'utilise que [`AccountId::default`], mais tout est déjà indexé par compte.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct AccountId(pub String);

impl Default for AccountId {
    fn default() -> Self {
        Self("default".into())
    }
}

/// `<boutique>:<product_ref>`, stable d'un contrôle à l'autre : c'est la clé de dédoublonnage.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct OfferId(pub String);

impl OfferId {
    pub fn new(store: StoreId, product_ref: &str) -> Self {
        Self(format!("{}:{product_ref}", store.as_str()))
    }
}

impl fmt::Display for OfferId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum OfferKind {
    Game,
    /// Emplacement « Mystery Game » d'Epic : affiché, jamais ajouté.
    Mystery,
    /// Contenu additionnel, chez Steam seulement ([`StoreId::offers_dlc`]). Ignoré tant que
    /// `Settings::include_dlc` est faux, et ajouté automatiquement seulement si le mode de la
    /// boutique est `Auto`.
    Dlc,
}

/// Jeu qu'un DLC complète.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct BaseGame {
    /// Référence chez la même boutique : `appid` pour Steam.
    pub product_ref: String,
    pub title: String,
    /// `None` : la boutique ne permet pas de trancher.
    pub is_free: Option<bool>,
}

/// Genre commun à toutes les boutiques, pour filtrer. Les noms affichés viennent de l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum Genre {
    Action,
    Adventure,
    Rpg,
    Strategy,
    Simulation,
    /// Réflexion.
    Puzzle,
    Platformer,
    Shooter,
    Racing,
    Sports,
    Horror,
    Casual,
    /// Récit.
    Narrative,
    /// Jeu de combat, à un contre un le plus souvent.
    Fighting,
    /// Vrai genre sans valeur à lui (musique, cartes, quiz…). Un genre inconnu n'est pas rendu.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum SourceId {
    EpicFeed,
    GogSections,
    SteamSearch,
    GamerPower,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct Offer {
    pub id: OfferId,
    pub store: StoreId,
    pub kind: OfferKind,
    pub title: String,
    /// Epic : slug de la page produit. GOG : identifiant du produit. Steam : `appid`.
    pub product_ref: String,
    /// Ce qu'il faut pour l'ajout. Epic : `<sandboxId>-<offerId>`. Steam : `subid`. GOG : `None`.
    pub claim_ref: Option<String>,
    pub page_url: String,
    pub cover_url: Option<String>,
    pub original_price: Option<Money>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub sources: Vec<SourceId>,
    /// Pour un DLC seulement, si la boutique le nomme.
    #[serde(default)]
    pub base_game: Option<BaseGame>,
}

impl Offer {
    pub fn is_live(&self, now: DateTime<Utc>) -> bool {
        self.starts_at.is_none_or(|s| s <= now) && self.ends_at.is_none_or(|e| now < e)
    }
}

/// `Detected → Confirmed → Claiming → Acquired`, et les sorties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum OfferState {
    Detected,
    Confirmed,
    Claiming,
    /// Possession relue auprès de la boutique. Un clic réussi ne suffit pas.
    Acquired,
    AlreadyOwned,
    ActionRequired,
    Failed,
    Expired,
}

impl OfferState {
    pub fn can_become(self, next: OfferState) -> bool {
        use OfferState::*;
        match self {
            Detected => matches!(
                next,
                Confirmed | AlreadyOwned | ActionRequired | Failed | Expired
            ),
            Confirmed => matches!(
                next,
                Claiming | AlreadyOwned | ActionRequired | Failed | Expired
            ),
            // `Confirmed` : simulation terminée ou arrêt avant le clic final.
            Claiming => matches!(
                next,
                Confirmed | Acquired | AlreadyOwned | ActionRequired | Failed | Expired
            ),
            ActionRequired => {
                matches!(next, Confirmed | Acquired | AlreadyOwned | Failed | Expired)
            }
            Failed => matches!(next, Confirmed | AlreadyOwned | ActionRequired | Expired),
            // La même offre peut revenir plus tard : nouveau cycle.
            Expired => matches!(next, Detected | AlreadyOwned),
            Acquired | AlreadyOwned => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum ActionReason {
    SessionExpired,
    Captcha,
    TwoFactor,
    /// La boutique demande d'accepter un texte que l'application ne reconnaît pas.
    AcceptTerms,
    /// La boutique affiche un refus après le clic final. La cause n'est pas connue avec certitude :
    /// ne pas l'inventer. Jamais recliqué, et une possession prouvée l'emporte.
    StoreRefused,
    /// Clic effectué mais possession non relue, par exemple après un crash.
    CheckPossession,
    /// GOG : un abonnement marketing activé par l'ajout n'a pas pu être retiré.
    MarketingOptOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum FailureReason {
    TotalUnreadable,
    TotalNotZero,
    /// GOG : l'annonce, le bandeau et l'offre ne désignent pas le même cadeau.
    ProofMismatch,
    /// Gratuit le temps d'un week-end, démo, free-to-play permanent, DLC.
    NotFreeToKeep,
    Unavailable,
    Network,
    /// La page ne ressemble plus à ce que le connecteur attend.
    StoreChanged,
    Internal,
}

#[cfg(test)]
mod tests {
    use super::OfferState::{self, *};

    const ALL: [OfferState; 8] = [
        Detected,
        Confirmed,
        Claiming,
        Acquired,
        AlreadyOwned,
        ActionRequired,
        Failed,
        Expired,
    ];

    #[test]
    fn owned_states_are_final() {
        for next in ALL {
            assert!(!Acquired.can_become(next));
            assert!(!AlreadyOwned.can_become(next));
        }
    }

    #[test]
    fn claiming_is_only_reached_from_confirmed() {
        for from in ALL {
            assert_eq!(from.can_become(Claiming), from == Confirmed, "{from:?}");
        }
    }

    #[test]
    fn acquired_requires_an_attempt_or_a_user_action() {
        for from in ALL {
            assert_eq!(
                from.can_become(Acquired),
                matches!(from, Claiming | ActionRequired),
                "{from:?}"
            );
        }
    }
}
