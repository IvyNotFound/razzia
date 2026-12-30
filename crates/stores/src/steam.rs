//! Steam: product page, whose free form carries the announced `subid`.
//!
//! The page shows several purchase boxes (base game, required DLC, bundles). Only the one whose
//! form points to `freelicense/addfreelicense` for this `subid` is read, and in full: its single
//! price, its single button and nothing else. The click is that of the page's own button; no
//! request is forged. The list of the account's games never leaves the page.

use crate::{
    shop::{Connector, require_session},
    tab::{Clicked, Kind, Language, Site, Tab, check_status},
};
use async_trait::async_trait;
use chrono::Utc;
use razzia_contracts::{
    offer::{ActionReason, FailureReason, Offer, StoreId},
    proof::FreeProof,
    store::*,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;
use url::Url;

pub(crate) static SITE: Site = Site {
    store: StoreId::Steam,
    name: "Steam",
    host: "store.steampowered.com",
    allowed: &["steampowered.com", "steamcommunity.com"],
    // This is the cart service: the site calls it without going through `/cart`.
    blocked: &["checkout", "cart", "IAccountCartService"],
    pages: &[
        ("store.steampowered.com", "/app/*", Kind::Product),
        ("store.steampowered.com", "/agecheck/*", Kind::Age),
        ("store.steampowered.com", "/freelicense/*", Kind::Answer),
        ("store.steampowered.com", "/login/*", Kind::Login),
        ("store.steampowered.com", "/", Kind::Home),
    ],
};

/// The answer page may still be loading after the click.
const ANSWER_READS: u32 = 10;
const ANSWER_PAUSE: Duration = Duration::from_millis(500);

/// Labels of the claim button, in French and in English. Any other text stops the claim.
const BUTTONS: [&str; 2] = ["Ajouter au compte", "Add to Account"];

/// Two independent signs. Only booleans leave the page, not the account identifier.
pub(crate) const SESSION_JS: &str = r#"
let info = null;
try { info = JSON.parse(document.querySelector('[data-userinfo]').getAttribute('data-userinfo')).logged_in; } catch {}
const id = window.g_AccountID;
return { info: typeof info === 'boolean' ? info : null, id: typeof id === 'number' ? id > 0 : null };"#;

/// The product itself, or the free package that contains it. Nothing else leaves the page.
pub(crate) const OWNED_JS: &str = r#"
const r = await get('/dynamicstore/userdata/?t=' + Date.now());
const apps = r.json?.rgOwnedApps, packages = r.json?.rgOwnedPackages;
const has = (list, id) => list.map(String).includes(id);
return { status: r.status, owned: Array.isArray(apps) && Array.isArray(packages) ? has(apps, ARGS.app) || (ARGS.sub !== null && has(packages, ARGS.sub)) : null };"#;

pub(crate) const LANG_JS: &str =
    "return [document.documentElement.lang].filter(Boolean).map(l => l.slice(0, 20));";

const LANGUAGE: Language = Language {
    codes: &["fr", "en"],
    js: LANG_JS,
    what: "Steam page language, French or English expected",
};

/// Reading of the box, shared by the read and by the check made again before the click.
///
/// Every number next to a currency is counted: the original price and the final price, not one
/// more. The rest of the page is not judged: it legitimately offers other purchases.
macro_rules! order {
    () => {
        r#"
const drawn = e => e.getClientRects().length > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
const forms = [...document.querySelectorAll('form')].filter(f => [...f.elements].some(i => i.name === 'subid' && i.value === ARGS.sub));
const form = forms.length === 1 ? forms[0] : null, box = form?.closest('.game_area_purchase_game') ?? null;
const inside = css => box ? [...box.querySelectorAll(css)].filter(drawn) : [];
const field = name => form ? [...form.elements].filter(i => i.name === name).map(i => i.value) : [];
const buttons = inside('a, button, input[type=submit], input[type=button], [role=button]').filter(b => !b.matches('.tooltip'));
// The title is left out: "DLC 2" is not an amount.
let words = '';
if (box) {
    const walk = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
        const e = walk.currentNode.parentElement;
        if (!e.closest('h1, h2, script, style, noscript') && drawn(e)) words += ' ' + walk.currentNode.data;
    }
}
// Case-insensitive, and glued to the number or not: "5eur", "5 euros", "EUR 5".
const coin = '(?:\\p{Sc}|(?<!\\p{L})(?:euros?|dollars?|EUR|USD|GBP|CHF|CAD|AUD|NZD|PLN|SEK|NOK|DKK|CZK|HUF|RON|TRY|JPY|CNY|KRW|BRL|MXN|zł|kr|руб)(?!\\p{L}))';
const amount = new RegExp(`${coin}\\s*\\d[\\d.,]*(?:--)?|\\d[\\d.,]*(?:--)?\\s*${coin}`, 'giu');
const lasting = /par (?:mois|an|semaine)|\/\s*(?:mois|an|month|mo|year)(?!\p{L})|mensuel|annuel|abonnement|per (?:month|year|week)|monthly|yearly|subscription/iu;
const order = {
    langs: [document.documentElement.lang].filter(Boolean),
    path: location.pathname,
    gate: location.pathname.startsWith('/agecheck') || [...document.querySelectorAll('#app_agegate, #agegate, select[name="ageYear"], #ageYear')].some(drawn),
    owned: [...document.querySelectorAll('.game_area_already_owned')].some(drawn),
    needs: [...document.querySelectorAll('.game_area_dlc_bubble')].filter(drawn).length,
    forms: forms.length,
    // The site's own function finds the form by this name. Without it, it fills the cart.
    named: [...document.querySelectorAll('form')].filter(f => f.getAttribute('name') === 'add_to_cart_' + ARGS.sub).map(f => f === form),
    action: form ? form.getAttribute('action') : null,
    method: form ? form.method : null,
    subs: field('subid'),
    apps: field('navdata_appid'),
    prices: inside('.discount_final_price, .game_purchase_price').map(text),
    originals: inside('.discount_original_price').map(text),
    amounts: (words.match(amount) ?? []).length,
    lasting: lasting.test(words),
    labels: buttons.map(b => text(b) || b.value || ''),
    link: buttons.length === 1 ? (buttons[0].getAttribute('href') ?? '').replace(/\s+/g, '') : null,
    asks: inside('input:not([type=hidden]):not([type=submit]):not([type=button]), select, textarea').length,
};
"#
    };
}

