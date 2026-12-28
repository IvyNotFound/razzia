//! Fiches fictives. Le jeu demandé choisit le cas : voir [`CASES`].

use razzia_contracts::{
    api::{ApiError, GameDetails, Trailer},
    offer::{Genre, OfferId},
};
use std::time::Duration;

/// Les jeux de `Scenario::Active` et de son historique couvrent tous les cas. Tout autre jeu a
/// une fiche complète, sauf un « Mystery Game », qui n'en a pas.
pub const CASES: [(&str, Case); 5] = [
    ("epic:les-jardins-de-brume", Case::Full),
    ("gog:memento-quest", Case::Partial),
    ("steam:turbo-taupe", Case::Empty),
    ("epic:cap-sur-orion", Case::Failing),
    ("gog:le-phare", Case::Slow),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Full,
    /// En anglais, sans studio, date ni capture.
    Partial,
    /// Le titre seul : la boutique n'a rien sur ce jeu.
    Empty,
    Failing,
    /// Complète, après [`SLOW`].
    Slow,
}

pub const SLOW: Duration = Duration::from_secs(4);

pub struct FakeDetails {
    pub answer: Result<GameDetails, ApiError>,
    pub delay: Duration,
}

pub fn of(id: &OfferId, title: &str) -> FakeDetails {
    let case = CASES.iter().find(|(known, _)| *known == id.0);
    let case = match case {
        Some((_, case)) => *case,
        None if title.starts_with("Mystery Game") => Case::Empty,
        None => Case::Full,
    };
    FakeDetails {
        answer: match case {
            Case::Full | Case::Slow => Ok(full(id, title, "fr")),
            Case::Partial => Ok(partial(id, title)),
            Case::Empty => Ok(empty(id, title)),
            Case::Failing => Err(ApiError::StoreChanged),
        },
        delay: if case == Case::Slow {
            SLOW
        } else {
            Duration::ZERO
        },
    }
}

/// Les captures sont des adresses locales sans fichier : rien ne part sur le réseau, et la CSP les
/// accepte. L'interface dessine les siennes, comme pour les jaquettes.
/// Genres qu'annoncent l'accueil et l'historique : ceux de la fiche, si elle est connue.
pub fn genre_codes(id: &OfferId, title: &str) -> Vec<Genre> {
    // Une fiche en erreur ou lente n'est pas encore là.
    match of(id, title) {
        FakeDetails {
            answer: Ok(d),
            delay,
        } if delay.is_zero() => d.genre_codes,
        _ => vec![],
    }
}

pub fn full(id: &OfferId, title: &str, language: &str) -> GameDetails {
    GameDetails {
        description: Some(
            "Un matin, la brume ne se lève pas. Avec une lanterne et un vieux plan, il faut \
             remettre en route les jardins suspendus de la vallée, un canal après l'autre.\n\n\
             Chaque jardin a ses énigmes, ses habitants et ses raccourcis. Rien ne presse : le jeu \
             se parcourt seul ou à deux, dans l'ordre que l'on veut.\n\n\
             Comptez huit heures pour l'histoire, et le double pour rallumer toutes les lanternes."
                .into(),
        ),
        language: Some(language.into()),
        developer: Some("Atelier du Héron".into()),
        publisher: Some("Éditions Fictives".into()),
        genre_codes: vec![Genre::Adventure, Genre::Puzzle],
        genres: ["Aventure", "Réflexion", "Coopération"]
            .map(String::from)
            .into(),
        released: Some("2024-10-17".into()),
        screenshots: (1..=6)
            .map(|n| format!("/fictif/capture-{n}.jpg"))
            .collect(),
        trailer: trailer(id),
        ..empty(id, title)
    }
}

pub fn partial(id: &OfferId, title: &str) -> GameDetails {
    GameDetails {
        description: Some("A short adventure about remembering where you left your sword.".into()),
        language: Some("en".into()),
        genres: vec!["Adventure".into()],
        genre_codes: vec![Genre::Adventure],
        trailer: trailer(id),
        ..empty(id, title)
    }
}

pub fn empty(id: &OfferId, title: &str) -> GameDetails {
    GameDetails {
        id: id.clone(),
        title: title.into(),
        description: None,
        language: None,
        developer: None,
        publisher: None,
        genres: vec![],
        genre_codes: vec![],
        released: None,
        screenshots: vec![],
        trailer: None,
    }
}

/// Comme les vraies boutiques : une vidéo chez Steam, un lien chez GOG, rien chez Epic.
fn trailer(id: &OfferId) -> Option<Trailer> {
    match id.0.split(':').next() {
        Some("steam") => Some(Trailer::Stream {
            url: "/fictif/bande-annonce.m3u8".into(),
            poster: Some("/fictif/bande-annonce.jpg".into()),
        }),
        Some("gog") => Some(Trailer::Youtube {
            video_id: "fictif-0000".into(),
        }),
        _ => None,
    }
}
