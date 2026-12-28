//! Everything from an external source goes through here before entering an [`Offer`].
//! Page addresses are rebuilt, never copied.
//!
//! [`Offer`]: razzia_contracts::offer::Offer

use chrono::{DateTime, Utc};
use razzia_contracts::{money::Money, offer::StoreId};
use url::Url;

const MAX_TITLE: usize = 200;

/// Neither a control character, nor an invisible or text-direction one.
pub(crate) fn is_visible(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Displayable text: no control, invisible or text-direction character.
pub(crate) fn title(raw: &str) -> Option<String> {
    let visible: String = raw
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| is_visible(*c))
        .collect();
    let mut words = visible.split(' ').filter(|w| !w.is_empty());
    let mut out = words.next()?.to_owned();
    for word in words {
        out.push(' ');
        out.push_str(word);
    }
    Some(out.chars().take(MAX_TITLE).collect())
}

/// Whole word, case-insensitive.
pub(crate) fn has_word(text: &str, words: &[&str]) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| words.contains(&w))
}

pub(crate) fn is_slug(s: &str) -> bool {
    (1..=120).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// GOG or Steam numeric identifier. Leading zeros are refused: one spelling per product.
pub(crate) fn is_number(s: &str) -> bool {
    (1..=19).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) && !s.starts_with('0')
}

/// Product page, from an already validated reference (`slug` for Epic and GOG, `appid`).
pub(crate) fn page_url(store: StoreId, reference: &str) -> String {
    match store {
        StoreId::Epic => format!("https://store.epicgames.com/p/{reference}"),
        StoreId::Gog => format!("https://www.gog.com/en/game/{reference}"),
        StoreId::Steam => format!("https://store.steampowered.com/app/{reference}/"),
    }
}

