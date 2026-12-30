//! Epic: product page, then order page, both in French.
//!
//! The product page says whether the game is given away (rather than permanently free) and whether
//! the account owns it. The order page gives the total and the withdrawal waiver text, which is
//! checked before the click, then again in the dialog shown afterwards.
//!
//! The order follows the browser language, not the product page's. Both are therefore checked, and
//! requested again in French at most once through the site's own `lang` parameter.

use crate::{
    shop::{Connector, require_session},
    tab::{Clicked, End, Gesture, Kind, Language, Site, Tab},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use razzia_contracts::{
    money::{Money, is_exactly_zero},
    offer::{ActionReason, FailureReason, Offer, StoreId},
    proof::{FreeProof, is_epic_order_notice, is_epic_withdrawal_waiver},
    store::*,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Mutex, time::Duration};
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
    pages: &[
        ("store.epicgames.com", "/purchase", Kind::Order),
        ("store.epicgames.com", "/fr/p/*", Kind::Product),
        ("store.epicgames.com", "/p/*", Kind::Product),
        ("store.epicgames.com", "/fr/", Kind::Home),
        ("store.epicgames.com", "/", Kind::Home),
        // Reported by other projects, never seen by this one.
        (
            "www.epicgames.com",
            "/id/login/switch-account",
            Kind::AccountChoice,
        ),
        ("www.epicgames.com", "/id/login", Kind::Login),
        ("www.epicgames.com", "/id/login/*", Kind::Login),
    ],
};

/// No language, as on every page shown to the user: Epic follows the browser.
const LOGIN: &str =
    "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fstore.epicgames.com%2F";

const OWNED: &str = "Dans la bibliothèque";
/// Labels of a product the account does not own.
const NOT_OWNED: [&str; 3] = ["Obtenir", "Acheter maintenant", "Précommander"];
const FINAL_BUTTON: &str = "Ajouter à la bibliothèque";
const CANCEL: &str = "Annuler";
const LEARN_MORE: &str = "En savoir plus";
/// The waiver appears right after the click.
const WAIVER_WAIT: Duration = Duration::from_secs(12);
/// How long to wait once the waiver is on screen and recognised. On a busy machine each read takes
/// several seconds: stopping at [`WAIVER_WAIT`] would fail the claim one gesture short.
const WAIVER_LIMIT: Duration = Duration::from_secs(60);
/// Longest wait for the end of an accepted order. Closing the window earlier would cancel what a
/// slow page has not sent yet.
const AFTER_ACCEPT: Duration = Duration::from_secs(60);
/// How long a login or an error must stay on screen to count: a detour may renew the session by
/// itself.
const LASTING: Duration = Duration::from_secs(3);
const WAIVER_POLL: Duration = Duration::from_millis(400);

/// Declared languages: the document, the product page data and the order data. The order does not
/// always have a `lang` attribute.
macro_rules! langs {
    () => {
        r#"
const langs = [
    document.documentElement.lang,
    window.__reactRouterDataRouter?.state?.loaderData?.root?.locale,
    ...[...document.scripts].map(s => /"localizationData":\{"locale":"([^"]*)"/.exec(s.textContent)?.[1]),
].filter(Boolean).map(l => String(l).slice(0, 20));
"#
    };
}

pub(crate) const LANG_JS: &str = concat!(langs!(), "return langs;");

const PRODUCT_LANGUAGE: Language = Language {
    codes: &["fr"],
    js: LANG_JS,
    what: "Epic product page language, French expected",
};
const ORDER_LANGUAGE: Language = Language {
    codes: &["fr"],
    js: LANG_JS,
    what: "Epic order language, French expected",
};

/// Two independent signs: if they disagree, the page is still changing.
pub(crate) const SESSION_JS: &str = r#"
return {
    nav: document.querySelector('egs-navigation')?.getAttribute('isloggedin') ?? null,
    root: window.__reactRouterDataRouter?.state?.loaderData?.root?.isAuthenticated ?? null,
};"#;

pub(crate) const PRODUCT_JS: &str = concat!(
    langs!(),
    r#"
const page = window.__reactRouterDataRouter?.state?.loaderData?.['routes/pdp/pdp']?.productPage;
const c = page?.pageContent;
return {
    langs,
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
};"#
);

/// Cookie banner, never to be mistaken for terms to accept.
macro_rules! cookies {
    () => {
        r#"
const isCookie = e => !!e.closest('[id^="onetrust-"], [id*="cookie" i], [class*="cookie" i]');
const buttons = [...document.querySelectorAll('button')].filter(b => shown(b, 4));
"#
    };
}

/// Returns `asked` while a banner is shown. It only ever refuses, and only when a single button
/// says so unambiguously.
pub(crate) const COOKIES_JS: &str = concat!(
    cookies!(),
    r#"
const asked = buttons.some(isCookie);
const refuse = buttons.filter(b => isCookie(b) && ['Tout refuser', 'Refuser tout', 'Refuser', 'Continuer sans accepter'].includes(text(b)));
if (ARGS.refuse && refuse.length === 1) refuse[0].click();
return { asked, refusable: refuse.length === 1 };"#
);

/// French title of the exact offer, from Epic's public catalogue. The product page sometimes keeps
/// the original title while the order shows the translation. Requested without cookies.
pub(crate) const CATALOG_JS: &str = r#"
const query = 'query offer($n: String!, $i: String!) { Catalog { catalogOffer(namespace: $n, id: $i, locale: "fr") { id namespace title } } }';
let r;
try {
    r = await fetch('/graphql', {
        method: 'POST', credentials: 'omit', headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ query, variables: { n: ARGS.sandbox, i: ARGS.offer } }),
    });
} catch { throw 'network'; }
const found = r.ok ? (await r.json())?.data?.Catalog?.catalogOffer : null;
return { sandbox: found?.namespace ?? null, offer: found?.id ?? null, title: found?.title ?? null };"#;

