//! Fake game details. The requested game selects the case: see [`CASES`].

use razzia_contracts::{
    api::{ApiError, GameDetails, Trailer},
    offer::{Genre, OfferId},
};
use std::time::Duration;

/// The games of `Scenario::Active` and of its history cover every case. Any other game has full
/// details, except a "Mystery Game", which has none.
pub const CASES: [(&str, Case); 5] = [
    ("epic:the-mist-gardens", Case::Full),
    ("gog:memento-quest", Case::Partial),
    ("steam:turbo-mole", Case::Empty),
    ("epic:bound-for-orion", Case::Failing),
    ("gog:the-lighthouse", Case::Slow),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Full,
    /// In English, without a studio, a date or a screenshot.
    Partial,
    /// Only the title: the store has nothing on this game.
    Empty,
    Failing,
    /// Full, after [`SLOW`].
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

/// Screenshots are local addresses without a file: nothing goes over the network, and the CSP
/// accepts them. The UI draws its own, as for covers.
///
/// Genres announced by the home page and the history: those of the details, if they are known.
pub fn genre_codes(id: &OfferId, title: &str) -> Vec<Genre> {
    // Failing or slow details are not there yet.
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
        developer: Some("Heron Workshop".into()),
        publisher: Some("Fictional Editions".into()),
        genre_codes: vec![Genre::Adventure, Genre::Puzzle],
        genres: ["Aventure", "Réflexion", "Coopération"]
            .map(String::from)
            .into(),
        released: Some("2024-10-17".into()),
        screenshots: (1..=6)
            .map(|n| format!("/fake/screenshot-{n}.jpg"))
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

/// Like the real stores: a video at Steam, a link at GOG, nothing at Epic.
fn trailer(id: &OfferId) -> Option<Trailer> {
    match id.0.split(':').next() {
        Some("steam") => Some(Trailer::Stream {
            url: "/fake/trailer.m3u8".into(),
            poster: Some("/fake/trailer.jpg".into()),
        }),
        Some("gog") => Some(Trailer::Youtube {
            video_id: "fake-000000".into(),
        }),
        _ => None,
    }
}
