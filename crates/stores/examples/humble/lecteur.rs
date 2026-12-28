//! Interprétation de la bibliothèque et de la fiche. Sans fenêtre, donc testable seule.

use chrono::NaiveDate;
use serde::Deserialize;
use std::{collections::BTreeSet, fmt};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Steam,
    Gog,
    BattleNet,
    /// Absente, inconnue ou plusieurs à la fois : fiche Humble seulement.
    Unknown,
}

impl Platform {
    /// Nom entier : « Steam Deck Bundle » n'est pas une plateforme.
    fn of(label: &str) -> Option<Self> {
        match label.trim().to_lowercase().as_str() {
            "steam" => Some(Self::Steam),
            "gog" | "gog.com" => Some(Self::Gog),
            "battle.net" | "blizzard" | "blizzard (battle.net)" => Some(Self::BattleNet),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expiry {
    None,
    On(NaiveDate),
    /// Une expiration est annoncée, sa date n'est pas sûre : le dire, ne pas l'ignorer.
    Unreadable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Game,
    NotGame,
    /// Liste à part, sans alerte.
    Unsure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    /// Un lot ou un mois, à ouvrir pour voir ses jeux.
    pub bundle: bool,
    pub title: String,
    pub from: Option<String>,
    pub platform: Platform,
    pub expiry: Expiry,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    Disconnected,
    Captcha,
    Changed(&'static str),
}

#[derive(Debug, Clone, Deserialize)]
pub struct Seen {
    pub path: String,
    pub page: u32,
    pub captcha: bool,
    pub login: bool,
    pub empty: bool,
    pub pages: Vec<u32>,
    pub rows: Vec<RawRow>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawRow {
    pub path: String,
    pub texts: Vec<String>,
    pub notes: Vec<String>,
    pub labels: Vec<String>,
}

const MONTHS: [[&str; 4]; 12] = [
    ["janvier", "january", "janv", "jan"],
    ["février", "february", "févr", "feb"],
    ["mars", "march", "mars", "mar"],
    ["avril", "april", "avr", "apr"],
    ["mai", "may", "mai", "may"],
    ["juin", "june", "juin", "jun"],
    ["juillet", "july", "juil", "jul"],
    ["août", "august", "août", "aug"],
    ["septembre", "september", "sept", "sep"],
    ["octobre", "october", "oct", "oct"],
    ["novembre", "november", "nov", "nov"],
    ["décembre", "december", "déc", "dec"],
];

/// L'unique date d'une phrase, en français ou en anglais. Au moindre doute, `None`.
pub fn date(text: &str) -> Option<NaiveDate> {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '/'))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let day = |w: &str| w.strip_suffix("er").unwrap_or(w).parse::<u32>().ok();
    let year = |w: &str| w.parse::<i32>().ok().filter(|_| w.len() == 4);
    let mut found = BTreeSet::new();
    for (i, w) in words.iter().enumerate() {
        if let Some(month) = MONTHS.iter().position(|m| m.contains(&w.as_str())) {
            let near = |at: Option<usize>| at.and_then(|at| words.get(at)).map(String::as_str);
            let (before, after, last) =
                (near(i.checked_sub(1)), near(Some(i + 1)), near(Some(i + 2)));
            // « 31 janvier 2027 », sinon « January 31, 2027 ».
            let (d, y) = match (before.and_then(day), after.and_then(year)) {
                (Some(d), Some(y)) => (d, y),
                _ => (after.and_then(day)?, last.and_then(year)?),
            };
            found.insert(NaiveDate::from_ymd_opt(y, month as u32 + 1, d)?);
        } else if let Ok(iso) = NaiveDate::parse_from_str(w, "%Y-%m-%d") {
            found.insert(iso);
        } else if w.contains('/') {
            // 03/04/2027 : jour et mois ne se distinguent pas.
            let parts: Vec<&str> = w.split('/').collect();
            let [a, b, y] = parts.as_slice() else {
                return None;
            };
            let (a, b, y) = (day(a)?, day(b)?, year(y)?);
            let (d, m) = if a > 12 || a == b {
                (a, b)
            } else if b > 12 {
                (b, a)
            } else {
                return None;
            };
            found.insert(NaiveDate::from_ymd_opt(y, m, d)?);
        }
    }
    if found.len() == 1 {
        found.pop_first()
    } else {
        None
    }
}

fn expiry(notes: &[&str]) -> Expiry {
    let warned: Vec<&&str> = notes
        .iter()
        .filter(|n| n.to_lowercase().contains("expir"))
        .collect();
    match warned.as_slice() {
        [] => Expiry::None,
        [one] => date(one).map_or(Expiry::Unreadable, Expiry::On),
        _ => Expiry::Unreadable,
    }
}

fn kind(title: &str, platform: Platform, bundle: bool) -> Kind {
    let title = title.to_lowercase();
    let words: Vec<&str> = title.split(|c: char| !c.is_alphanumeric()).collect();
    let other = [
        "coupon",
        "magazine",
        "subscription",
        "abonnement",
        "ebook",
        "comics",
        "software",
        "logiciel",
        "license",
        "licence",
        "soundtrack",
        "membership",
    ];
    if words.iter().any(|w| other.contains(w)) {
        Kind::NotGame
    } else if platform == Platform::Unknown || bundle {
        Kind::Unsure
    } else {
        Kind::Game
    }
}

fn is_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn row(raw: &RawRow) -> Result<Row, Stop> {
    let changed = Err(Stop::Changed("ligne de la bibliothèque"));
    let rest = raw.path.strip_prefix("/home/library/").unwrap_or_default();
    let (bundle, id) = match rest.strip_prefix("content/") {
        Some(id) => (false, id),
        None => (true, rest.strip_prefix("group/").unwrap_or(rest)),
    };
    if !is_id(id) {
        return changed;
    }
    let mut platforms: Vec<Platform> = raw.labels.iter().filter_map(|l| Platform::of(l)).collect();
    // Un libellé peut aussi être écrit en toutes lettres, hors du titre.
    let mut texts: Vec<&str> = raw.texts.iter().map(String::as_str).collect();
    while texts.len() > 1 && Platform::of(texts[0]).is_some() {
        platforms.extend(Platform::of(texts.remove(0)));
    }
    let Some((title, more)) = texts.split_first() else {
        return changed;
    };
    platforms.extend(more.iter().filter_map(|t| Platform::of(t)));
    let platform = match platforms.split_first() {
        Some((first, rest)) if rest.iter().all(|p| p == first) => *first,
        _ => Platform::Unknown,
    };
    let from = more
        .iter()
        .find(|t| Platform::of(t).is_none() && !t.to_lowercase().contains("expir"));
    let notes: Vec<&str> = more
        .iter()
        .copied()
        .chain(raw.notes.iter().map(String::as_str))
        .collect();
    Ok(Row {
        id: id.to_owned(),
        bundle,
        title: (*title).to_owned(),
        from: from.map(|s| (*s).to_owned()),
        platform,
        expiry: expiry(&notes),
        kind: kind(title, platform, bundle),
    })
}

/// Une page affichée et stable. `Ok(None)` : rien encore, relire.
pub fn page(seen: &Seen, wanted: u32) -> Result<Option<Vec<Row>>, Stop> {
    if seen.captcha {
        return Err(Stop::Captcha);
    }
    if seen.path != "/home/library" {
        return Err(Stop::Changed("adresse de la bibliothèque"));
    }
    if seen.login {
        return Err(Stop::Disconnected);
    }
    if seen.page != wanted {
        return Err(Stop::Changed("numéro de page"));
    }
    match (seen.rows.is_empty(), seen.empty) {
        (true, false) => Ok(None),
        (true, true) => Ok(Some(vec![])),
        (false, true) => Err(Stop::Changed("bibliothèque à la fois vide et remplie")),
        (false, false) => seen
            .rows
            .iter()
            .map(row)
            .collect::<Result<_, _>>()
            .map(Some),
    }
}

/// Une clé, en mémoire seulement : jamais affichée, effacée à la fin.
pub struct Key(String);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(masquée)")
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // Des zéros restent de l'UTF-8 valide. Les copies de WebView2 ne dépendent pas de nous.
        let zeros = "\0".repeat(self.0.len());
        self.0.replace_range(.., &zeros);
        std::hint::black_box(&self.0);
    }
}

impl Key {
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// L'unique clé affichée, au format de la plateforme. Deux clés différentes : aucune.
    pub fn of(platform: Platform, shown: Vec<String>) -> Option<Self> {
        let mut distinct = shown;
        distinct.sort();
        distinct.dedup();
        let one = Self((distinct.len() == 1).then(|| distinct.remove(0))?);
        let groups: Vec<&str> = one.0.split('-').collect();
        let sizes: &[(usize, usize)] = match platform {
            Platform::Steam => &[(3, 5), (5, 5)],
            // À confirmer en réel : format supposé.
            Platform::Gog => &[(4, 5)],
            // Modèle affiché par la page publique de Battle.net.
            Platform::BattleNet => &[(4, 4)],
            Platform::Unknown => &[],
        };
        let plain = |g: &&str| {
            g.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        };
        sizes
            .iter()
            .any(|(n, size)| {
                groups.len() == *n && groups.iter().all(|g| g.len() == *size && plain(g))
            })
            .then_some(one)
    }
}

/// Page d'activation : adresse exacte, et champ relevé dans le code public.
pub struct Activation {
    pub host: &'static str,
    pub path: &'static str,
    pub field: &'static str,
}

pub fn activation(platform: Platform) -> Option<Activation> {
    let (host, path, field) = match platform {
        Platform::Steam => (
            "store.steampowered.com",
            "/account/registerkey",
            "#product_key",
        ),
        Platform::Gog => ("www.gog.com", "/en/redeem", "#codeInput"),
        Platform::BattleNet => ("account.battle.net", "/redeem", "#redeem-code"),
        Platform::Unknown => return None,
    };
    Some(Activation { host, path, field })
}

/// Lien d'activation fourni par la fiche. Il doit mener à la page exacte et porter autre chose que
/// son adresse nue, sans quoi il n'apporte rien.
pub fn direct_link(platform: Platform, links: &[String]) -> Option<Url> {
    let page = activation(platform)?;
    let good = |url: &Url| {
        let path = url.path().trim_end_matches('/');
        let below = path
            .strip_prefix(page.path)
            .filter(|r| r.is_empty() || r.starts_with('/'));
        let carries =
            below.is_some_and(|r| !r.is_empty()) || url.query().is_some_and(|q| !q.is_empty());
        url.scheme() == "https"
            && url.host_str() == Some(page.host)
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && below.is_some()
            && carries
    };
    let mut found: Vec<Url> = links
        .iter()
        .filter_map(|l| Url::parse(l).ok())
        .filter(good)
        .collect();
    found.dedup();
    (found.len() == 1).then(|| found.remove(0))
}

/// « Déjà possédé » d'après les titres du catalogue. `None` : ne rien affirmer.
pub fn owned(title: &str, catalogue: &[(u32, &str)], library: &[u32]) -> Option<bool> {
    let plain = |s: &str| {
        let kept = s.to_lowercase().replace(['™', '®'], "");
        kept.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let wanted = plain(title);
    let mut same = catalogue
        .iter()
        .filter(|(_, name)| !wanted.is_empty() && plain(name) == wanted);
    match (same.next(), same.next()) {
        (Some((id, _)), None) => Some(library.contains(id)),
        _ => None,
    }
}