/// Reading of the order, shared by the read and by the check made again before the click.
///
/// The rule is inverted: every digit and every currency on screen must be explained, or the order
/// is refused. What counts as explained: the amount, alone on its line; and, away from any
/// currency, the exact title of the game, an email address or an account name alone on its line,
/// and the year of a copyright line. Anything else is only counted in `unknown`, by reason: its
/// text never leaves the page.
macro_rules! order {
    () => {
        concat!(
            langs!(),
            cookies!(),
            r#"
const clean = s => s.replace(/\s+/g, ' ').trim();
const digit = /\p{N}/u;
const roots = [document];
for (const root of roots) for (const e of root.querySelectorAll('*')) if (e.shadowRoot) roots.push(e.shadowRoot);
const every = roots.flatMap(r => [...r.querySelectorAll('*')]).filter(e => !e.closest('head, script, style, template, noscript'));
const texts = [document.body, ...roots.slice(1).flatMap(r => [...r.children])].filter(e => !e.matches('script, style, template'));
const page = texts.map(e => e.innerText ?? e.textContent ?? '').join('\n');
const lines = page.split('\n').map(clean).filter(Boolean);
const title = clean(ARGS.title);

const private = /wallet|solde|carte|card|paypal|visa|mastercard|paiement|payment|prélev|débit|récompense|reward|@/i;
const amount = /^(?:[-\u2212]?\d[\d.,\u0020\u00a0\u202f]*(?:--)?\s?(?:\p{Sc}|[A-Z]{3})|(?:\p{Sc}|[A-Z]{3})\s?[-\u2212]?\d[\d.,\u0020\u00a0\u202f]*)$/u;
// In letters, whole words only: "Europe" is not a currency, "12euros" holds one.
const money = /\p{Sc}|(?<!\p{L})(?:euros?|dollars?|centimes?|EUR|USD|GBP|CHF|CAD|AUD|NZD|PLN|SEK|NOK|DKK|CZK|HUF|RON|BGN|TRY|JPY|CNY|KRW|BRL|MXN|kr|zł|kč|ft|lei|лв)(?!\p{L})/iu;
const priced = new RegExp(`\\p{Sc}|\\p{N}\\s*(?:${money.source})|(?:${money.source})\\s*\\p{N}|\\d[.,]\\d`, 'iu');
// *Euro Truck Simulator 2* holds a currency, but no amount.
const isTitle = s => s === title && !priced.test(s);
const wording = /^(?:sous|total|prix|montant|reste|pay|paiement|somme|solde|carte|livraison|abonnement|frais|taxe|tva|remise|achat|facture|commande|mensu|annu|price|amount|due|fee|tax|sub)/i;
const account = /^\p{L}{4,}[\p{L}\p{N}_-]*$/u;
const email = /^[a-z0-9][a-z0-9._+-]*@(?:[a-z0-9-]+\.)+[a-z]{2,}$/i;
const copyright = /^(?:copyright\s*)?©\s*(?:19|20)\d\d(?:\s*[-–]\s*(?:19|20)\d\d)?(?![\p{N}.]|,\p{N})\P{N}*$/iu;
// A line made of several glued elements is not a name: `Sous-total` and `12` read as
// "Sous-total12". Every text of the page is therefore also collected separately, ignoring case:
// the line is read as the style displays it.
const alone = new Set();
for (const root of roots) {
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) alone.add(clean(walk.currentNode.data).toLowerCase());
}
const near = (i, test) => [lines[i - 1], lines[i + 1]].some(l => l !== undefined && test(l));
// The only exception to `TRY`, the Turkish lira: the real page's "TRY AGAIN" button. Written once
// more than there are buttons, the text comes from elsewhere and is a currency again.
const RETRY = 'TRY AGAIN';
const retries = every.filter(e => e.localName === 'button' && text(e) === RETRY && shown(e, 0)).length;
const onlyRetries = page.split(RETRY).length - 1 === retries;
const isRetry = (line, i) => onlyRetries && line.includes(RETRY)
    && [line.replaceAll(RETRY, ' '), lines[i - 1] ?? '', lines[i + 1] ?? ''].every(l => !digit.test(l) && !money.test(l));
const known = (line, i) => {
    if (isRetry(line, i)) return true;
    if (wording.test(lines[i - 1] ?? '')) return false;
    if (isTitle(line)) return true;
    if (money.test(line) || near(i, l => money.test(l) && !isTitle(l))) return false;
    return copyright.test(line) || (alone.has(line.toLowerCase()) && (email.test(line) || (account.test(line) && !wording.test(line))));
};

// Legal notice that binds the user (age, EULA). Its text is returned in full, to be compared word
// for word; its number is only tolerated here because that comparison is required.
const isNotice = line => line.length >= 60 && /\bans\b|\bâge|CLUF|licence|affirm|certif/i.test(line);
const notices = lines.filter(isNotice).map(line =>
    every.some(e => clean(e.innerText ?? '') === line && shown(e, 0)) ? line.slice(0, 2000) : '');

// Reason of a refusal for the log: tag, shape and missing condition, never the text. The word of a
// currency comes from the list above.
const tag = e => !e ? '?' : e.localName.includes('-') ? 'component' : e.localName;
const why = (line, i) => {
    const from = `text <${tag(every.findLast(e => clean(e.innerText ?? '') === line))}>`;
    const coin = money.exec(line);
    if (coin) return `${from} currency ${coin[0].toLowerCase()}`;
    if (!account.test(line) && !email.test(line)) return `${from} number`;
    const lack = wording.test(line) || wording.test(lines[i - 1] ?? '') ? 'label'
        : near(i, l => money.test(l)) ? 'nearby currency' : 'several texts';
    return `${from} name, ${lack}`;
};

const amounts = [];
// Numbers by reason, without content: enough to understand a refusal without reading the page.
const unknown = {};
// `samples` never leaves: only the diagnostic probe uses it, once masked.
const samples = [];
const odd = (why, sample = '') => { unknown[why] = (unknown[why] ?? 0) + 1; samples.push([why, sample]); };
if (/[\p{Cf}\p{Co}\p{Cn}]/u.test(page)) odd('invisible');
lines.forEach((line, i) => {
    if (!digit.test(line) && !money.test(line)) return;
    if (isNotice(line) && !money.test(line)) return;
    const mine = private.test(lines[i - 1] ?? '') && lines[i - 1] !== title && /[1-9]/.test(line);
    if (amount.test(line) && !mine) amounts.push(line.slice(0, 40));
    else if (!known(line, i)) odd(why(line, i), line);
});

const opaque = e => {
    // A closed component cannot be read. An ordinary element displays what is put in it; the host
    // of a component does not. The addition is removed in the same turn, without being displayed.
    if (e.shadowRoot || !shown(e, 0)) return false;
    if (e.localName.includes('-')) return e.matches(':defined');
    if (!/^(?:article|aside|blockquote|div|footer|h[1-6]|header|main|nav|p|section|span)$/.test(e.localName) || clean(e.innerText)) return false;
    if ([...e.children].some(c => c.getClientRects().length)) return false;
    const probe = document.createElement('span');
    probe.textContent = 'x';
    e.append(probe);
    const hosted = probe.getClientRects().length === 0;
    probe.remove();
    return hosted;
};
for (const e of every) {
    const style = getComputedStyle(e);
    if (style.textDecorationLine.includes('line-through') && shown(e, 0) && digit.test(e.textContent)) odd(`struck text <${tag(e)}>`, e.textContent);
    for (const side of ['::before', '::after', '::marker']) {
        const content = getComputedStyle(e, side).content;
        if (/counter|attr\(/.test(content) || digit.test(content.replace(/^url\(.*\)$/, '')) || money.test(content)) odd(`css ${side} <${tag(e)}>`, content);
    }
    if (e.matches('input:not([type=hidden]):not([type=checkbox]):not([type=radio]), textarea, select') && shown(e, 0)
        && (digit.test(e.value ?? '') || digit.test(e.placeholder ?? ''))) odd(`field <${tag(e)}>`, e.value || e.placeholder);
    if (e.localName === 'details' && !e.open && (digit.test(e.textContent) || money.test(e.textContent))) odd(`collapsed <${tag(e)}>`, e.textContent);
    if (e.localName === 'img' && money.test(e.alt) && !isTitle(clean(e.alt))) odd('alt attribute <img>', e.alt);
    if (e.localName === 'canvas' && shown(e, 0)) odd('drawing <canvas>');
    if (opaque(e)) odd(`closed <${tag(e)}>`);
}

const finals = [...document.querySelectorAll('button')].filter(b => text(b) === ARGS.button);
const order = {
    langs,
    offers: location.pathname.endsWith('/purchase') ? new URLSearchParams(location.search).getAll('offers') : [],
    titled: lines.includes(title),
    amounts,
    unknown,
    notices,
    frames: every.filter(e => e.matches('iframe, frame, object, embed') && shown(e, 0) && !/^https:\/\/(?:[a-z0-9-]+\.)*hcaptcha\.com\//.test(e.src ?? '')).length,
    buttons: finals.length,
    enabled: finals.length === 1 && !finals[0].disabled,
    boxes: every.filter(e => e.matches('input[type=checkbox], input[type=radio]')).length,
    cookies: buttons.filter(isCookie).length,
    asks: buttons.filter(b => /accept/i.test(text(b)) && !isCookie(b)).length,
};
"#
        )
    };
}

pub(crate) const ORDER_JS: &str = concat!(order!(), "return order;");

/// Diagnostic probe for `examples/probe-epic.js`: the script above, repeated for eight seconds,
/// with the masked shape of every line. Never clicks.
#[cfg(test)]
pub(crate) fn diagnostic_js() -> String {
    [
        r#"// Generated from `src/epic.rs`, do not edit: RAZZIA_PROBE=1 cargo test -p razzia-stores probe
// Probe of the Epic order page, read-only. No click.
//
// Asynchronous function body, to be run on store.epicgames.com/purchase. Returns every distinct
// state of the page, with its time in milliseconds. Texts are masked: letters as x or X, digits as
// 9 (0 stays 0), email addresses removed. Add the French title of the game if it is missing.
const TITLES = ['Bunnyhop', 'Together After Dark', 'Wondering Heart', 'Messager des morts', 'Pinlody Midnight Gold'];
"#,
        crate::tab::TOOLS,
        r#"const mask = s => String(s ?? '').replace(/\s+/g, ' ').trim().slice(0, 80)
    .replace(/\S+@\S+/g, '@')
    .replace(/\p{L}/gu, c => c !== c.toLowerCase() ? 'X' : 'x')
    .replace(/[1-9]/g, '9')
    .replace(/[^\P{N}0-9]/gu, 'N')
    .replace(/[\p{Cf}\p{Co}\p{Cn}]/gu, c => '<U+' + c.codePointAt(0).toString(16) + '>')
    .replace(/@/g, '<email>');
// Same computation as `proof::fingerprint`.
const fnv = s => new TextEncoder().encode(s).reduce((h, b) => BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n), 0xcbf29ce484222325n).toString(16).padStart(16, '0');
const look = ARGS => {
"#,
        order!(),
        r#"
return {
    order: { ...order, offers: order.offers.length, notices: order.notices.map(n => ({ length: [...n].length, fingerprint: fnv(n), form: mask(n) })) },
    unexplained: samples.map(([rule, sample]) => {
        const i = lines.indexOf(sample);
        const e = every.findLast(e => clean(e.innerText ?? '') === sample);
        return {
            rule, form: mask(sample), before: mask(lines[i - 1]), after: i < 0 ? '' : mask(lines[i + 1]),
            copies: lines.filter(l => l === sample).length,
            children: e?.childNodes.length ?? null, parent: e ? tag(e.parentElement) : null,
            same_as_text: e ? clean(e.textContent) === sample : null, alone: alone.has(sample.toLowerCase()),
        };
    }),
    lines: lines.map(mask),
};
};
const states = [];
const start = performance.now();
while (performance.now() - start < 8000) {
    const title = TITLES.find(t => document.body.innerText.split('\n').some(l => l.trim() === t)) ?? '';
    let state;
    try { state = { title: TITLES.indexOf(title), ...look({ title, button: 'Ajouter à la bibliothèque' }) }; }
    catch (e) { state = { error: e.name }; }
    if (JSON.stringify(state) !== JSON.stringify(states.at(-1)?.state)) states.push({ ms: Math.round(performance.now() - start), state });
    await new Promise(r => setTimeout(r, 400));
}
return { width: innerWidth, height: innerHeight, language: document.documentElement.lang, visibility: document.visibilityState, since: Math.round(start), states };
"#,
    ]
    .concat()
}

