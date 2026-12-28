//! Clés d'activation : reconnaître une plateforme, une clé et un lien, sans fenêtre.

use razzia_contracts::humble::{ActivationLink, KeyPlatform, Revealed, SecretKey};
use url::Url;

/// Page où l'utilisateur active une clé. Adresse exacte, champ relevé dans le code public.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Page {
    pub host: &'static str,
    pub path: &'static str,
    pub field: &'static str,
}

pub(crate) fn page(platform: KeyPlatform) -> Option<Page> {
    let (host, path, field) = match platform {
        KeyPlatform::Steam => (
            "store.steampowered.com",
            "/account/registerkey",
            "#product_key",
        ),
        KeyPlatform::Gog => ("www.gog.com", "/en/redeem", "#codeInput"),
        KeyPlatform::BattleNet => ("account.battle.net", "/redeem", "#redeem-code"),
        KeyPlatform::Unknown => return None,
    };
    Some(Page { host, path, field })
}

/// Nom entier : « Steam Deck Bundle » n'est pas une plateforme.
pub(crate) fn platform(label: &str) -> Option<KeyPlatform> {
    match label.trim().to_lowercase().as_str() {
        "steam" => Some(KeyPlatform::Steam),
        "gog" | "gog.com" => Some(KeyPlatform::Gog),
        "battle.net" | "blizzard" | "blizzard (battle.net)" => Some(KeyPlatform::BattleNet),
        _ => None,
    }
}

/// L'unique clé affichée, au format de la plateforme. Deux clés différentes : aucune.
pub(crate) fn code(platform: KeyPlatform, shown: Vec<String>) -> Option<Revealed> {
    // Nombre de groupes et longueur de chacun.
    let sizes: &[(usize, usize)] = match platform {
        KeyPlatform::Steam => &[(3, 5), (5, 5)],
        // Supposé, à confirmer sur une vraie clé.
        KeyPlatform::Gog => &[(4, 5)],
        // Modèle affiché par la page publique de Battle.net.
        KeyPlatform::BattleNet => &[(4, 4)],
        KeyPlatform::Unknown => &[],
    };
    let fits = |key: &str| {
        let plain = |g: &str| {
            g.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        };
        sizes.iter().any(|(count, size)| {
            key.split('-').count() == *count && key.split('-').all(|g| g.len() == *size && plain(g))
        })
    };
    let alone = shown
        .first()
        .is_some_and(|key| fits(key) && shown.iter().all(|k| k == key));
    let mut keys = shown.into_iter().filter_map(SecretKey::new);
    // Chaque copie est effacée en sortant d'ici, celle qui est rendue exceptée.
    let first = keys.next();
    keys.for_each(drop);
    first.filter(|_| alone).map(Revealed::Code)
}

/// Lien d'activation donné par la fiche. Il doit mener à la page exacte et porter autre chose que
/// son adresse nue, sans quoi il n'apporte rien.
pub(crate) fn link(platform: KeyPlatform, links: &[String]) -> Option<Revealed> {
    let page = page(platform)?;
    let good = |raw: &&String| {
        let Ok(url) = Url::parse(raw) else {
            return false;
        };
        let path = url.path().trim_end_matches('/');
        let below = path
            .strip_prefix(page.path)
            .filter(|rest| rest.is_empty() || rest.starts_with('/'));
        let carries = below.is_some_and(|rest| !rest.is_empty())
            || url.query().is_some_and(|query| !query.is_empty());
        url.scheme() == "https"
            && url.host_str() == Some(page.host)
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && below.is_some()
            && carries
    };
    let found: Vec<&String> = links.iter().filter(good).collect();
    let (first, rest) = found.split_first()?;
    let alone = rest.iter().all(|other| other == first);
    alone
        .then(|| ActivationLink::new((*first).clone()))?
        .map(Revealed::Link)
}
