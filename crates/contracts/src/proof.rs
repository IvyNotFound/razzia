use crate::{
    money::is_exactly_zero,
    offer::{FailureReason, Offer, StoreId},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Ce que le connecteur a lu sur la page juste avant le clic final.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FreeProof {
    /// Epic et Steam : total affiché, texte brut.
    Total { raw: Option<String> },
    /// GOG n'affiche aucun total à 0 : annonce de l'API et bandeau de la page doivent concorder.
    GogGiveaway {
        announced_product_id: String,
        announced_title: String,
        announced_slug: String,
        ends_at: DateTime<Utc>,
        giveaway_count: u32,
        banner_title: String,
        banner_slug: String,
        banner_has_payment_link: bool,
    },
}

impl FreeProof {
    /// Seule fonction autorisée à conclure « c'est gratuit ». Toute hésitation est un refus.
    pub fn verify(&self, offer: &Offer, now: DateTime<Utc>) -> Result<(), FailureReason> {
        if !offer.is_live(now) {
            return Err(FailureReason::Unavailable);
        }
        match (self, offer.store) {
            (FreeProof::Total { raw }, StoreId::Epic | StoreId::Steam) => {
                match raw.as_deref().map(str::trim) {
                    None | Some("") => Err(FailureReason::TotalUnreadable),
                    Some(t) if is_exactly_zero(t) => Ok(()),
                    Some(t) if t.chars().any(|c| c.is_ascii_digit()) => {
                        Err(FailureReason::TotalNotZero)
                    }
                    Some(_) => Err(FailureReason::TotalUnreadable),
                }
            }
            (
                FreeProof::GogGiveaway {
                    announced_product_id,
                    announced_title,
                    announced_slug,
                    ends_at,
                    giveaway_count,
                    banner_title,
                    banner_slug,
                    banner_has_payment_link,
                },
                StoreId::Gog,
            ) => {
                if now >= *ends_at {
                    return Err(FailureReason::Unavailable);
                }
                let same_game = *announced_product_id == offer.product_ref
                    && !announced_slug.is_empty()
                    && announced_slug == banner_slug
                    && !announced_title.is_empty()
                    && announced_title == banner_title;
                if same_game && *giveaway_count == 1 && !banner_has_payment_link {
                    Ok(())
                } else {
                    Err(FailureReason::ProofMismatch)
                }
            }
            _ => Err(FailureReason::ProofMismatch),
        }
    }
}

/// Titre français de la renonciation affichée par Epic après le clic final.
const EPIC_WAIVER_TITLE: &str = "Informations sur le droit de rétractation";
/// Empreinte du texte que l'auteur a accepté le 2026-12-27, sans son lien « En savoir plus ».
/// Il porte sur la perte du délai de 14 jours, et sur rien d'autre.
const EPIC_WAIVER_FINGERPRINT: u64 = 0xb34a_c5a8_4d5a_5e8e;

/// Seul texte que l'application a le droit d'accepter à la place de l'utilisateur, et
/// uniquement après un total vérifié à 0. Un mot de différence : [`ActionReason::AcceptTerms`].
///
/// [`ActionReason::AcceptTerms`]: crate::offer::ActionReason::AcceptTerms
pub fn is_epic_withdrawal_waiver(title: &str, body: &str) -> bool {
    title
        .split_whitespace()
        .eq(EPIC_WAIVER_TITLE.split_whitespace())
        && fingerprint(body) == EPIC_WAIVER_FINGERPRINT
}

/// Empreinte de la mention affichée sous le bouton final d'Epic, relevée le 2026-12-27 : cliquer
/// revient à affirmer avoir plus de 18 ans, et la phrase renvoie au CLUF.
const EPIC_ORDER_NOTICE_FINGERPRINT: u64 = 0x4546_f6e3_7019_0edc;

/// Seule mention légale sous laquelle le bouton final peut être cliqué. Elle engage
/// l'utilisateur : un mot de différence, et c'est à lui de décider ([`ActionReason::AcceptTerms`]).
///
/// [`ActionReason::AcceptTerms`]: crate::offer::ActionReason::AcceptTerms
pub fn is_epic_order_notice(text: &str) -> bool {
    fingerprint(text) == EPIC_ORDER_NOTICE_FINGERPRINT
}

/// FNV-1a sur le texte, espaces normalisés. Détecte un changement, ne protège pas d'un faussaire :
/// la page vient déjà de la boutique.
fn fingerprint(text: &str) -> u64 {
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ").bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offer::{OfferId, OfferKind};
    use chrono::TimeDelta;

    fn now() -> DateTime<Utc> {
        "2026-12-27T18:00:00Z".parse().unwrap()
    }

    fn offer(store: StoreId) -> Offer {
        Offer {
            id: OfferId::new(store, "42"),
            store,
            kind: OfferKind::Game,
            title: "Jeu".into(),
            product_ref: "42".into(),
            claim_ref: None,
            page_url: "https://example.test/".into(),
            cover_url: None,
            original_price: None,
            starts_at: None,
            ends_at: Some(now() + TimeDelta::hours(1)),
            sources: vec![],
            base_game: None,
        }
    }

    fn total(raw: &str) -> FreeProof {
        FreeProof::Total {
            raw: Some(raw.into()),
        }
    }

    fn giveaway(edit: impl FnOnce(&mut FreeProof)) -> FreeProof {
        let mut p = FreeProof::GogGiveaway {
            announced_product_id: "42".into(),
            announced_title: "Jeu".into(),
            announced_slug: "jeu".into(),
            ends_at: now() + TimeDelta::hours(1),
            giveaway_count: 1,
            banner_title: "Jeu".into(),
            banner_slug: "jeu".into(),
            banner_has_payment_link: false,
        };
        edit(&mut p);
        p
    }

    #[test]
    fn zero_total_is_accepted() {
        assert_eq!(total("0,00 €").verify(&offer(StoreId::Epic), now()), Ok(()));
        assert_eq!(total("0,--€").verify(&offer(StoreId::Steam), now()), Ok(()));
    }

    #[test]
    fn non_zero_or_unreadable_total_is_refused() {
        let epic = offer(StoreId::Epic);
        assert_eq!(
            total("4,49 €").verify(&epic, now()),
            Err(FailureReason::TotalNotZero)
        );
        assert_eq!(
            total("Gratuit").verify(&epic, now()),
            Err(FailureReason::TotalUnreadable)
        );
        assert_eq!(
            total("  ").verify(&epic, now()),
            Err(FailureReason::TotalUnreadable)
        );
        assert_eq!(
            FreeProof::Total { raw: None }.verify(&epic, now()),
            Err(FailureReason::TotalUnreadable)
        );
    }

    #[test]
    fn offer_expiring_during_the_claim_is_refused() {
        let later = now() + TimeDelta::hours(1);
        assert_eq!(
            total("0,00 €").verify(&offer(StoreId::Epic), later),
            Err(FailureReason::Unavailable)
        );
        assert_eq!(
            giveaway(|_| ()).verify(&offer(StoreId::Gog), later),
            Err(FailureReason::Unavailable)
        );
    }

    #[test]
    fn gog_giveaway_must_match_on_every_point() {
        let gog = offer(StoreId::Gog);
        assert_eq!(giveaway(|_| ()).verify(&gog, now()), Ok(()));
        type Edit = fn(&mut FreeProof);
        let edits: [Edit; 6] = [
            |p| {
                if let FreeProof::GogGiveaway {
                    announced_product_id,
                    ..
                } = p
                {
                    *announced_product_id = "7".into()
                }
            },
            |p| {
                if let FreeProof::GogGiveaway { banner_title, .. } = p {
                    *banner_title = "Autre".into()
                }
            },
            |p| {
                if let FreeProof::GogGiveaway { banner_slug, .. } = p {
                    *banner_slug = "autre".into()
                }
            },
            |p| {
                if let FreeProof::GogGiveaway { giveaway_count, .. } = p {
                    *giveaway_count = 2
                }
            },
            |p| {
                if let FreeProof::GogGiveaway {
                    banner_has_payment_link,
                    ..
                } = p
                {
                    *banner_has_payment_link = true
                }
            },
            |p| {
                if let FreeProof::GogGiveaway {
                    announced_slug,
                    banner_slug,
                    ..
                } = p
                {
                    announced_slug.clear();
                    banner_slug.clear()
                }
            },
        ];
        for (i, edit) in edits.into_iter().enumerate() {
            assert_eq!(
                giveaway(edit).verify(&gog, now()),
                Err(FailureReason::ProofMismatch),
                "cas {i}"
            );
        }
    }

    #[test]
    fn fingerprint_ignores_spacing_only() {
        assert_eq!(
            fingerprint("  Un  texte\u{a0}court "),
            0xe218_f52b_2257_96cb
        );
        assert_eq!(
            fingerprint("Un texte court"),
            fingerprint("Un\ntexte  court")
        );
        assert_ne!(
            fingerprint("Un texte court"),
            fingerprint("Un texte court.")
        );
    }

    #[test]
    fn unknown_terms_are_never_accepted() {
        for body in [
            "",
            "J'accepte de recevoir des offres",
            "Vous acceptez d'être débité de 8,99 €",
        ] {
            assert!(!is_epic_withdrawal_waiver(EPIC_WAIVER_TITLE, body));
        }
    }

    /// Le texte exact n'est pas dans le dépôt : seul son relevé sur la vraie page le confirme.
    #[test]
    fn another_order_notice_is_never_accepted() {
        for text in [
            "",
            "En cliquant, vous affirmez avoir plus de 18 ans.",
            "En cliquant, vous acceptez d'être débité de 8,99 €.",
        ] {
            assert!(!is_epic_order_notice(text));
        }
    }

    #[test]
    fn a_proof_never_crosses_stores() {
        assert_eq!(
            total("0,00 €").verify(&offer(StoreId::Gog), now()),
            Err(FailureReason::ProofMismatch)
        );
        assert_eq!(
            giveaway(|_| ()).verify(&offer(StoreId::Epic), now()),
            Err(FailureReason::ProofMismatch)
        );
    }
}
