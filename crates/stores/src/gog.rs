//! GOG: the giveaway of the home page, with no cart and no total.
//!
//! The displayed price stays a paid one during the giveaway. The proof is therefore the agreement
//! between the API announcement and the page banner. Claiming turns on marketing subscriptions,
//! which `settle` removes afterwards.

use crate::{
    shop::{Connector, require_session},
    tab::{Gesture, Kind, Language, Site, Tab, check_status},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use razzia_contracts::{
    offer::{ActionReason, FailureReason, Offer, StoreId},
    proof::FreeProof,
    store::*,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;
use url::Url;

pub(crate) static SITE: Site = Site {
    store: StoreId::Gog,
    name: "GOG",
    host: "www.gog.com",
    allowed: &[
        "gog.com",
        "accounts.google.com",
        "facebook.com",
        "discord.com",
        "appleid.apple.com",
    ],
    blocked: &["checkout", "cart", "payment", "payments"],
    pages: &[
        ("www.gog.com", "/en/", Kind::Home),
        ("www.gog.com", "/en", Kind::Home),
        ("www.gog.com", "/", Kind::Home),
        ("www.gog.com", "/en/game/*", Kind::Product),
        ("www.gog.com", "/game/*", Kind::Product),
        (
            "www.gog.com",
            "/en/account/settings/subscriptions",
            Kind::Settings,
        ),
        ("login.gog.com", "/*", Kind::Login),
    ],
};

/// In English: the labels read below depend on it.
const HOME: &str = "https://www.gog.com/en/";
/// Its checkboxes are recognised by identifier: no text is read, so no language is required.
const SUBSCRIPTIONS: &str = "https://www.gog.com/en/account/settings/subscriptions";
/// Pages shown to the user, with no language: GOG picks its own.
const LOGIN: &str = "https://www.gog.com/##openlogin";
const GIVEAWAY: &str = "https://www.gog.com/#giveaway";
const USER_SUBSCRIPTIONS: &str = "https://www.gog.com/account/settings/subscriptions";

const BUTTON: &str = "Add to library";
const HEADER_START: &str = "Giveaway: Claim ";
const HEADER_END: &str = " and don't miss the best GOG offers!";
/// Time GOG needs to save an unticked checkbox.
const TOGGLE_SAVE: Duration = Duration::from_millis(2500);

macro_rules! langs {
    () => {
        "const langs = [document.documentElement.lang].filter(Boolean).map(l => l.slice(0, 20));"
    };
}

pub(crate) const LANG_JS: &str = concat!(langs!(), "return langs;");

const LANGUAGE: Language = Language {
    codes: &["en"],
    js: LANG_JS,
    what: "GOG page language, English expected",
};

pub(crate) const SESSION_JS: &str = r#"
const r = await get('/userData.json');
return { status: r.status, logged: r.json?.isLoggedIn ?? null };"#;

/// Only the answer for this game leaves the page, not the library.
pub(crate) const OWNED_JS: &str = r#"
const r = await get('/user/data/games?t=' + Date.now());
const owned = r.json?.owned;
return { status: r.status, owned: Array.isArray(owned) ? owned.map(String).includes(ARGS.id) : null };"#;

pub(crate) const ANNOUNCED_JS: &str = r#"
const api = 'https://sections.gog.com/v1/pages/2f', query = '?countryCode=FR&locale=en-US&currencyCode=EUR';
const page = await get(api + query, 'omit');
const ids = page.json?.sections?.filter(s => s.sectionType === 'GIVEAWAY_SECTION').map(s => s.sectionId) ?? null;
if (!ids || ids.length === 0) return { status: page.status, count: ids?.length ?? null };
const section = await get(api + '/sections/' + encodeURIComponent(ids[0]) + query, 'omit');
const p = section.json?.properties;
return {
    status: section.status, count: ids.length,
    id: p?.product?.id ?? null, title: p?.product?.title ?? null, slug: p?.product?.slug ?? null, end: p?.endDate ?? null,
};"#;

/// Reading of the banner, shared by the read and by the check made again before the click.
macro_rules! banner {
    () => {
        concat!(
            langs!(),
            r#"
const all = id => [...document.querySelectorAll(`[selenium-id="${id}"]`)];
const sections = all('giveawaySection'), buttons = all('giveawayButton');
const banner = {
    langs,
    sections: sections.length,
    buttons: buttons.map(text),
    header: all('giveawayHeader').map(text),
    link: all('giveawayOverlayLink').map(a => a.href),
    payment: sections.some(s => s.querySelector('a[href*="checkout" i], a[href*="cart" i], a[href*="payment" i], form, [selenium-id*="cart" i]')),
};
"#
        )
    };
}

pub(crate) const BANNER_JS: &str = concat!(
    banner!(),
    "sections[0]?.scrollIntoView({ block: 'center' }); return banner;"
);

pub(crate) const CLICK_JS: &str = concat!(
    banner!(),
    r#"
if (!same(banner, ARGS.banner) || buttons.length !== 1 || buttons[0].disabled) return false;
buttons[0].click();
return true;"#
);

const CLICK_DONE_JS: &str = r#"return !!document.querySelector('[selenium-id="giveawayHeaderSuccess"], [selenium-id="giveawayClaimingError"]');"#;

/// Each subscription has a stable identifier in the change attribute of its checkbox.
macro_rules! toggles {
    () => {
        r#"
const boxes = [...document.querySelectorAll('input[type=checkbox]')].map(box => ({
    box,
    key: /changeSubscriptionChannel\('([0-9a-f-]{36})'\)/.exec((box.getAttribute('ng-change') ?? '') + (box.getAttribute('ng-click') ?? ''))?.[1],
})).filter(b => b.key);
"#
    };
}

pub(crate) const TOGGLES_JS: &str = concat!(
    toggles!(),
    "return boxes.map(b => ({ key: b.key, enabled: b.box.checked }));"
);

/// Can only untick.
pub(crate) const UNTICK_JS: &str = concat!(
    toggles!(),
    r#"
const found = boxes.filter(b => b.key === ARGS.key);
if (found.length !== 1 || !found[0].box.checked) return false;
found[0].box.click();
return true;"#
);

#[derive(Deserialize)]
struct Session {
    status: u16,
    logged: Option<bool>,
}

#[derive(Deserialize)]
struct Owned {
    status: u16,
    owned: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Announced {
    status: u16,
    count: Option<u32>,
    id: Option<String>,
    title: Option<String>,
    slug: Option<String>,
    end: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
pub(crate) struct Banner {
    /// Checked again at click time, like the whole banner.
    langs: Vec<String>,
    sections: u32,
    buttons: Vec<String>,
    header: Vec<String>,
    link: Vec<String>,
    payment: bool,
}

/// Title of the game in "Giveaway: Claim <title> and don't miss the best GOG offers!".
fn banner_title(header: &str) -> Option<&str> {
    header
        .strip_prefix(HEADER_START)?
        .strip_suffix(HEADER_END)
        .filter(|title| !title.is_empty())
}

fn banner_slug(link: &str) -> Option<String> {
    let url = Url::parse(link).ok().filter(|u| SITE.allows(u))?;
    let path: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    match path.as_slice() {
        [_, "game", slug] | ["game", slug] if url.host_str() == Some(SITE.host) => {
            Some((*slug).to_owned())
        }
        _ => None,
    }
}

/// `None`: no giveaway at the moment.
fn proof(announced: &Announced, banner: &Banner) -> Result<Option<FreeProof>, StoreError> {
    let changed = |what| StoreError::StoreChanged { what };
    check_status(announced.status)?;
    let count = announced.count.ok_or(changed("giveaway announcement"))?;
    if count == 0 {
        return Ok(None);
    }
    let (Some(id), Some(title), Some(slug), Some(end)) = (
        &announced.id,
        &announced.title,
        &announced.slug,
        &announced.end,
    ) else {
        return Err(changed("giveaway announcement"));
    };
    let ends_at = DateTime::parse_from_rfc3339(end)
        .map_err(|_| changed("end of the giveaway"))?
        .with_timezone(&Utc);
    if banner.sections != 1 || banner.buttons != [BUTTON] {
        return Err(changed("giveaway button in English"));
    }
    let ([header], [link]) = (banner.header.as_slice(), banner.link.as_slice()) else {
        return Err(changed("giveaway banner"));
    };
    Ok(Some(FreeProof::GogGiveaway {
        announced_product_id: id.clone(),
        announced_title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        announced_slug: slug.clone(),
        ends_at,
        giveaway_count: count,
        banner_title: banner_title(header)
            .ok_or(changed("banner title in English"))?
            .to_owned(),
        banner_slug: banner_slug(link).ok_or(changed("banner link"))?,
        banner_has_payment_link: banner.payment,
    }))
}

/// What the claim turned on: off before, on now. Nothing else is touched. `None` if a subscription
/// read before can no longer be read.
fn to_untick(before: &[Toggle], now: &[Toggle]) -> Option<Vec<String>> {
    let mut keys = Vec::new();
    for toggle in before.iter().filter(|t| !t.enabled) {
        if now.iter().find(|t| t.key == toggle.key)?.enabled {
            keys.push(toggle.key.clone());
        }
    }
    Some(keys)
}

fn distinct(toggles: &[Toggle]) -> bool {
    let mut keys: Vec<_> = toggles.iter().map(|t| &t.key).collect();
    keys.sort();
    keys.dedup();
    !keys.is_empty() && keys.len() == toggles.len()
}

fn url(raw: &'static str) -> Url {
    Url::parse(raw).expect("constant address")
}

pub(crate) struct Gog;

impl Gog {
    async fn owned(&self, tab: &Tab, offer: &Offer) -> Result<bool, StoreError> {
        let what = "GOG library";
        let r: Owned = tab
            .fetch(what, json!({ "id": offer.product_ref }), OWNED_JS)
            .await?;
        check_status(r.status)?;
        r.owned.ok_or(StoreError::StoreChanged { what })
    }

    async fn toggles(&self, tab: &Tab) -> Result<Vec<Toggle>, StoreError> {
        tab.read_steady(
            "GOG subscriptions",
            Value::Null,
            TOGGLES_JS,
            |t: &Vec<Toggle>| distinct(t),
        )
        .await
    }

    /// The announcement, then the banner. To be read on the home page.
    async fn giveaway(&self, tab: &Tab) -> Result<Option<(FreeProof, Banner)>, StoreError> {
        let announced: Announced = tab
            .fetch("giveaway announcement", Value::Null, ANNOUNCED_JS)
            .await?;
        check_status(announced.status)?;
        if announced.count == Some(0) {
            return Ok(None);
        }
        tab.require_language(&LANGUAGE, url(HOME)).await?;
        let banner = tab
            .read("giveaway button", Value::Null, BANNER_JS, |b: &Banner| {
                !b.buttons.is_empty()
            })
            .await?;
        LANGUAGE.require(&banner.langs)?;
        Ok(proof(&announced, &banner)?.map(|proof| (proof, banner)))
    }
}

#[async_trait]
impl Connector for Gog {
    fn site(&self) -> &'static Site {
        &SITE
    }

    fn login_url(&self) -> Url {
        url(LOGIN)
    }

    fn home_url(&self) -> Url {
        url(HOME)
    }

    fn owns_url(&self, _: &Offer) -> Result<Url, StoreError> {
        Ok(url(HOME))
    }

    fn inspect_url(&self, _: &Offer) -> Result<Url, StoreError> {
        Ok(url(HOME))
    }

    /// Subscriptions first: their state must be read before the claim.
    fn claim_url(&self, _: &Offer) -> Result<Url, StoreError> {
        Ok(url(SUBSCRIPTIONS))
    }

    fn settle_url(&self) -> Option<Url> {
        Some(url(SUBSCRIPTIONS))
    }

    fn user_url(&self, _: Option<&Offer>, reason: Option<ActionReason>) -> Result<Url, StoreError> {
        Ok(url(match reason {
            Some(ActionReason::SessionExpired) => LOGIN,
            Some(ActionReason::MarketingOptOut) => USER_SUBSCRIPTIONS,
            _ => GIVEAWAY,
        }))
    }

    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        let what = "GOG session";
        let r: Session = tab.fetch(what, Value::Null, SESSION_JS).await?;
        check_status(r.status)?;
        match r.logged {
            Some(true) => Ok(SessionStatus::Connected),
            Some(false) => Ok(SessionStatus::Disconnected),
            None => Err(StoreError::StoreChanged { what }),
        }
    }

    async fn owns(&self, tab: &Tab, offer: &Offer) -> Result<Ownership, StoreError> {
        require_session(self, tab).await?;
        Ok(if self.owned(tab, offer).await? {
            Ownership::Owned
        } else {
            Ownership::NotOwned
        })
    }

    async fn inspect(&self, tab: &Tab, offer: &Offer) -> Result<Confirmation, StoreError> {
        require_session(self, tab).await?;
        if self.owned(tab, offer).await? {
            return Ok(Confirmation::AlreadyOwned);
        }
        let Some((proof, _)) = self.giveaway(tab).await? else {
            return Ok(Confirmation::Rejected(FailureReason::Unavailable));
        };
        Ok(match proof.verify(offer, Utc::now()) {
            Ok(()) => Confirmation::Confirmed(Box::new(offer.clone())),
            Err(reason) => Confirmation::Rejected(reason),
        })
    }

    async fn claim(
        &self,
        tab: &Tab,
        offer: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError> {
        require_session(self, tab).await?;
        if self.owned(tab, offer).await? {
            return Ok(ClaimOutcome::AlreadyOwned);
        }
        let toggles = self.toggles(tab).await?;
        tab.goto(url(HOME)).await?;
        let Some((proof, banner)) = self.giveaway(tab).await? else {
            let refusal = Refusal::NotFree(FailureReason::Unavailable);
            return Ok(ClaimOutcome::Stopped(refusal));
        };
        if let Err(refusal) = guard.save_recovery(&RecoveryData { toggles }).await {
            return Ok(ClaimOutcome::Stopped(refusal));
        }
        let permit = match guard.authorize_final_click(&proof).await {
            Ok(permit) => permit,
            Err(refusal) => return Ok(ClaimOutcome::Stopped(refusal)),
        };
        let clicked = tab
            .final_click(json!({ "banner": banner }), CLICK_JS, permit)
            .await?;
        tab.after_click(&clicked, CLICK_DONE_JS).await?;
        Ok(ClaimOutcome::Clicked)
    }

    async fn settle(&self, tab: &Tab, data: &RecoveryData) -> Result<(), StoreError> {
        let failed = StoreError::Action(ActionReason::MarketingOptOut);
        require_session(self, tab).await?;
        let now = self.toggles(tab).await?;
        let keys = to_untick(&data.toggles, &now).ok_or(failed.clone())?;
        if keys.is_empty() {
            return Ok(());
        }
        for key in &keys {
            // Without an answer, the read below settles it.
            if tab.act(json!({ "key": key }), UNTICK_JS).await? == Gesture::Refused {
                return Err(failed);
            }
            sleep(TOGGLE_SAVE).await;
        }
        // The unticked checkbox proves nothing: read back what GOG saved.
        tab.goto(url(SUBSCRIPTIONS)).await?;
        let after = self.toggles(tab).await?;
        match to_untick(&data.toggles, &after) {
            Some(left) if left.is_empty() => Ok(()),
            _ => Err(failed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_names_exactly_one_game() {
        let title = |s| banner_title(s);
        assert_eq!(
            title("Giveaway: Claim Memoria and don't miss the best GOG offers!"),
            Some("Memoria")
        );
        for ko in [
            "",
            "Memoria",
            "Giveaway: Claim  and don't miss the best GOG offers!x",
            "Giveaway: Claim Memoria",
            "Success! Memoria was added to your library",
        ] {
            assert_eq!(title(ko), None, "{ko}");
        }
    }

    #[test]
    fn the_banner_link_must_be_a_gog_product() {
        let memoria = Some("memoria".to_owned());
        assert_eq!(banner_slug("https://www.gog.com/en/game/memoria"), memoria);
        assert_eq!(banner_slug("https://www.gog.com/game/memoria"), memoria);
        for ko in [
            "",
            "https://evil.test/en/game/memoria",
            "https://www.gog.com/en/checkout/memoria",
            "https://www.gog.com/en/games/memoria",
            "https://support.gog.com/en/game/memoria",
        ] {
            assert_eq!(banner_slug(ko), None, "{ko}");
        }
    }

    #[test]
    fn only_what_the_claim_enabled_is_disabled() {
        let set = |states: [bool; 3]| -> Vec<Toggle> {
            ["a", "b", "c"]
                .iter()
                .zip(states)
                .map(|(key, enabled)| Toggle {
                    key: (*key).into(),
                    enabled,
                })
                .collect()
        };
        let before = set([true, false, false]);
        assert_eq!(
            to_untick(&before, &set([true, true, false])),
            Some(vec!["b".into()])
        );
        // The user may have turned one off themselves: never tick it back.
        assert_eq!(
            to_untick(&before, &set([false, false, false])),
            Some(vec![])
        );
        assert_eq!(to_untick(&before, &set([true, true, true])[..2]), None);
    }
}
