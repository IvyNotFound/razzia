use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Montant en centimes. Jamais de flottant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "contract.ts")]
pub struct Money {
    pub minor: u32,
    /// Code ISO 4217, par exemple `EUR`.
    pub currency: String,
}

/// Vrai seulement si le texte contient exactement un montant et que ce montant vaut 0.
///
/// Volontairement strict : au moindre doute, la réponse est `false` et l'ajout est abandonné.
/// « Gratuit » seul ne suffit pas, il faut un montant chiffré.
pub fn is_exactly_zero(raw: &str) -> bool {
    let text: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let symbols = ["€", "$", "£", "EUR", "USD", "GBP"];
    let Some(amount) = symbols
        .iter()
        .find_map(|s| text.strip_suffix(s).or_else(|| text.strip_prefix(s)))
    else {
        return false;
    };
    let (whole, cents) = match amount.split_once([',', '.']) {
        Some((w, c)) => (w, Some(c)),
        None => (amount, None),
    };
    // Steam écrit « 0,--€ » pour zéro centime.
    whole == "0" && cents.is_none_or(|c| c == "00" || c == "--")
}

#[cfg(test)]
mod tests {
    use super::is_exactly_zero;

    #[test]
    fn accepts_only_an_explicit_zero() {
        for ok in [
            "0,00 €",
            "0,--€",
            "0,00\u{a0}€",
            "€0.00",
            "$0.00",
            "0 €",
            "0,00EUR",
        ] {
            assert!(is_exactly_zero(ok), "{ok}");
        }
    }

    #[test]
    fn rejects_everything_else() {
        for ko in [
            "",
            " ",
            "€",
            "Gratuit",
            "Free",
            "0",
            "0,00",
            "0,01 €",
            "0,99 €",
            "10,00 €",
            "1,99 €",
            "00,00 €",
            "0,0 €",
            "0,000 €",
            "-0,00 €",
            "8,99 € 0,00 €",
            "0,00 € 8,99 €",
            "0,00 € + TVA",
            "0,00 €/mois",
            "O,00 €",
            "0,00 ¥",
            "٠,٠٠ €",
        ] {
            assert!(!is_exactly_zero(ko), "{ko}");
        }
    }
}
