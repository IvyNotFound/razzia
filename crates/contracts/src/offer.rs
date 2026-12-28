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

    /// The only stores where a DLC is accepted. Elsewhere, `core` ignores it and the database
    /// refuses it.
    pub fn offers_dlc(self) -> bool {
        self == StoreId::Steam
    }

    /// Value written in the database and in identifiers.
    pub fn as_str(self) -> &'static str {
        match self {
            StoreId::Epic => "epic",
            StoreId::Gog => "gog",
            StoreId::Steam => "steam",
        }
    }
}

/// v1 only uses [`AccountId::default`], but everything is already indexed by account.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct AccountId(pub String);

impl Default for AccountId {
    fn default() -> Self {
        Self("default".into())
    }
}

/// `<store>:<product_ref>`, stable from one check to the next: this is the deduplication key.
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
    /// Epic's "Mystery Game" slot: shown, never added.
    Mystery,
    /// Additional content, at Steam only ([`StoreId::offers_dlc`]). Ignored while
    /// `Settings::include_dlc` is false, and added automatically only if the store's mode is
    /// `Auto`.
    Dlc,
}

/// Game that a DLC extends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct BaseGame {
    /// Reference at the same store: `appid` for Steam.
    pub product_ref: String,
    pub title: String,
    /// `None`: the store does not let us decide.
    pub is_free: Option<bool>,
}

/// Genre common to all stores, for filtering. The displayed names come from the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum Genre {
    Action,
    Adventure,
    Rpg,
    Strategy,
    Simulation,
    /// Thinking games.
    Puzzle,
    Platformer,
    Shooter,
    Racing,
    Sports,
    Horror,
    Casual,
    /// Story-driven.
    Narrative,
    /// Fighting game, most often one against one.
    Fighting,
    /// A real genre without a value of its own (music, cards, quiz…). An unknown genre is not
    /// returned.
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
    /// Epic: slug of the product page. GOG: product identifier. Steam: `appid`.
    pub product_ref: String,
    /// What the claim needs. Epic: `<sandboxId>-<offerId>`. Steam: `subid`. GOG: `None`.
    pub claim_ref: Option<String>,
    pub page_url: String,
    pub cover_url: Option<String>,
    pub original_price: Option<Money>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub sources: Vec<SourceId>,
    /// For a DLC only, if the store names it.
    #[serde(default)]
    pub base_game: Option<BaseGame>,
}

impl Offer {
    pub fn is_live(&self, now: DateTime<Utc>) -> bool {
        self.starts_at.is_none_or(|s| s <= now) && self.ends_at.is_none_or(|e| now < e)
    }
}

/// `Detected → Confirmed → Claiming → Acquired`, and the ways out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum OfferState {
    Detected,
    Confirmed,
    Claiming,
    /// Ownership read back from the store. A successful click is not enough.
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
            // `Confirmed`: simulation finished, or stopped before the final click.
            Claiming => matches!(
                next,
                Confirmed | Acquired | AlreadyOwned | ActionRequired | Failed | Expired
            ),
            ActionRequired => {
                matches!(next, Confirmed | Acquired | AlreadyOwned | Failed | Expired)
            }
            Failed => matches!(next, Confirmed | AlreadyOwned | ActionRequired | Expired),
            // The same offer may come back later: new cycle.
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
    /// The store asks to accept a text the application does not recognize.
    AcceptTerms,
    /// The store shows a refusal after the final click. The cause is not known for certain: do not
    /// make one up. Never clicked again, and a proven ownership wins.
    StoreRefused,
    /// Clicked but ownership not read back, for example after a crash.
    CheckPossession,
    /// GOG: a marketing subscription enabled by the claim could not be removed.
    MarketingOptOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "contract.ts")]
pub enum FailureReason {
    TotalUnreadable,
    TotalNotZero,
    /// GOG: the announcement, the banner and the offer do not name the same giveaway.
    ProofMismatch,
    /// Free for a weekend, demo, permanent free-to-play, DLC.
    NotFreeToKeep,
    Unavailable,
    Network,
    /// The page no longer looks like what the connector expects.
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