pub(crate) const CLICK_JS: &str = concat!(
    order!(),
    r#"
if (!same(order, ARGS.order) || !order.enabled) return false;
finals[0].click();
return true;"#
);

/// Page texts, present in its scripts even before the click.
pub(crate) const WAIVER_JS: &str = r#"
const found = {};
for (const script of document.scripts) {
    if (script.src || !script.textContent.includes('eu.waiver.')) continue;
    const source = script.textContent.replace(/\\u([0-9a-f]{4})/gi, (_, hex) => String.fromCharCode(parseInt(hex, 16)));
    for (const [, key, raw] of source.matchAll(/"eu\.waiver\.(title|content)":"((?:[^"\\]|\\.)*)"/g))
        found[key] = JSON.parse('"' + raw + '"');
}
return { title: found.title ?? null, content: found.content ?? null };"#;

/// Dialog shown after the click: the smallest visible area holding both an accept button and a
/// heading. The cookie banner is not one.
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
    titles: box?.querySelectorAll('h1, h2, h3, [role=heading]').length ?? 0,
};
"#
        )
    };
}

pub(crate) const DIALOG_JS: &str = concat!(
    dialog!(),
    r#"
const windows = [...document.querySelectorAll('dialog[open], [role=dialog], [role=alertdialog], [aria-modal=true]')].filter(e => shown(e, 4) && !isCookie(e)).length;
return { dialog, windows };"#
);

