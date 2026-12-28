//! Qui a droit au clic final. Décidé à la compilation, jamais à l'exécution.

use crate::offer::OfferId;
use std::fmt;

/// Politique du clic final, appliquée par le garde de `razzia-core` et par lui seul.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickPolicy {
    /// Simulation : aucun clic final.
    Aucun,
    /// Cette offre exacte, un seul clic en tout, tous cycles confondus. Simulation pour le reste.
    /// Texte statique et non [`OfferId`] : la valeur vient du binaire, pas de l'exécution.
    Seulement(&'static str),
    /// Toutes les offres prouvées gratuites.
    Tous,
}

/// Politique de production : ouverte par l'auteur le 2026-12-28, après un ajout réel prouvé sur GOG
/// (prototype) et sur Epic (application). Pour l'essai d'un seul jeu, compiler avec
/// `RAZZIA_ESSAI=<boutique>:<référence>` ; une valeur vide ou mal formée arrête la compilation.
pub const CLICK_POLICY: ClickPolicy = ClickPolicy::Tous.with_trial(option_env!("RAZZIA_ESSAI"));

impl ClickPolicy {
    /// L'offre peut-elle être cliquée ? `Seulement` exige en plus qu'elle ne l'ait jamais été.
    pub fn allows(self, offer: &OfferId, clicked_before: bool) -> bool {
        match self {
            ClickPolicy::Aucun => false,
            ClickPolicy::Seulement(id) => offer.0 == id && !clicked_before,
            ClickPolicy::Tous => true,
        }
    }

    /// Ce que l'interface annonce : la simulation, sauf si toutes les offres sont permises.
    pub const fn dry_run(self) -> bool {
        !matches!(self, ClickPolicy::Tous)
    }

    const fn with_trial(self, trial: Option<&'static str>) -> Self {
        match trial {
            None => self,
            Some(id) => {
                assert!(
                    is_offer_id(id.as_bytes()),
                    "RAZZIA_ESSAI doit valoir <boutique>:<référence>, par exemple epic:mon-jeu"
                );
                ClickPolicy::Seulement(id)
            }
        }
    }
}

impl fmt::Display for ClickPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClickPolicy::Aucun => f.write_str("aucun"),
            ClickPolicy::Seulement(id) => write!(f, "seulement {id}"),
            ClickPolicy::Tous => f.write_str("tous"),
        }
    }
}

/// `epic:<slug>`, `gog:<nombre>` ou `steam:<nombre>`, rien autour.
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
    // Comme la recherche : une seule écriture par numéro, sans zéro initial.
    !text.is_empty() && !(digits_only && text[0] == b'0')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offer::StoreId;

    #[test]
    fn the_shipped_policy_is_open_and_the_variable_only_narrows_it() {
        assert_eq!(ClickPolicy::Aucun.with_trial(None), ClickPolicy::Aucun);
        assert_eq!(
            ClickPolicy::Tous.with_trial(Some("epic:a")),
            ClickPolicy::Seulement("epic:a")
        );
        // La constante livrée, quand les tests sont compilés sans la variable.
        if option_env!("RAZZIA_ESSAI").is_none() {
            assert_eq!(CLICK_POLICY, ClickPolicy::Tous);
        }
        assert!(!ClickPolicy::Aucun.allows(&OfferId::new(StoreId::Epic, "a"), false));
    }

    #[test]
    fn a_well_formed_trial_names_one_offer() {
        for id in ["epic:bunnyhop-a179fb", "gog:1207659803", "steam:440"] {
            let policy = ClickPolicy::Aucun.with_trial(Some(id));
            assert_eq!(policy, ClickPolicy::Seulement(id));
            assert_eq!(policy.to_string(), format!("seulement {id}"));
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
            "gog:jeu",
            "gog:042",
            "steam:",
            "itch:jeu",
            "tous",
        ] {
            assert!(!is_offer_id(id.as_bytes()), "{id:?}");
        }
    }

    #[test]
    #[should_panic(expected = "RAZZIA_ESSAI")]
    fn a_malformed_trial_stops_the_compilation() {
        // Évaluée dans une constante, cette panique est une erreur de compilation.
        let _ = ClickPolicy::Aucun.with_trial(Some(""));
    }

    #[test]
    fn a_trial_allows_one_exact_offer_once() {
        let policy = ClickPolicy::Seulement("epic:a");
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
        assert!(ClickPolicy::Aucun.dry_run());
        assert!(ClickPolicy::Seulement("epic:a").dry_run());
        assert!(!ClickPolicy::Tous.dry_run());
    }
}
