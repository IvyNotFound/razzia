//! Epic : page produit, puis page de commande, en français.
//!
//! La page produit dit si le jeu est offert (et non gratuit en permanence) et si le compte le
//! possède. La page de commande donne le total et le texte de renonciation au droit de
//! rétractation, vérifié avant le clic, puis de nouveau dans la fenêtre affichée ensuite.

use crate::{
    shop::{Connector, require_session},
    tab::{Clicked, Site, Tab},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use razzia_contracts::{
    money::{Money, is_exactly_zero},
    offer::{ActionReason, FailureReason, Offer, StoreId},
    proof::{FreeProof, is_epic_withdrawal_waiver},
    store::*,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{Instant, sleep};
use url::Url;

pub(crate) static SITE: Site = Site {
    store: StoreId::Epic,
    name: "Epic Games",
    host: "store.epicgames.com",
    allowed: &[
        "epicgames.com",
        "accounts.google.com",
        "facebook.com",
        "appleid.apple.com",
        "login.live.com",
        "account.sony.com",
        "accounts.nintendo.com",
        "steamcommunity.com",
    ],
    blocked: &["cart"],
};

const HOME: &str = "https://store.epicgames.com/fr/";
const LOGIN: &str =
    "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fstore.epicgames.com%2Ffr%2F";

const OWNED: &str = "Dans la bibliothèque";
/// Libellés d'un produit que le compte ne possède pas.
const NOT_OWNED: [&str; 3] = ["Obtenir", "Acheter maintenant", "Précommander"];
const FINAL_BUTTON: &str = "Ajouter à la bibliothèque";
const CANCEL: &str = "Annuler";
const LEARN_MORE: &str = "En savoir plus";
/// La renonciation s'affiche juste après le clic.
const WAIVER_WAIT: Duration = Duration::from_secs(12);
const WAIVER_POLL: Duration = Duration::from_millis(400);

/// Deux indices indépendants : s'ils se contredisent, la page est en train de changer.
pub(crate) const SESSION_JS: &str = r#"
return {
    nav: document.querySelector('egs-navigation')?.getAttribute('isloggedin') ?? null,
    root: window.__reactRouterDataRouter?.state?.loaderData?.root?.isAuthenticated ?? null,
};"#;

pub(crate) const PRODUCT_JS: &str = r#"
const page = window.__reactRouterDataRouter?.state?.loaderData?.['routes/pdp/pdp']?.productPage;
const c = page?.pageContent;
return {
    slug: location.pathname.split('/').filter(Boolean).pop() ?? '',
    missing: out.status === 404,
    title: c?.title ?? null,
    offer_type: c?.offerType ?? null,
    sandbox_id: c?.sandboxId ?? null,
    offer_id: c?.offerId ?? null,
    cover: c?.media?.offerTall?.url ?? null,
    timeline: (page?.purchase?.timeline ?? []).map(t => ({
        kind: t.type ?? null, since: t.purchaseStateEffectiveDate ?? null,
        sandbox_id: t.offer?.sandboxId ?? null, offer_id: t.offer?.offerId ?? null,
        price: t.price?.type ?? null, raw: t.price?.rawPrice ?? null,
        currency: t.price?.currencyCode ?? null, decimals: t.price?.currencyDecimals ?? null,
        original: t.discount?.originalPriceDisplay ?? null, end: t.discount?.discountEndDate ?? null,
    })),
    buttons: [...document.querySelectorAll('main button[class*="sidebarBuyButton"]')].map(text),
};"#;

/// Bandeau de cookies de la boutique (OneTrust), à ne jamais confondre avec un texte à accepter.
macro_rules! cookies {
    () => {
        r#"
const cookies = [...document.querySelectorAll('[id^="onetrust-"], #onetrust-consent-sdk')];
const isCookie = e => cookies.some(c => c.contains(e));
const buttons = [...document.querySelectorAll('button')].filter(b => shown(b, 4));
"#
    };
}

/// Rend `asked` tant qu'un bandeau est affiché. Ne fait que refuser, et seulement si un unique
/// bouton le dit sans ambiguïté.
pub(crate) const COOKIES_JS: &str = concat!(
    cookies!(),
    r#"
const asked = buttons.some(isCookie);
const refuse = buttons.filter(b => isCookie(b) && ['Tout refuser', 'Refuser tout', 'Refuser', 'Continuer sans accepter'].includes(text(b)));
if (ARGS.refuse && refuse.length === 1) refuse[0].click();
return { asked, refusable: refuse.length === 1 };"#
);

/// Relevé de la commande, partagé par la lecture et par la revérification avant le clic.
///
/// Les montants sont cherchés dans toute la page, avant tout tri. Ceux des lignes liées à un
/// moyen de paiement sont seulement comptés : ni leur texte ni leur valeur ne sort de la page.
/// Un prix n'est tenu pour « ancien » que si son style le barre.
macro_rules! order {
    () => {
        concat!(
            cookies!(),
            r#"
const private = /wallet|solde|carte|card|paypal|visa|mastercard|paiement|payment|prélev|débit|récompense|reward|@/i;
const mark = '(?:\\p{Sc}|(?:EUR|USD|GBP|CHF|CAD|AUD|PLN)(?![A-Za-z])|euros?(?![a-z]))';
const number = '-?(?:\\d{1,3}(?:[ .\\u00a0\\u202f]\\d{3})+|\\d+)(?:[.,](?:\\d+|--))?';
const money = () => new RegExp(`${number}\\s*${mark}|${mark}\\s*${number}`, 'giu');
const clean = s => s.replace(/\s+/g, ' ').trim();
const page = [document.body, ...[...document.querySelectorAll('*')].flatMap(e => [...(e.shadowRoot?.children ?? [])])]
    .filter(e => !['STYLE', 'SCRIPT'].includes(e.tagName)).map(e => e.innerText ?? '').join('\n');
const lines = page.split('\n').map(clean).filter(Boolean);
const found = [...page.matchAll(money())].map(m => {
    const end = page.indexOf('\n', m.index + m[0].length);
    const around = page.slice(page.lastIndexOf('\n', m.index) + 1, end < 0 ? undefined : end);
    return { amount: clean(m[0]), hidden: private.test(around) };
});
for (const e of document.querySelectorAll('body *')) {
    if (!getComputedStyle(e).textDecorationLine.includes('line-through')) continue;
    if (getComputedStyle(e.parentElement).textDecorationLine.includes('line-through')) continue;
    const old = clean(e.innerText ?? '');
    const at = found.findIndex(f => f.amount === old);
    if (at >= 0) found.splice(at, 1);
}
const label = /^total(?: à payer)?\s*:?\s*/i;
const finals = [...document.querySelectorAll('button')].filter(b => text(b) === ARGS.button);
const order = {
    offers: location.pathname.endsWith('/purchase') ? new URLSearchParams(location.search).getAll('offers') : [],
    titled: lines.includes(clean(ARGS.title)),
    amounts: found.filter(f => !f.hidden).map(f => f.amount),
    hidden: found.filter(f => f.hidden && /[1-9]/.test(f.amount)).length,
    totals: lines.flatMap((l, i) => {
        if (!label.test(l)) return [];
        const rest = l.replace(label, '');
        if (rest && !new RegExp(`^(?:${money().source})$`, 'iu').test(rest)) return [];
        const value = rest || lines[i + 1] || '';
        return [private.test(value) ? '' : value.slice(0, 60)];
    }),
    frames: [...document.querySelectorAll('iframe, frame, object, embed')].filter(f => shown(f, 4) && !/^https:\/\/([a-z0-9-]+\.)*hcaptcha\.com\//.test(f.src ?? '')).length,
    buttons: finals.length,
    enabled: finals.length === 1 && !finals[0].disabled,
    boxes: document.querySelectorAll('input[type=checkbox]').length,
    asks: buttons.filter(b => /accept/i.test(text(b))).length,
};
"#
        )
    };
}

pub(crate) const ORDER_JS: &str = concat!(order!(), "return order;");

pub(crate) const CLICK_JS: &str = concat!(
    order!(),
    r#"
if (!same(order, ARGS.order) || !order.enabled) return false;
finals[0].click();
return true;"#
);

/// Textes de la page, présents dans ses scripts avant même le clic.
pub(crate) const WAIVER_JS: &str = r#"
const found = {};
for (const script of document.scripts) {
    if (script.src || !script.textContent.includes('eu.waiver.')) continue;
    const source = script.textContent.replace(/\\u([0-9a-f]{4})/gi, (_, hex) => String.fromCharCode(parseInt(hex, 16)));
    for (const [, key, raw] of source.matchAll(/"eu\.waiver\.(title|content)":"((?:[^"\\]|\\.)*)"/g))
        found[key] = JSON.parse('"' + raw + '"');
}
return { title: found.title ?? null, content: found.content ?? null };"#;

/// Fenêtre affichée après le clic : la plus petite zone visible qui contient un bouton
/// d'acceptation et un titre. Le bandeau de cookies n'en est pas une.
macro_rules! dialog {
    () => {
        concat!(
            cookies!(),
            r#"
const accepts = buttons.filter(b => /accept/i.test(text(b)) && !isCookie(b));
let box = accepts[0] ?? null;
while (box && box !== document.body && !box.querySelector('h1, h2, h3, [role=heading]')) box = box.parentElement;
const dialog = accepts.length === 0 ? null : {
    accepts: accepts.length,
    text: box === document.body ? '' : (box?.innerText ?? ''),
    buttons: [...(box?.querySelectorAll('button') ?? [])].map(b => b.innerText.trim()).filter(Boolean),
    boxes: box?.querySelectorAll('input').length ?? 0,
};
"#
        )
    };
}

pub(crate) const DIALOG_JS: &str = concat!(dialog!(), "return { dialog };");

pub(crate) const ACCEPT_JS: &str = concat!(
    dialog!(),
    r#"
if (!dialog || !same(dialog, ARGS.dialog) || accepts.length !== 1 || accepts[0].disabled) return false;
accepts[0].click();
return true;"#
);

pub(crate) const DONE_JS: &str = r#"return !location.pathname.endsWith('/purchase') || /merci|ajouté à votre bibliothèque/i.test(document.body.innerText);"#;

#[derive(Deserialize)]
struct Session {
    nav: Option<String>,
    root: Option<bool>,
}

impl Session {
    fn status(&self) -> Option<SessionStatus> {
        match (self.nav.as_deref(), self.root) {
            (Some("true"), Some(true)) => Some(SessionStatus::Connected),
            (Some("false"), Some(false)) => Some(SessionStatus::Disconnected),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Product {
    slug: String,
    missing: bool,
    title: Option<String>,
    offer_type: Option<String>,
    sandbox_id: Option<String>,
    offer_id: Option<String>,
    cover: Option<String>,
    timeline: Vec<Period>,
    buttons: Vec<String>,
}

/// Une période de vente. La page annonce celle en cours et les suivantes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Period {
    kind: Option<String>,
    since: Option<DateTime<Utc>>,
    sandbox_id: Option<String>,
    offer_id: Option<String>,
    price: Option<String>,
    raw: Option<i64>,
    currency: Option<String>,
    decimals: Option<u32>,
    original: Option<String>,
    end: Option<DateTime<Utc>>,
}

/// Ce que la page produit établit pour un jeu offert.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Gift {
    title: String,
    claim_ref: String,
    original: Money,
    end: DateTime<Utc>,
    cover: Option<String>,
}

fn is_id(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_slug(s: &str) -> bool {
    (1..=120).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// « 13,49 € » en centimes. `None` au moindre doute.
fn cents(raw: &str) -> Option<u32> {
    let text: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let (whole, cents) = text.strip_suffix('€')?.split_once(',')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(cents) || cents.len() != 2 {
        return None;
    }
    let (whole, cents): (u32, u32) = (whole.parse().ok()?, cents.parse().ok()?);
    whole.checked_mul(100)?.checked_add(cents)
}

fn cover(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let image = url.scheme() == "https" && url.host_str()?.ends_with(".epicgames.com");
    image.then(|| url.into())
}

impl Product {
    /// La page a fini de se remplir.
    fn complete(&self) -> bool {
        self.missing || (self.title.is_some() && self.buttons.len() == 1)
    }

    fn owned(&self) -> Result<bool, StoreError> {
        match self.buttons.as_slice() {
            [label] if label == OWNED => Ok(true),
            [label] if NOT_OWNED.contains(&label.as_str()) => Ok(false),
            _ => Err(StoreError::StoreChanged {
                what: "bouton du produit",
            }),
        }
    }

    /// Offert pour toujours à qui le prend maintenant, et payant le reste du temps.
    fn gift(&self, now: DateTime<Utc>) -> Result<Gift, FailureReason> {
        let (kept, changed) = (FailureReason::NotFreeToKeep, FailureReason::StoreChanged);
        if self.missing {
            return Err(FailureReason::Unavailable);
        }
        // Une édition contient le jeu ; un DLC ou un lot, pas forcément.
        if !matches!(self.offer_type.as_deref(), Some("BASE_GAME" | "EDITION")) {
            return Err(kept);
        }
        let started = |p: &&Period| p.since.is_some_and(|since| since <= now);
        // Horloge locale en retard : la première période est celle en cours.
        let current = self
            .timeline
            .iter()
            .rfind(started)
            .or(self.timeline.first())
            .ok_or(changed)?;
        if current.kind.as_deref() != Some("AVAILABLE") {
            return Err(FailureReason::Unavailable);
        }
        if current.price.as_deref() != Some("CLAIM") || current.raw != Some(0) {
            return Err(FailureReason::TotalNotZero);
        }
        // Sans prix barré, le jeu est gratuit en permanence.
        let original = current.original.as_deref().ok_or(kept)?;
        let end = current.end.ok_or(kept)?;
        if end <= now {
            return Err(FailureReason::Unavailable);
        }
        let minor = cents(original).ok_or(changed)?;
        if minor == 0 {
            return Err(kept);
        }
        if current.currency.as_deref() != Some("EUR") || current.decimals != Some(2) {
            return Err(changed);
        }
        let (Some(sandbox), Some(id), Some(title)) =
            (&self.sandbox_id, &self.offer_id, &self.title)
        else {
            return Err(changed);
        };
        if !is_id(sandbox)
            || !is_id(id)
            || current.sandbox_id.as_ref() != Some(sandbox)
            || current.offer_id.as_ref() != Some(id)
        {
            return Err(changed);
        }
        Ok(Gift {
            title: title.split_whitespace().collect::<Vec<_>>().join(" "),
            claim_ref: format!("{sandbox}-{id}"),
            original: Money {
                minor,
                currency: "EUR".into(),
            },
            end,
            cover: self.cover.as_deref().and_then(cover),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Order {
    offers: Vec<String>,
    titled: bool,
    /// Tous les montants de la page, sauf l'ancien prix barré et ceux comptés dans `hidden`.
    amounts: Vec<String>,
    /// Montants non nuls sur une ligne liée à un moyen de paiement. Jamais lus.
    hidden: u32,
    /// Ce qui suit chaque libellé « Total ».
    totals: Vec<String>,
    /// Cadres dont le contenu ne peut pas être lu.
    frames: u32,
    buttons: u32,
    enabled: bool,
    boxes: u32,
    /// Boutons « accepter » déjà affichés avant le clic.
    asks: u32,
}

impl Order {
    /// Texte brut à soumettre au garde. Un seul montant non nul sur la page suffit à refuser, et
    /// c'est lui qui est rendu. Au 2026-12-27, la page n'affiche qu'un montant, sans libellé
    /// « Total » : à défaut de libellé, ce montant unique fait foi.
    pub fn total(&self) -> Option<String> {
        if self.hidden != 0 || self.frames != 0 {
            return None;
        }
        if let Some(due) = self.amounts.iter().find(|a| !is_exactly_zero(a)) {
            return Some(due.clone());
        }
        match (self.totals.as_slice(), self.amounts.as_slice()) {
            ([total], _) => Some(total.clone()),
            ([], [only]) => Some(only.clone()),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Cookies {
    asked: bool,
    refusable: bool,
}

#[derive(Deserialize)]
struct Waiver {
    title: Option<String>,
    content: Option<String>,
}

impl Waiver {
    fn recognised(&self) -> bool {
        let (Some(title), Some(content)) = (&self.title, &self.content) else {
            return false;
        };
        is_epic_withdrawal_waiver(title, &without_link(content))
    }
}

/// Retire le balisage et le lien « En savoir plus », qui ne font pas partie du texte accepté.
fn without_link(content: &str) -> String {
    let mut text = String::new();
    let mut inside = false;
    for c in content.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            c if !inside => text.push(c),
            _ => {}
        }
    }
    text.replacen(LEARN_MORE, "", 1)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Dialog {
    accepts: u32,
    text: String,
    buttons: Vec<String>,
    boxes: u32,
}

#[derive(Deserialize)]
struct DialogReply {
    dialog: Option<Dialog>,
}

impl Dialog {
    /// La fenêtre ne contient que la renonciation : un titre, le texte, deux boutons.
    fn is_waiver(&self) -> bool {
        let accept = |b: &str| matches!(b, "J'accepte" | "J’accepte");
        let known = match self.buttons.as_slice() {
            [a, b] => (accept(a) && b == CANCEL) || (a == CANCEL && accept(b)),
            _ => false,
        };
        if !known || self.accepts != 1 || self.boxes != 0 {
            return false;
        }
        let Some((title, body)) = self.text.trim_start().split_once('\n') else {
            return false;
        };
        let mut body = body.replacen(LEARN_MORE, "", 1);
        for button in &self.buttons {
            let Some(at) = body.rfind(button.as_str()) else {
                return false;
            };
            body.replace_range(at..at + button.len(), "");
        }
        is_epic_withdrawal_waiver(title, &body)
    }
}

fn url(raw: &'static str) -> Url {
    Url::parse(raw).expect("adresse constante")
}

fn product_url(offer: &Offer) -> Result<Url, StoreError> {
    if !is_slug(&offer.product_ref) {
        return Err(StoreError::Internal("référence Epic invalide"));
    }
    let mut page = url(HOME);
    page.set_path(&format!("/fr/p/{}", offer.product_ref));
    Ok(page)
}

fn order_url(claim_ref: &str) -> Url {
    let mut page = url("https://store.epicgames.com/purchase");
    page.query_pairs_mut()
        .append_pair("offers", &format!("1-{claim_ref}"));
    page
}

pub(crate) struct Epic;

impl Epic {
    /// La page doit être celle du jeu demandé : un bouton ne vaut que pour son jeu.
    async fn product(&self, tab: &Tab, offer: &Offer) -> Result<Product, StoreError> {
        let product: Product = tab
            .read_steady("page produit Epic", PRODUCT_JS, Product::complete)
            .await?;
        if product.slug == offer.product_ref {
            Ok(product)
        } else {
            Err(StoreError::StoreChanged {
                what: "page d'un autre jeu",
            })
        }
    }

    /// Écarte le bandeau de cookies en refusant, jamais en acceptant.
    pub async fn clear_cookies(&self, tab: &Tab) -> Result<(), StoreError> {
        let what = "bandeau de cookies";
        let look = |refuse| (json!({ "refuse": refuse }), COOKIES_JS);
        let (args, js) = look(false);
        let seen: Cookies = tab.read(what, args, js, |_| true).await?;
        if !seen.asked {
            return Ok(());
        }
        if !seen.refusable {
            return Err(StoreError::StoreChanged { what });
        }
        let (args, js) = look(true);
        let _: Cookies = tab.read(what, args, js, |_| true).await?;
        let (args, js) = look(false);
        tab.read(what, args, js, |c: &Cookies| !c.asked).await?;
        Ok(())
    }

    /// Après le clic : accepter la renonciation si c'est bien elle, et elle seule.
    async fn finish(&self, tab: &Tab, clicked: &Clicked) -> Result<(), StoreError> {
        let terms = StoreError::Action(ActionReason::AcceptTerms);
        let until = Instant::now() + WAIVER_WAIT;
        while Instant::now() < until {
            sleep(WAIVER_POLL).await;
            let Some(dialog) = tab.after::<DialogReply>(clicked, DIALOG_JS).await? else {
                continue;
            };
            let Some(dialog) = dialog.dialog else {
                if tab.after::<bool>(clicked, DONE_JS).await? == Some(true) {
                    return Ok(());
                }
                continue;
            };
            // Une fenêtre en cours d'affichage est relue une fois avant d'être jugée.
            sleep(WAIVER_POLL).await;
            let steady = tab.after::<DialogReply>(clicked, DIALOG_JS).await?;
            let steady = steady.and_then(|d| d.dialog).unwrap_or(dialog);
            if !steady.is_waiver()
                || !tab
                    .accept(clicked, json!({ "dialog": steady }), ACCEPT_JS)
                    .await?
            {
                return Err(terms);
            }
            return tab.after_click(clicked, DONE_JS).await;
        }
        Ok(())
    }
}

#[async_trait]
impl Connector for Epic {
    fn site(&self) -> &'static Site {
        &SITE
    }

    fn login_url(&self) -> Url {
        url(LOGIN)
    }

    fn home_url(&self) -> Url {
        url(HOME)
    }

    fn owns_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        product_url(offer)
    }

    fn inspect_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        product_url(offer)
    }

    fn claim_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        product_url(offer)
    }

    fn user_url(
        &self,
        offer: Option<&Offer>,
        reason: Option<ActionReason>,
    ) -> Result<Url, StoreError> {
        match (offer, reason) {
            (_, Some(ActionReason::SessionExpired)) => Ok(url(LOGIN)),
            (Some(offer), _) => product_url(offer),
            (None, _) => Ok(url(HOME)),
        }
    }

    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        let what = "session Epic";
        tab.read(what, Value::Null, SESSION_JS, |s: &Session| {
            s.status().is_some()
        })
        .await?
        .status()
        .ok_or(StoreError::StoreChanged { what })
    }

    async fn owns(&self, tab: &Tab, offer: &Offer) -> Result<Ownership, StoreError> {
        require_session(self, tab).await?;
        let product = self.product(tab, offer).await?;
        // Une page retirée de la vente ne dit rien de la possession.
        Ok(if product.owned()? {
            Ownership::Owned
        } else {
            Ownership::NotOwned
        })
    }

    async fn inspect(&self, tab: &Tab, offer: &Offer) -> Result<Confirmation, StoreError> {
        require_session(self, tab).await?;
        let product = self.product(tab, offer).await?;
        let gift = match product.gift(Utc::now()) {
            Ok(gift) => gift,
            Err(FailureReason::StoreChanged) => {
                return Err(StoreError::StoreChanged {
                    what: "offre de la page produit",
                });
            }
            Err(reason) => return Ok(Confirmation::Rejected(reason)),
        };
        if product.owned()? {
            return Ok(Confirmation::AlreadyOwned);
        }
        Ok(Confirmation::Confirmed(Box::new(Offer {
            title: gift.title,
            claim_ref: Some(gift.claim_ref),
            cover_url: gift.cover.or_else(|| offer.cover_url.clone()),
            original_price: Some(gift.original),
            ends_at: Some(gift.end),
            ..offer.clone()
        })))
    }

    async fn claim(
        &self,
        tab: &Tab,
        offer: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError> {
        let refuse = |reason| Ok(ClaimOutcome::Stopped(Refusal::NotFree(reason)));
        require_session(self, tab).await?;
        let product = self.product(tab, offer).await?;
        if !product.missing && product.owned()? {
            return Ok(ClaimOutcome::AlreadyOwned);
        }
        let gift = match product.gift(Utc::now()) {
            Ok(gift) => gift,
            Err(reason) => return refuse(reason),
        };
        if offer.claim_ref.as_ref() != Some(&gift.claim_ref) {
            return refuse(FailureReason::ProofMismatch);
        }

        tab.goto(order_url(&gift.claim_ref)).await?;
        let args = json!({ "title": gift.title, "button": FINAL_BUTTON });
        self.clear_cookies(tab).await?;
        let order: Order = tab
            .read("bouton de commande", args.clone(), ORDER_JS, |o: &Order| {
                o.enabled && !o.amounts.is_empty()
            })
            .await?;
        if order.offers != [format!("1-{}", gift.claim_ref)] || !order.titled {
            return refuse(FailureReason::ProofMismatch);
        }
        // Une case à cocher est un consentement que personne n'a validé.
        let terms = StoreError::Action(ActionReason::AcceptTerms);
        if order.boxes != 0 || order.asks != 0 {
            return Err(terms);
        }
        let waiver: Waiver = tab
            .read("texte de renonciation", Value::Null, WAIVER_JS, |_| true)
            .await?;
        if !waiver.recognised() {
            return Err(terms);
        }

        let proof = FreeProof::Total { raw: order.total() };
        let permit = match guard.authorize_final_click(&proof).await {
            Ok(permit) => permit,
            Err(refusal) => return Ok(ClaimOutcome::Stopped(refusal)),
        };
        let mut args = args;
        args["order"] = json!(order);
        let clicked = tab.final_click(args, CLICK_JS, permit).await?;
        self.finish(tab, &clicked).await?;
        Ok(ClaimOutcome::Clicked)
    }
}

/// Pour les tests qui lisent la fenêtre dans un vrai document.
#[cfg(test)]
pub(crate) fn is_waiver(reply: &Value) -> bool {
    serde_json::from_value::<DialogReply>(reply.clone())
        .ok()
        .and_then(|r| r.dialog)
        .is_some_and(|d| d.is_waiver())
}