pub(crate) const ORDER_JS: &str = concat!(order!(), "return order;");

pub(crate) const CLICK_JS: &str = concat!(
    order!(),
    r#"
if (!same(order, ARGS.order) || buttons.length !== 1 || buttons[0].disabled) return false;
buttons[0].click();
return true;"#
);

/// The form led somewhere else.
const CLICK_DONE_JS: &str = "return !location.pathname.startsWith('/app/');";

/// Steam's answer to the claim. A refusal shows in `#error_box .error`, the same block in every
/// language: the page may be in French or in English, so its text is only a hint. An address judged
/// invalid has the same shape but says nothing about the product. What a success looks like is not
/// known: only ownership proves it.
///
/// Nothing from the page leaves it: a hint chosen from a list, a length and a fingerprint, to
/// recognise later a text already seen without having written it down.
pub(crate) const ANSWER_JS: &str = r#"
if (location.pathname.startsWith('/app/')) return null;
const drawn = e => e.getClientRects().length > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
const boxes = [...document.querySelectorAll('#error_box')].filter(e => drawn(e) && [...e.querySelectorAll('.error')].some(s => drawn(s) && text(s)));
const said = boxes.map(text).join(' ');
const hints = [
    ['claim refused', /lors de l'ajout de ce produit à votre compte Steam/iu],
    ['base game', /jeu de base|base game|require\w* ownership|nécessite/iu],
    ['region', /région|region|pays|country/iu],
    ['already owned', /déjà|already/iu],
    ['later', /plus tard|réessay|later|try again/iu],
    ['invalid address', /url valide|valid url/iu],
];
const print = s => new TextEncoder().encode(s).reduce((h, b) => BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n), 0xcbf29ce484222325n).toString(16).padStart(16, '0');
const hint = boxes.length ? hints.find(([, seen]) => seen.test(said))?.[0] ?? 'other' : 'none';
return {
    added: location.pathname.startsWith('/freelicense/'),
    refused: boxes.length > 0 && hint !== 'invalid address', hint,
    length: [...said].length, print: print(said || text(document.querySelector('h2.pageheader, h1, h2'))),
};"#;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Answer {
    /// The page really is the one that answers the claim.
    added: bool,
    refused: bool,
    hint: String,
    length: u32,
    print: String,
}