pub(crate) const ACCEPT_JS: &str = concat!(
    dialog!(),
    r#"
if (!dialog || !same(dialog, ARGS.dialog) || accepts.length !== 1 || accepts[0].disabled) return false;
accepts[0].click();
return true;"#
);

/// Number of completion messages on screen, each alone on its line. A word found inside a sentence
/// does not count, nor does a message already there before the click: comparing is up to the
/// caller.
pub(crate) const DONE_JS: &str = r#"
const ends = ['Merci', 'Merci !', 'Merci pour votre commande', 'Merci pour votre commande !', 'Merci pour votre achat', 'Merci pour votre achat !', 'Ajouté à votre bibliothèque'];
return document.body.innerText.split('\n').filter(l => ends.includes(l.replace(/\s+/g, ' ').trim())).length;"#;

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
    langs: Vec<String>,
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

/// A sales period. The page announces the current one and the next ones.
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

#[derive(Deserialize)]
struct Listed {
    sandbox: Option<String>,
    offer: Option<String>,
    title: Option<String>,
}

impl Listed {
    /// Only if the answer is about the requested offer.
    fn title_of(&self, sandbox: &str, offer: &str) -> Option<String> {
        let same = self.sandbox.as_deref() == Some(sandbox) && self.offer.as_deref() == Some(offer);
        let title = self.title.as_deref().filter(|_| same)?;
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        (!title.is_empty()).then_some(title)
    }
}

/// What the product page establishes about a game given away.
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

/// "13,49 €" in cents. `None` at the slightest doubt.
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
    /// The page has finished filling in.
    fn complete(&self) -> bool {
        self.missing || (self.title.is_some() && self.buttons.len() == 1)
    }

    fn owned(&self) -> Result<bool, StoreError> {
        match self.buttons.as_slice() {
            [label] if label == OWNED => Ok(true),
            [label] if NOT_OWNED.contains(&label.as_str()) => Ok(false),
            _ => Err(StoreError::StoreChanged {
                what: "product button in French",
            }),
        }
    }

    /// Kept forever by whoever takes it now, and paid for the rest of the time.
    fn gift(&self, now: DateTime<Utc>) -> Result<Gift, FailureReason> {
        let (kept, changed) = (FailureReason::NotFreeToKeep, FailureReason::StoreChanged);
        if self.missing {
            return Err(FailureReason::Unavailable);
        }
        // An edition contains the game; a DLC or a bundle may not.
        if !matches!(self.offer_type.as_deref(), Some("BASE_GAME" | "EDITION")) {
            return Err(kept);
        }
        let started = |p: &&Period| p.since.is_some_and(|since| since <= now);
        // Local clock running late: the first period is the current one.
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
        // Without a struck-out price, the game is permanently free.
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
    /// Checked again at click time, like the whole reading.
    langs: Vec<String>,
    offers: Vec<String>,
    titled: bool,
    /// Amounts alone on their line.
    amounts: Vec<String>,
    /// What nothing explains, counted by reason. Never read.
    unknown: BTreeMap<String, u32>,
    /// Legal notices on screen, full text. Never logged.
    notices: Vec<String>,
    /// Frames on screen, whose content cannot be read. The known captcha is not one of them.
    frames: u32,
    buttons: u32,
    enabled: bool,
    boxes: u32,
    /// Buttons of a cookie banner still on screen.
    cookies: u32,
    /// "Accept" buttons already on screen before the click, cookies aside.
    asks: u32,
}

impl Order {
    /// Conditions of an order that never got ready, for the log: first the one that is missing,
    /// then numbers. Never any page text.
    fn facts(&self) -> String {
        let cause = match (self.buttons, self.enabled, self.amounts.len()) {
            (0, ..) => "button missing",
            (1, false, _) => "button disabled",
            (1, true, 0) => "amount missing",
            (1, true, _) => "never settled",
            _ => "several buttons",
        };
        format!(
            "{cause}, title {}, {} final buttons, {} amounts, {} unexplained, {} boxes, {} to accept, \
             {} notices, {} unreadable frames, offer {}",
            if self.titled {
                "matched"
            } else {
                "not matched"
            },
            self.buttons,
            self.amounts.len(),
            self.unknown.values().sum::<u32>(),
            self.boxes,
            self.asks,
            self.notices.len(),
            self.frames,
            if self.offers.len() == 1 {
                "named"
            } else {
                "not named"
            },
        )
    }

