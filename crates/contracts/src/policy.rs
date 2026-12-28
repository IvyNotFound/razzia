//! Who may make the final click. Decided at compile time, never at run time.

use crate::offer::OfferId;
use std::fmt;

/// Final click policy, applied by the guard of `razzia-core` and by nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickPolicy {
    /// Simulation: no final click.
    Never,
    /// This exact offer, one click in total, across all cycles. Simulation for the rest. A static
    /// text and not an [`OfferId`]: the value comes from the binary, not from the run.
    Only(&'static str),
    /// Every offer proven free.
    All,
}

/// Production policy: opened by the author on 2026-12-28, after a real proven claim on GOG
/// (prototype) and on Epic (application). To try a single game, compile with
/// `RAZZIA_TRIAL=<store>:<reference>`; an empty or malformed value stops the compilation.
pub const CLICK_POLICY: ClickPolicy = ClickPolicy::All.with_trial(option_env!("RAZZIA_TRIAL"));

impl ClickPolicy {
    /// May the offer be clicked? `Only` also requires that it was never clicked before.
    pub fn allows(self, offer: &OfferId, clicked_before: bool) -> bool {
        match self {
            ClickPolicy::Never => false,
            ClickPolicy::Only(id) => offer.0 == id && !clicked_before,
            ClickPolicy::All => true,
        }
    }

    /// What the UI announces: the simulation, unless every offer is allowed.
    pub const fn dry_run(self) -> bool {
        !matches!(self, ClickPolicy::All)
    }

    const fn with_trial(self, trial: Option<&'static str>) -> Self {
        match trial {
            None => self,
            Some(id) => {
                assert!(
                    is_offer_id(id.as_bytes()),
                    "RAZZIA_TRIAL must be <store>:<reference>, for example epic:my-game"
                );
                ClickPolicy::Only(id)
            }
        }
    }
}

impl fmt::Display for ClickPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClickPolicy::Never => f.write_str("none"),
            ClickPolicy::Only(id) => write!(f, "only {id}"),
            ClickPolicy::All => f.write_str("all"),
        }
    }
}

/// `epic:<slug>`, `gog:<number>` or `steam:<number>`, with nothing around.
const fn is_offer_id(id: &[u8]) -> bool {
    match id {
        [b'e', b'p', b'i', b'c', b':', slug @ ..] => is_reference(slug, false),
        [b'g', b'o', b'g', b':', number @ ..]
        | [b's', b't', b'e', b'a', b'm', b':', number @ ..] => is_reference(number, true),
        _ => false,
    }
}

pub(crate) const fn is_reference(text: &[u8], digits_only: bool) -> bool {
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        let slug = c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
        if !(c.is_ascii_digit() || (slug && !digits_only)) {
            return false;
        }
        i += 1;
    }
    // Like the search: a single spelling per number, without a leading zero.
    !text.is_empty() && !(digits_only && text[0] == b'0')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offer::StoreId;

    #[test]
    fn the_shipped_policy_is_open_and_the_variable_only_narrows_it() {
        assert_eq!(ClickPolicy::Never.with_trial(None), ClickPolicy::Never);
        assert_eq!(
            ClickPolicy::All.with_trial(Some("epic:a")),
            ClickPolicy::Only("epic:a")
        );
        // The shipped constant, when the tests are compiled without the variable.
        if option_env!("RAZZIA_TRIAL").is_none() {
            assert_eq!(CLICK_POLICY, ClickPolicy::All);
        }
        assert!(!ClickPolicy::Never.allows(&OfferId::new(StoreId::Epic, "a"), false));
    }

    #[test]
    fn a_well_formed_trial_names_one_offer() {
        for id in ["epic:bunnyhop-a179fb", "gog:1207659803", "steam:440"] {
            let policy = ClickPolicy::Never.with_trial(Some(id));
            assert_eq!(policy, ClickPolicy::Only(id));
            assert_eq!(policy.to_string(), format!("only {id}"));
        }
    }

    #[test]
    fn an_empty_or_malformed_trial_is_rejected() {
        for id in [
            "",
            " ",
            "epic",
            "epic:",
            ":bunnyhop",
            "bunnyhop-a179fb",
            "Epic:bunnyhop",
            "epic: bunnyhop",
            "epic:bunnyhop ",
            "epic:a,epic:b",
            "epic:a:b",
            "epic:*",
            "epic:é",
            "gog:game",
            "gog:042",
            "steam:",
            "itch:game",
            "all",
        ] {
            assert!(!is_offer_id(id.as_bytes()), "{id:?}");
        }
    }

    #[test]
    #[should_panic(expected = "RAZZIA_TRIAL")]
    fn a_malformed_trial_stops_the_compilation() {
        // Evaluated in a constant, this panic is a compilation error.
        let _ = ClickPolicy::Never.with_trial(Some(""));
    }

    #[test]
    fn a_trial_allows_one_exact_offer_once() {
        let policy = ClickPolicy::Only("epic:a");
        assert!(policy.allows(&OfferId::new(StoreId::Epic, "a"), false));
        assert!(!policy.allows(&OfferId::new(StoreId::Epic, "a"), true));
        for (store, reference) in [
            (StoreId::Epic, "ab"),
            (StoreId::Epic, "A"),
            (StoreId::Epic, ""),
            (StoreId::Gog, "a"),
            (StoreId::Steam, "a"),
        ] {
            assert!(!policy.allows(&OfferId::new(store, reference), false));
        }
    }

    #[test]
    fn only_the_open_policy_ends_the_simulation() {
        assert!(ClickPolicy::Never.dry_run());
        assert!(ClickPolicy::Only("epic:a").dry_run());
        assert!(!ClickPolicy::All.dry_run());
    }
}