#[derive(Deserialize)]
struct Signs {
    info: Option<bool>,
    id: Option<bool>,
}

impl Signs {
    fn status(&self) -> Option<SessionStatus> {
        match (self.info?, self.id?) {
            (true, true) => Some(SessionStatus::Connected),
            (false, false) => Some(SessionStatus::Disconnected),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Owned {
    status: u16,
    owned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Order {
    langs: Vec<String>,
    path: String,
    /// Age requested. Up to the user to answer.
    gate: bool,
    owned: bool,
    /// "Requires the base game" notices on screen. Recorded, never interpreted.
    needs: u32,
    forms: u32,
    /// Forms the button would send: exactly one, the one that was just read.
    named: Vec<bool>,
    action: Option<String>,
    method: Option<String>,
    subs: Vec<String>,
    apps: Vec<String>,
    prices: Vec<String>,
    /// Price outside the promotion: a real amount, otherwise the product is permanently free.
    originals: Vec<String>,
    amounts: u32,
    /// The box mentions a recurring payment.
    lasting: bool,
    labels: Vec<String>,
    link: Option<String>,
    /// Fields or checkboxes to fill in inside the box.
    asks: u32,
}

/// What the box allows.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Raw total, to submit to the guard.
    Total(Option<String>),
    /// No free form left for this `subid`.
    Gone,
}

impl Order {
    fn settled(&self) -> bool {
        self.gate || self.owned || self.forms > 0
    }

    fn judge(&self, site: &Site, app: &str, sub: &str) -> Result<Verdict, StoreError> {
        let changed = |what| Err(StoreError::StoreChanged { what });
        if self.gate {
            return Err(StoreError::Action(ActionReason::AcceptTerms));
        }
        LANGUAGE.require(&self.langs)?;
        if !is_product(&self.path, app) {
            return changed("page of another Steam product");
        }
        if self.forms == 0 {
            return Ok(Verdict::Gone);
        }
        // Owned and still up for grabs: the page contradicts itself.
        if self.owned {
            return changed("Steam product already owned");
        }
        let free = format!("https://{}/freelicense/addfreelicense/", site.host);
        let post = self.method.as_deref() == Some("post");
        // Two forms for the same `subid`, or a purchase: none is chosen.
        if self.forms != 1
            || self.named != [true]
            || !post
            || self.action.as_deref() != Some(free.as_str())
        {
            return changed("Steam free form");
        }
        if self.subs != [sub] || self.apps != [app] {
            return changed("Steam form references");
        }
        if self.asks != 0 {
            return Err(StoreError::Action(ActionReason::AcceptTerms));
        }
        let known = matches!(self.labels.as_slice(), [one] if BUTTONS.contains(&one.as_str()));
        let link = format!("javascript:addToCart({sub});");
        if !known || self.link.as_deref() != Some(link.as_str()) {
            return changed("Steam claim button");
        }
        // A single original price and a single final price. One more amount stays unexplained.
        let paid = matches!(self.originals.as_slice(), [one] if is_due(one));
        let alone = paid && self.amounts == 2 && !self.lasting;
        Ok(Verdict::Total(match self.prices.as_slice() {
            [price] if alone => Some(price.clone()),
            _ => None,
        }))
    }
}

/// An amount due: a currency, and at least one digit that is not zero.
fn is_due(price: &str) -> bool {
    let coin = price.chars().any(|c| matches!(c, '€' | '$' | '£'))
        || ["EUR", "USD", "GBP"].iter().any(|c| price.contains(c));
    coin && price.chars().any(|c| matches!(c, '1'..='9'))
}

/// `/app/<id>`, followed or not by the product name.
fn is_product(path: &str, app: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    parts.next() == Some("app") && parts.next() == Some(app)
}

fn number(text: &str) -> bool {
    (1..=19).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_digit())
        && !text.starts_with('0')
}

/// The site is a parameter so that tests can run the whole path on local pages.
pub(crate) struct Steam {
    pub site: &'static Site,
}

impl Steam {
    pub fn new() -> Self {
        Self { site: &SITE }
    }

    fn page(&self, path: &str) -> Url {
        let mut page = Url::parse("https://store.steampowered.com/").expect("constant address");
        page.set_host(Some(self.site.host)).expect("constant host");
        page.set_path(path);
        page
    }

    fn product_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        if number(&offer.product_ref) {
            Ok(self.page(&format!("/app/{}/", offer.product_ref)))
        } else {
            Err(StoreError::Internal("invalid Steam reference"))
        }
    }

    /// Answer shown after the click. `None` if the page was not left or stays unreadable.
    async fn answer(&self, tab: &Tab, clicked: &Clicked) -> Result<Option<Answer>, StoreError> {
        for _ in 0..ANSWER_READS {
            if let Some(answer) = tab.after::<Answer>(clicked, ANSWER_JS).await? {
                return Ok(Some(answer));
            }
            sleep(ANSWER_PAUSE).await;
        }
        Ok(None)
    }

    async fn owned(&self, tab: &Tab, offer: &Offer) -> Result<bool, StoreError> {
        let what = "Steam library";
        let args = json!({ "app": offer.product_ref, "sub": offer.claim_ref });
        let r: Owned = tab.fetch(what, args, OWNED_JS).await?;
        check_status(r.status)?;
        r.owned.ok_or(StoreError::StoreChanged { what })
    }

    /// The free box of the page already open, in a known language.
    async fn order(&self, tab: &Tab, offer: &Offer, sub: &str) -> Result<Order, StoreError> {
        let mut again = self.product_url(offer)?;
        again.query_pairs_mut().append_pair("l", "french");
        // An age page is not the product page: reloading it would be pointless.
        let args = json!({ "sub": sub });
        let first: Order = tab
            .read("Steam product page", args.clone(), ORDER_JS, |_| true)
            .await?;
        if !first.gate && tab.require_language(&LANGUAGE, again).await? {
            require_session(self, tab).await?;
        }
        let order: Result<Order, _> = tab
            .read_steady("Steam form", args.clone(), ORDER_JS, Order::settled)
            .await;
        match order {
            // Nothing more to wait for if the page has no free form. With a form, it never stopped
            // changing: one more read would prove nothing.
            Err(unsettled @ StoreError::StoreChanged { .. }) => {
                let last: Order = tab
                    .read("Steam product page", args, ORDER_JS, |_| true)
                    .await?;
                if last.forms == 0 {
                    Ok(last)
                } else {
                    Err(unsettled)
                }
            }
            order => order,
        }
    }
}

#[async_trait]
impl Connector for Steam {
    fn site(&self) -> &'static Site {
        self.site
    }