    /// Raw text to submit to the guard: the only amount of a page where everything is explained. A
    /// non-zero amount is always returned, so that the refusal says why.
    pub fn total(&self) -> Option<String> {
        if let Some(due) = self.amounts.iter().find(|a| !is_exactly_zero(a)) {
            return Some(due.clone());
        }
        match self.amounts.as_slice() {
            [only] if self.unknown.is_empty() && self.frames == 0 => Some(only.clone()),
            amounts => {
                tracing::warn!(
                    amounts = amounts.len(),
                    frames = self.frames,
                    "Epic order refused, unexplained: {:?}",
                    self.unknown
                );
                None
            }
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

/// Strips the markup and the "En savoir plus" link, which are not part of the accepted text.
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
    titles: u32,
}

#[derive(Deserialize)]
struct DialogReply {
    dialog: Option<Dialog>,
    /// Dialogs on screen, even without an accept button.
    windows: u32,
}

impl Dialog {
    /// Description for the log: numbers, never any page text.
    fn shape(&self) -> String {
        format!(
            "{} buttons including {} to accept, {} boxes, {} headings, {} lines, waiver {}",
            self.buttons.len(),
            self.accepts,
            self.boxes,
            self.titles,
            self.text.lines().filter(|l| !l.trim().is_empty()).count(),
            if self.is_waiver() {
                "recognised"
            } else {
                "not recognised"
            }
        )
    }

    /// The dialog holds the waiver and nothing else: a heading, the text, two buttons.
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

/// Requests the page in French, without touching the account or the browser.
fn in_french(mut page: Url) -> Url {
    page.query_pairs_mut().append_pair("lang", "fr");
    page
}

fn url(raw: &'static str) -> Url {
    Url::parse(raw).expect("constant address")
}

/// Address of Epic's page that lists the known accounts and waits for a click on one of them. Its
/// structure is in [`ACCOUNTS_JS`]: everything must match exactly, or nothing is clicked.
#[derive(Debug)]
pub(crate) struct AccountPage {
    pub host: &'static str,
    pub path: &'static str,
}

/// Observed on 2026-12-30 with the user present, with a session that was still valid. The user
/// allowed razzia to click there. The page of an expired session was only described by the user: if
/// it differs, it is not recognised, nothing is clicked and the user is asked to log in.
const ACCOUNT_PAGE: AccountPage = AccountPage {
    host: "www.epicgames.com",
    path: "/id/login/switch-account",
};

/// At most one account click in this time, whatever the outcome: more than a whole check, so never
/// two in the same one.
const ACCOUNT_PAUSE: Duration = Duration::from_secs(60 * 60);

const ACCOUNT_WAIT: Duration = Duration::from_secs(if cfg!(test) { 6 } else { 20 });
const ACCOUNT_POLL: Duration = Duration::from_millis(1500);

/// Reading of the account page. Only numbers and booleans leave it.
///
/// The heading is counted, never compared: its text was not recorded and follows the language,
/// whereas the address and this structure do not. Accounts are counted in two independent ways, by
/// row and by address shown, so that another kind of row is not missed.
macro_rules! accounts {
    () => {
        r#"
const visible = [...document.querySelectorAll('*')].filter(e => shown(e, 4));
const rows = [...document.querySelectorAll('[id^="account-"]')];
const row = rows[0];
const isRow = e => e.matches('ul > div[role=button]') && /^account-[0-9a-zA-Z]{32}$/.test(e.id)
    && shown(e, 4) && e.getAttribute('aria-disabled') !== 'true'
    && e.querySelectorAll('img, svg').length === 1 && /\S@\S/.test(text(e))
    && !e.querySelector('a, button, input, select, textarea, [role=button], [role=link], [tabindex]');
// Every text of the page, hidden or not, but not its scripts.
const written = [];
const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
while (walk.nextNode()) if (!walk.currentNode.parentElement?.closest('script, style, template, noscript')) written.push(walk.currentNode);
const headings = visible.filter(e => e.matches('h1, h2, h3, h4, h5, h6, [role=heading]'));
const controls = visible.filter(e => e.matches('a, button, input, select, textarea, [role=button], [role=link], [role=option], [role=menuitem], [role=checkbox], [contenteditable=true]') && e !== row);
const count = test => controls.filter(e => e.matches(test)).length;
const page = {
    here: window.top === window && location.pathname === ARGS.path,
    headings: headings.length,
    titled: headings.length === 1 && headings[0].localName === 'h1' && text(headings[0]) !== '',
    rows: rows.length,
    addresses: written.reduce((n, t) => n + t.data.split('@').length - 1, 0),
    ready: rows.length === 1 && isRow(row),
    fields: document.querySelectorAll('input, select, textarea').length,
    // The three other controls of the page. None is ever clicked.
    different: count('button[type=button][id$="-different-account"]'),
    manage: count('button[type=button][id$="-accounts"]'),
    links: count('p > a'),
    controls: controls.length,
    frames: visible.filter(e => e.matches('iframe, frame, object, embed')).length,
    components: [...document.querySelectorAll('*')].filter(e => e.shadowRoot).length,
};
"#
    };
}

pub(crate) const ACCOUNTS_JS: &str = concat!(accounts!(), "return page;");

pub(crate) const CHOOSE_JS: &str = concat!(
    accounts!(),
    r#"
if (!same(page, ARGS.page) || !page.ready) return false;
row.click();
return true;"#
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Accounts {
    here: bool,
    headings: u32,
    titled: bool,
    rows: u32,
    addresses: u32,
    ready: bool,
    fields: u32,
    different: u32,
    manage: u32,
    links: u32,
    controls: u32,
    frames: u32,
    components: u32,
}

impl Accounts {
    /// Exactly the page observed, with exactly one account.
    fn single(&self) -> bool {
        self.here
            && self.titled
            && self.ready
            && (self.rows, self.addresses) == (1, 1)
            && (self.different, self.manage, self.links, self.controls) == (1, 1, 1, 3)
            && (self.fields, self.frames, self.components) == (0, 0, 0)
    }
}

/// An order checked from end to end, which only lacks the permission of the guard.
struct Ready {
    order: Order,
    args: Value,
    before: u32,
}

enum Prepared {
    Stopped(ClaimOutcome),
    Ready(Box<Ready>),
}

/// The site is a parameter so that tests can run the whole path on local pages.
pub(crate) struct Epic {
    pub site: &'static Site,
    /// The only legal notice under which clicking is allowed.
    pub is_notice: fn(&str) -> bool,
    /// `None`: razzia never clicks on an account. For the tests and the trials.
    pub accounts: Option<&'static AccountPage>,
    pub login: &'static str,
    /// Last account click, successful or not.
    pub chosen: Mutex<Option<Instant>>,
}

impl Epic {
    pub fn new() -> Self {
        Self {
            site: &SITE,
            is_notice: is_epic_order_notice,
            accounts: Some(&ACCOUNT_PAGE),
            login: LOGIN,
            chosen: Mutex::default(),
        }
    }

    /// Page to observe: the login, or the order of a reference.
    #[cfg(any(feature = "observe", test))]
    pub fn observed(&self, claim_ref: Option<&str>) -> Result<Url, StoreError> {
        let Some(claim_ref) = claim_ref else {
            return Ok(url(self.login));
        };
        match claim_ref.split_once('-') {
            Some((sandbox, id)) if is_id(sandbox) && is_id(id) => Ok(self.order_url(claim_ref)),
            _ => Err(StoreError::Internal("invalid Epic reference")),
        }
    }

    /// The click has been used.
    #[cfg(any(feature = "observe", test))]
    pub fn has_chosen(&self) -> bool {
        let chosen = self.chosen.lock().unwrap_or_else(|e| e.into_inner());
        chosen.is_some()
    }

    /// Uses up the only click allowed for a while.
    fn may_choose(&self) -> bool {
        let mut chosen = self.chosen.lock().unwrap_or_else(|e| e.into_inner());
        let free = chosen.is_none_or(|at| at.elapsed() >= ACCOUNT_PAUSE);
        if free {
            *chosen = Some(Instant::now());
        }
        free
    }

    /// Confirms the only account Epic lists, with one click, then waits for the store. True once
    /// the window is back on the store, which every caller must then read again from the start.
    ///
    /// A password, a code, a captcha or any other page stops there: the user takes over. The user
    /// allowed this single click on 2026-12-30.
    pub async fn choose_account(&self, tab: &Tab) -> Result<bool, StoreError> {
        let Some(known) = self.accounts else {
            return Ok(false);
        };
        let mut args = json!({ "path": known.path });
        let mut last: Option<Accounts> = None;
        let start = Instant::now();
        // The same page, read twice, before anything is clicked.
        let page = loop {
            match tab.whereabouts().await? {
                Kind::AccountChoice => {}
                // The visit alone was enough.
                kind if self.site.is_store(kind) => return Ok(true),
                // The login page leads to the account page a moment later, or stays a login form.
                _ => last = None,
            }
            let now = tab.glance_at(known.host, &args, ACCOUNTS_JS).await?;
            match now {
                Some(now) if Accounts::single(&now) && last.as_ref() == Some(&now) => break now,
                now => last = now,
            }
            if start.elapsed() >= ACCOUNT_WAIT {
                tracing::warn!("Epic account page not recognised, nothing clicked: {last:?}");
                return Ok(false);
            }
            sleep(ACCOUNT_POLL).await;
        };
        if !self.may_choose() {
            tracing::warn!("Epic asks for the account again, no second click");
            return Ok(false);
        }
        args["page"] = json!(page);
        let done = tab.act_at(known.host, &args, CHOOSE_JS).await?;
        tracing::info!("Epic account confirmed with one click: {done:?}");
        if done == Gesture::Refused {
            return Ok(false);
        }
        let start = Instant::now();
        let mut login: Option<Instant> = None;
        while start.elapsed() < ACCOUNT_WAIT {
            sleep(ACCOUNT_POLL).await;
            match tab.whereabouts().await? {
                kind if self.site.is_store(kind) => return Ok(true),
                Kind::Login => {
                    if login.get_or_insert_with(Instant::now).elapsed() >= LASTING {
                        break;
                    }
                }
                _ => login = None,
            }
        }
        tracing::warn!("Epic did not come back to the store after the account click");
        Ok(false)
    }

    fn page(&self, path: &str) -> Url {
        let mut page = url("https://store.epicgames.com/");
        page.set_host(Some(self.site.host)).expect("constant host");
        page.set_path(path);
        page
    }

    /// `prefix` is `/fr` to read the page, empty to show it to the user.
    fn product_url(&self, prefix: &str, offer: &Offer) -> Result<Url, StoreError> {
        if is_slug(&offer.product_ref) {
            Ok(self.page(&format!("{prefix}/p/{}", offer.product_ref)))
        } else {
            Err(StoreError::Internal("invalid Epic reference"))
        }
    }

    fn order_url(&self, claim_ref: &str) -> Url {
        let mut page = self.page("/purchase");
        page.query_pairs_mut()
            .append_pair("offers", &format!("1-{claim_ref}"));
        page
    }

    /// The page must be the requested game's: a button only counts for its own game.
    async fn product(&self, tab: &Tab, offer: &Offer) -> Result<Product, StoreError> {
        let again = in_french(self.product_url("", offer)?);
        if tab.require_language(&PRODUCT_LANGUAGE, again).await? {
            // New page: its buttons only count once the session has been read again.
            require_session(self, tab).await?;
        }
        let product: Product = tab
            .read_steady(
                "Epic product page",
                Value::Null,
                PRODUCT_JS,
                Product::complete,
            )
            .await?;
        PRODUCT_LANGUAGE.require(&product.langs)?;
        if product.slug == offer.product_ref {
            Ok(product)
        } else {
            Err(StoreError::StoreChanged {
                what: "page of another game",
            })
        }
    }

    /// Title the order will show. To be requested from the product page. Without a usable answer,
    /// the product page's title is still required: nothing is relaxed.
    async fn title(&self, tab: &Tab, gift: &Gift) -> Result<String, StoreError> {
        let Some((sandbox, offer)) = gift.claim_ref.split_once('-') else {
            return Ok(gift.title.clone());
        };
        let args = json!({ "sandbox": sandbox, "offer": offer });
        let listed = tab
            .fetch::<Listed>("Epic catalogue", args, CATALOG_JS)
            .await;
        let title = match listed {
            Err(e @ StoreError::Action(_)) => return Err(e),
            Err(_) => None,
            Ok(listed) => listed.title_of(sandbox, offer),
        };
        if title.is_none() {
            tracing::warn!("French Epic title not found, product page title kept");
        }
        Ok(title.unwrap_or_else(|| gift.title.clone()))
    }

    /// Reading of a settled page, with no cookie banner. The banner may show up late: in that case,
    /// a second and last attempt.
    pub async fn order(&self, tab: &Tab, args: &Value) -> Result<Order, StoreError> {
        for _ in 0..2 {
            self.clear_cookies(tab).await?;
            let order: Order = tab
                .settle(
                    "order button",
                    args.clone(),
                    ORDER_JS,
                    |o: &Order| o.cookies != 0 || (o.enabled && !o.amounts.is_empty()),
                    Order::facts,
                )
                .await?;
            if order.cookies == 0 {
                return Ok(order);
            }
        }
        Err(StoreError::StoreChanged {
            what: "cookie banner",
        })
    }

    /// Dismisses the cookie banner by refusing, never by accepting.
    pub async fn clear_cookies(&self, tab: &Tab) -> Result<(), StoreError> {
        let what = "cookie banner";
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

    /// After the click: accept the waiver if it is the waiver, and nothing else. `before` counts
    /// the completion messages already on screen before the click. Without a new, exact message,
    /// wait for the waiver until the end.
    async fn finish(&self, tab: &Tab, clicked: &Clicked, before: u32) -> Result<(), StoreError> {
        let start = Instant::now();
        let mut windows = 0;
        // Last acceptance dialog seen, still on screen and not accepted.
        let mut waiting: Option<Dialog> = None;
        loop {
            let known = waiting.as_ref().is_some_and(Dialog::is_waiver);
            let wait = if known { WAIVER_LIMIT } else { WAIVER_WAIT };
            if start.elapsed() >= wait {
                break;
            }
            sleep(WAIVER_POLL).await;
            let Some(reply) = tab.after::<DialogReply>(clicked, DIALOG_JS).await? else {
                continue;
            };
            windows = windows.max(reply.windows);
            let Some(dialog) = reply.dialog else {
                waiting = None;
                if finished(tab, clicked, before).await? {
                    tab.set_end(End::Message);
                    tracing::info!("Epic order finished without a waiver");
                    return Ok(());
                }
                continue;
            };
            // A slow page draws its dialog piece by piece: it is only judged foreign once the wait
            // is over, and only accepted when complete and unchanged.
            let known = dialog.is_waiver() && waiting.as_ref() == Some(&dialog);
            if !known {
                waiting = Some(dialog);
                continue;
            }
            let shape = dialog.shape();
            let args = json!({ "dialog": dialog });
            match tab.accept(clicked, args, ACCEPT_JS).await? {
                Gesture::Refused => continue,
                Gesture::Done => tracing::info!("Epic waiver accepted: {shape}"),
                Gesture::Unanswered => {
                    tracing::warn!(
                        "Epic waiver without an answer, ownership to be read again: {shape}"
                    );
                }
            }
            return self.wait_for_end(tab, clicked, before).await;
        }
        if let Some(dialog) = waiting {
            tracing::warn!("Epic dialog not accepted: {}", dialog.shape());
            return Err(StoreError::Action(ActionReason::AcceptTerms));
        }
        tracing::warn!("no Epic waiver after the click, {windows} other dialogs");
        Ok(())
    }

    /// After the acceptance: leaves as soon as the order is known to be over, or needs the user.
    /// Only reads. Without a sign, ownership concludes.
    async fn wait_for_end(
        &self,
        tab: &Tab,
        clicked: &Clicked,
        before: u32,
    ) -> Result<(), StoreError> {
        let start = Instant::now();
        let mut odd: Option<(Kind, Instant)> = None;
        while start.elapsed() < AFTER_ACCEPT {
            sleep(WAIVER_POLL).await;
            if finished(tab, clicked, before).await? {
                tab.set_end(End::Message);
                return Ok(());
            }
            let kind = tab.whereabouts().await?;
            let error = match kind {
                Kind::Home | Kind::Product => {
                    tab.set_end(End::Store);
                    return Ok(());
                }
                Kind::Login | Kind::AccountChoice => {
                    StoreError::Action(ActionReason::SessionExpired)
                }
                Kind::Error => StoreError::StoreChanged {
                    what: "error page after the order",
                },
                _ => {
                    odd = None;
                    continue;
                }
            };
            match odd {
                Some((seen, since)) if seen == kind => {
                    if since.elapsed() >= LASTING {
                        return Err(error);
                    }
                }
                _ => odd = Some((kind, Instant::now())),
            }
        }
        tracing::warn!(
            "no sign of the end of the Epic order after {} s, ownership will tell",
            AFTER_ACCEPT.as_secs()
        );
        Ok(())
    }
}

async fn finished(tab: &Tab, clicked: &Clicked, before: u32) -> Result<bool, StoreError> {
    let now = tab.after::<u32>(clicked, DONE_JS).await?;
    Ok(now.is_some_and(|now| now > before))
}

#[async_trait]
impl Connector for Epic {
    fn site(&self) -> &'static Site {
        self.site
    }

    fn login_url(&self) -> Url {
        url(self.login)
    }

    fn home_url(&self) -> Url {
        self.page("/fr/")
    }

    fn owns_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        self.product_url("/fr", offer)
    }

    fn inspect_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        self.product_url("/fr", offer)
    }

    fn claim_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        self.product_url("/fr", offer)
    }

    fn user_url(
        &self,
        offer: Option<&Offer>,
        reason: Option<ActionReason>,
    ) -> Result<Url, StoreError> {
        match (offer, reason) {
            (_, Some(ActionReason::SessionExpired)) => Ok(url(self.login)),
            (Some(offer), _) => self.product_url("", offer),
            (None, _) => Ok(self.page("/")),
        }
    }

    async fn session(&self, tab: &Tab) -> Result<SessionStatus, StoreError> {
        let what = "Epic session";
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
        // A page withdrawn from sale says nothing about ownership.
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
                    what: "product page offer",
                });
            }
            Err(reason) => return Ok(Confirmation::Rejected(reason)),
        };
        if product.owned()? {
            return Ok(Confirmation::AlreadyOwned);
        }
        Ok(Confirmation::Confirmed(Box::new(Offer {
            title: self.title(tab, &gift).await?,
            claim_ref: Some(gift.claim_ref),
            cover_url: gift.cover.or_else(|| offer.cover_url.clone()),
            original_price: Some(gift.original),
            ends_at: Some(gift.end),
            ..offer.clone()
        })))
    }

    async fn renew(&self, tab: &Tab) -> Result<bool, StoreError> {
        if self.accounts.is_none() {
            return Ok(false);
        }
        tracing::info!("Epic session closed, looking for the account page");
        tab.goto(url(self.login)).await?;
        self.choose_account(tab).await
    }

    async fn claim(
        &self,
        tab: &Tab,
        offer: &Offer,
        guard: &dyn ClaimGuard,
    ) -> Result<ClaimOutcome, StoreError> {
        let mut prepared = self.prepare(tab, offer).await;
        // The session ended since the start of the check, or Epic asks for the account before the
        // order. Nothing was submitted to the guard yet, and everything starts again from the
        // product page.
        let expired = matches!(
            prepared,
            Err(StoreError::Action(ActionReason::SessionExpired))
        );
        if expired && self.accounts.is_some() {
            let back = if self.site.is_store(tab.whereabouts().await?) {
                self.renew(tab).await?
            } else {
                self.choose_account(tab).await?
            };
            if back {
                tab.goto(self.claim_url(offer)?).await?;
                prepared = self.prepare(tab, offer).await;
            }
        }
        let ready = match prepared? {
            Prepared::Stopped(outcome) => return Ok(outcome),
            Prepared::Ready(ready) => *ready,
        };
        let proof = FreeProof::Total {
            raw: ready.order.total(),
        };
        let permit = match guard.authorize_final_click(&proof).await {
            Ok(permit) => permit,
            Err(refusal) => return Ok(ClaimOutcome::Stopped(refusal)),
        };
        let mut args = ready.args;
        args["order"] = json!(ready.order);
        let clicked = tab.final_click(args, CLICK_JS, permit).await?;
        self.finish(tab, &clicked, ready.before).await?;
        Ok(ClaimOutcome::Clicked)
    }
}