fn is_plain_https(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

/// Recognizes a store product page and keeps only its reference.
pub(crate) fn store_page(url: &Url) -> Option<(StoreId, String)> {
    if !is_plain_https(url) {
        return None;
    }
    let path: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    // Optional language prefix: `/fr/p/…`, `/en-US/p/…`, `/en/game/…`.
    let localized = match path.as_slice() {
        [lang, rest @ ..] if lang.len() == 2 || (lang.len() == 5 && lang.contains('-')) => rest,
        all => all,
    };
    let (store, reference) = match (url.host_str()?, localized) {
        ("store.epicgames.com", ["p", slug]) => (StoreId::Epic, slug),
        ("www.gog.com" | "gog.com", ["game", slug]) => (StoreId::Gog, slug),
        ("store.steampowered.com", ["app", id, ..]) => (StoreId::Steam, id),
        _ => return None,
    };
    let valid = match store {
        StoreId::Steam => is_number(reference),
        StoreId::Epic | StoreId::Gog => is_slug(reference),
    };
    valid.then(|| (store, (*reference).to_owned()))
}

/// Cover or screenshot, only from the store's image servers.
pub(crate) fn image_url(store: StoreId, raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    let allowed = match store {
        StoreId::Epic => host.ends_with(".epicgames.com"),
        StoreId::Gog => host.ends_with(".gog-statics.com"),
        StoreId::Steam => host.ends_with(".steamstatic.com"),
    };
    (allowed && is_plain_https(&url)).then(|| url.into())
}

/// HLS playlist of a Steam trailer.
pub(crate) fn steam_stream(raw: &str) -> Option<String> {
    image_url(StoreId::Steam, raw).filter(|url| {
        let path = url.split(['?', '#']).next().unwrap_or_default();
        path.ends_with(".m3u8")
    })
}

/// ISO 8601 date with an explicit offset, converted to UTC. Without an offset: refused.
pub(crate) fn utc(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// Strictly positive original price, in cents.
pub(crate) fn price(minor: u32, currency: &str) -> Option<Money> {
    let iso = currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase());
    (minor > 0 && iso).then(|| Money {
        minor,
        currency: currency.to_owned(),
    })
}

/// `"19.99"` → `1999`, without going through a float.
pub(crate) fn cents(amount: &str) -> Option<u32> {
    let (whole, cents) = amount.split_once('.')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(cents) || cents.len() != 2 {
        return None;
    }
    let whole: u32 = whole.parse().ok()?;
    let cents: u32 = cents.parse().ok()?;
    whole.checked_mul(100)?.checked_add(cents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_cleaned_and_bounded() {
        assert_eq!(title("  Rare \n\t game ").as_deref(), Some("Rare game"));
        assert_eq!(
            title("a\u{202e}b\u{200b}c\u{0}\u{feff}").as_deref(),
            Some("abc")
        );
        // Markup is not interpreted: the interface shows it as text.
        assert_eq!(title("<b>x</b>").as_deref(), Some("<b>x</b>"));
        assert_eq!(title(" \u{200b} \n"), None);
        assert_eq!(title(&"é".repeat(500)).unwrap().chars().count(), MAX_TITLE);
    }

    #[test]
    fn store_pages_are_recognised_on_exact_hosts_only() {
        let page = |s: &str| store_page(&Url::parse(s).unwrap());
        let epic = Some((StoreId::Epic, "game-1a2b3c".to_owned()));
        assert_eq!(page("https://store.epicgames.com/p/game-1a2b3c"), epic);
        assert_eq!(
            page("https://store.epicgames.com/en-US/p/game-1a2b3c"),
            epic
        );
        assert_eq!(
            page("https://store.epicgames.com/fr/p/game-1a2b3c?x=1"),
            epic
        );
        assert_eq!(
            page("https://www.gog.com/en/game/memoria"),
            Some((StoreId::Gog, "memoria".into()))
        );
        assert_eq!(
            page("https://store.steampowered.com/app/24010/Train/"),
            Some((StoreId::Steam, "24010".into()))
        );
        for ko in [
            "http://store.epicgames.com/p/game",
            "https://store.epicgames.com.evil.test/p/game",
            "https://evil.test/p/game",
            "https://user@store.epicgames.com/p/game",
            "https://store.epicgames.com:8443/p/game",
            "https://store.epicgames.com/mobile?lang=en-US",
            "https://store.epicgames.com/purchase?offers=1-a-b",
            "https://store.epicgames.com/p/game%2F..%2Fx",
            "https://www.gog.com/en/checkout/manual/memoria",
            "https://store.steampowered.com/app/abc",
            "https://store.steampowered.com/sub/123",
        ] {
            assert_eq!(page(ko), None, "{ko}");
        }
    }

    #[test]
    fn covers_stay_on_the_store_image_hosts() {
        let epic = |s| image_url(StoreId::Epic, s);
        assert!(epic("https://cdn1.epicgames.com/offer/x/y.png").is_some());
        for ko in [
            "http://cdn1.epicgames.com/x.png",
            "https://cdn1.epicgames.com.evil.test/x.png",
            "https://evilepicgames.com/x.png",
            "https://images.gog-statics.com/x.png",
            "javascript:alert(1)",
            "",
        ] {
            assert_eq!(epic(ko), None, "{ko}");
        }
    }

    #[test]
    fn dates_are_converted_to_utc() {
        assert_eq!(
            utc("2026-12-28T16:00:59.000+02:00"),
            Some("2026-12-28T14:00:59Z".parse().unwrap())
        );
        assert_eq!(utc("2026-12-28 23:59:00"), None);
        assert_eq!(utc("2026-12-28T16:00:59"), None);
        assert_eq!(utc("N/A"), None);
    }

    #[test]
    fn prices_are_exact_cents() {
        assert_eq!(cents("19.99"), Some(1999));
        assert_eq!(cents("0.00"), Some(0));
        for ko in [
            "19,99",
            "19.9",
            "19",
            "",
            ".99",
            "-1.99",
            "1.999",
            "99999999.00",
        ] {
            assert_eq!(cents(ko), None, "{ko}");
        }
        assert_eq!(price(0, "EUR"), None);
        assert_eq!(price(1, "€"), None);
        assert_eq!(price(1999, "EUR").unwrap().minor, 1999);
    }

    #[test]
    fn numeric_ids_have_a_single_spelling() {
        assert!(is_number("1207659803"));
        for ko in ["", "0", "042", "4 2", "-4", "4a", "12345678901234567890"] {
            assert!(!is_number(ko), "{ko}");
        }
    }
}