    fn login_url(&self) -> Url {
        self.page("/login/")
    }

    /// Light page, which carries both session signs.
    fn home_url(&self) -> Url {
        self.page("/about/")
    }

    fn owns_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        self.product_url(offer)?;
        Ok(self.home_url())
    }

    fn inspect_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        self.product_url(offer)
    }

    fn claim_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        self.product_url(offer)
    }

    fn user_url(
        &self,
        offer: Option<&Offer>,
        reason: Option<ActionReason>,
    ) -> Result<Url, StoreError> {
        match (offer, reason) {
            (_, Some(ActionReason::SessionExpired)) => Ok(self.login_url()),
            (Some(offer), _) => self.product_url(offer),
            (None, _) => Ok(self.page("/")),
        }
    }

    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        let what = "Steam session";
        tab.read(what, Value::Null, SESSION_JS, |s: &Signs| {
            s.status().is_some()
        })
        .await?
        .status()
        .ok_or(StoreError::StoreChanged { what })
    }

    async fn owns(&self, tab: &Tab, offer: &Offer) -> Result<Ownership, StoreError> {
        // Steam returns an empty library to a stranger: without a session, it proves nothing.
        require_session(self, tab).await?;
        Ok(if self.owned(tab, offer).await? {
            Ownership::Owned
        } else {
            Ownership::NotOwned
        })
    }

    async fn inspect(&self, tab: &Tab, offer: &Offer) -> Result<Confirmation, StoreError> {
        let Some(sub) = offer.claim_ref.as_deref().filter(|sub| number(sub)) else {
            return Ok(Confirmation::Rejected(FailureReason::ProofMismatch));
        };
        require_session(self, tab).await?;
        if self.owned(tab, offer).await? {
            return Ok(Confirmation::AlreadyOwned);
        }
        let order = self.order(tab, offer, sub).await?;
        let raw = match order.judge(self.site, &offer.product_ref, sub)? {
            Verdict::Total(raw) => raw,
            Verdict::Gone => return Ok(Confirmation::Rejected(FailureReason::Unavailable)),
        };
        Ok(match (FreeProof::Total { raw }).verify(offer, Utc::now()) {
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
        let refuse = |reason| Ok(ClaimOutcome::Stopped(Refusal::NotFree(reason)));
        let Some(sub) = offer.claim_ref.as_deref().filter(|sub| number(sub)) else {
            return refuse(FailureReason::ProofMismatch);
        };
        require_session(self, tab).await?;
        if self.owned(tab, offer).await? {
            return Ok(ClaimOutcome::AlreadyOwned);
        }
        let order = self.order(tab, offer, sub).await?;
        // Numbers and booleans: no page text.
        tracing::info!(
            forms = order.forms,
            amounts = order.amounts,
            buttons = order.labels.len(),
            fields = order.asks,
            base_game_notices = order.needs,
            age_gate = order.gate,
            already_owned = order.owned,
            "Steam page before the claim"
        );
        let raw = match order.judge(self.site, &offer.product_ref, sub)? {
            Verdict::Total(raw) => raw,
            Verdict::Gone => return refuse(FailureReason::Unavailable),
        };
        let permit = match guard.authorize_final_click(&FreeProof::Total { raw }).await {
            Ok(permit) => permit,
            Err(refusal) => return Ok(ClaimOutcome::Stopped(refusal)),
        };
        let args = json!({ "sub": sub, "order": order });
        let clicked = tab.final_click(args, CLICK_JS, permit).await?;
        tab.after_click(&clicked, CLICK_DONE_JS).await?;
        let answer = self.answer(tab, &clicked).await?;
        match &answer {
            Some(a) => tracing::info!(
                expected_page = a.added,
                refused = a.refused,
                hint = a.hint.as_str(),
                characters = a.length,
                fingerprint = a.print.as_str(),
                "Steam click sent"
            ),
            None => tracing::warn!("Steam click sent, no readable answer"),
        }
        // Refusal on screen: `core` reads ownership once more, which prevails, then reports it.
        if answer.is_some_and(|a| a.added && a.refused) {
            return Err(StoreError::Action(ActionReason::StoreRefused));
        }
        Ok(ClaimOutcome::Clicked)
    }
}