impl Epic {
    /// Every check of a claim, up to the guard. Clicks on nothing but the refusal of cookies.
    async fn prepare(&self, tab: &Tab, offer: &Offer) -> Result<Prepared, StoreError> {
        let refuse = |reason| {
            Ok(Prepared::Stopped(ClaimOutcome::Stopped(Refusal::NotFree(
                reason,
            ))))
        };
        require_session(self, tab).await?;
        let product = self.product(tab, offer).await?;
        if !product.missing && product.owned()? {
            return Ok(Prepared::Stopped(ClaimOutcome::AlreadyOwned));
        }
        let gift = match product.gift(Utc::now()) {
            Ok(gift) => gift,
            Err(reason) => return refuse(reason),
        };
        if offer.claim_ref.as_ref() != Some(&gift.claim_ref) {
            return refuse(FailureReason::ProofMismatch);
        }

        let title = self.title(tab, &gift).await?;
        let page = self.order_url(&gift.claim_ref);
        tab.goto(page.clone()).await?;
        // Before the cookie banner, whose texts also depend on the language.
        tab.require_language(&ORDER_LANGUAGE, in_french(page))
            .await?;
        let args = json!({ "title": title, "button": FINAL_BUTTON });
        let order = self.order(tab, &args).await?;
        ORDER_LANGUAGE.require(&order.langs)?;
        let same_offer = order.offers == [format!("1-{}", gift.claim_ref)];
        if !same_offer || !order.titled {
            tracing::warn!(
                offer = same_offer,
                title = order.titled,
                "Epic order for another game"
            );
            return refuse(FailureReason::ProofMismatch);
        }
        // A checkbox is a consent nobody has given.
        let terms = StoreError::Action(ActionReason::AcceptTerms);
        if order.boxes != 0 || order.asks != 0 {
            tracing::warn!(
                boxes = order.boxes,
                buttons = order.asks,
                "Epic order with a text to accept"
            );
            return Err(terms);
        }
        // Clicking means accepting this notice. `CLICK_JS` checks it again with the whole reading.
        match order.notices.as_slice() {
            [] => {
                return Err(StoreError::StoreChanged {
                    what: "legal notice of the order",
                });
            }
            [notice] if (self.is_notice)(notice) => {}
            other => {
                tracing::warn!(
                    notices = other.len(),
                    characters = other.iter().map(|n| n.chars().count()).sum::<usize>(),
                    "Epic legal notice not recognised"
                );
                return Err(terms);
            }
        }
        let waiver: Waiver = tab
            .read("waiver text", Value::Null, WAIVER_JS, |_| true)
            .await?;
        if !waiver.recognised() {
            tracing::warn!(
                title = waiver.title.is_some(),
                text = waiver.content.is_some(),
                "Epic waiver not recognised before the click"
            );
            return Err(terms);
        }

        let before: u32 = tab
            .read("order page", Value::Null, DONE_JS, |_| true)
            .await?;

        Ok(Prepared::Ready(Box::new(Ready {
            order,
            args,
            before,
        })))
    }
}

/// For the tests that read the dialog in a real document.
#[cfg(test)]
fn dialog_of(reply: &Value) -> Option<Dialog> {
    serde_json::from_value::<DialogReply>(reply.clone())
        .ok()?
        .dialog
}

#[cfg(test)]
pub(crate) fn is_waiver(reply: &Value) -> bool {
    dialog_of(reply).is_some_and(|d| d.is_waiver())
}

#[cfg(test)]
pub(crate) fn shape(reply: &Value) -> Option<String> {
    Some(dialog_of(reply)?.shape())
}
