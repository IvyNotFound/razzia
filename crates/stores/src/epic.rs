//! Epic : page produit, puis page de commande, en français.
//!
//! La page produit dit si le jeu est offert (et non gratuit en permanence) et si le compte le
//! possède. La page de commande donne le total et le texte de renonciation au droit de
//! rétractation, vérifié avant le clic, puis de nouveau dans la fenêtre affichée ensuite.
//!
//! La commande suit la langue du navigateur, pas celle de la page produit. Les deux sont donc
//! vérifiées, et redemandées en français une fois au plus par le paramètre `lang` du site.

use crate::{
    shop::{Connector, require_session},
    tab::{Clicked, Gesture, Language, Site, Tab},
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
use std::{collections::BTreeMap, time::Duration};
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

/// Sans langue, comme toute page montrée à l'utilisateur : Epic suit celle du navigateur.
const LOGIN: &str =
    "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fstore.epicgames.com%2F";

const OWNED: &str = "Dans la bibliothèque";
/// Libellés d'un produit que le compte ne possède pas.
const NOT_OWNED: [&str; 3] = ["Obtenir", "Acheter maintenant", "Précommander"];
const FINAL_BUTTON: &str = "Ajouter à la bibliothèque";
const CANCEL: &str = "Annuler";
const LEARN_MORE: &str = "En savoir plus";
/// La renonciation s'affiche juste après le clic.
const WAIVER_WAIT: Duration = Duration::from_secs(12);
/// Fin de l'attente quand la renonciation est affichée et reconnue. Sur une machine chargée, chaque
/// lecture prend plusieurs secondes : s'arrêter à [`WAIVER_WAIT`] ferait échouer l'ajout alors qu'il ne
/// manque qu'un geste.
const WAIVER_LIMIT: Duration = Duration::from_secs(60);
/// Temps laissé à l'acceptation pour partir.
const AFTER_ACCEPT: Duration = Duration::from_secs(8);
const WAIVER_POLL: Duration = Duration::from_millis(400);

/// Langues annoncées : le document, les données de la page produit et celles de la commande. Cette
/// dernière n'a pas toujours d'attribut `lang`.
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
    what: "langue de la page produit Epic, français attendu",
};
const ORDER_LANGUAGE: Language = Language {
    codes: &["fr"],
    js: LANG_JS,
    what: "langue de la commande Epic, français attendu",
};

/// Deux indices indépendants : s'ils se contredisent, la page est en train de changer.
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

/// Bandeau de cookies, à ne jamais confondre avec un texte à accepter.
macro_rules! cookies {
    () => {
        r#"
const isCookie = e => !!e.closest('[id^="onetrust-"], [id*="cookie" i], [class*="cookie" i]');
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

/// Titre français de l'offre exacte, dans le catalogue public d'Epic. La page produit garde parfois
/// le titre d'origine alors que la commande affiche la traduction. Demandé sans cookie.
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

/// Relevé de la commande, partagé par la lecture et par la revérification avant le clic.
///
/// La règle est inversée : tout chiffre et toute devise affichés doivent être expliqués, sinon la
/// commande est refusée. Sont expliqués le montant, seul sur sa ligne, et, loin de toute devise :
/// le titre exact du jeu, une adresse e-mail ou un nom de compte seuls sur leur ligne, l'année
/// d'une ligne de copyright. Le reste est seulement compté dans `unknown`, par motif : son texte
/// ne sort pas de la page.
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
// En lettres, un mot entier seulement : « Europe » n'est pas une devise, « 12euros » en est une.
const money = /\p{Sc}|(?<!\p{L})(?:euros?|dollars?|centimes?|EUR|USD|GBP|CHF|CAD|AUD|NZD|PLN|SEK|NOK|DKK|CZK|HUF|RON|BGN|TRY|JPY|CNY|KRW|BRL|MXN|kr|zł|kč|ft|lei|лв)(?!\p{L})/iu;
const priced = new RegExp(`\\p{Sc}|\\p{N}\\s*(?:${money.source})|(?:${money.source})\\s*\\p{N}|\\d[.,]\\d`, 'iu');
// *Euro Truck Simulator 2* contient une devise, mais aucun montant.
const isTitle = s => s === title && !priced.test(s);
const wording = /^(?:sous|total|prix|montant|reste|pay|paiement|somme|solde|carte|livraison|abonnement|frais|taxe|tva|remise|achat|facture|commande|mensu|annu|price|amount|due|fee|tax|sub)/i;
const account = /^\p{L}{4,}[\p{L}\p{N}_-]*$/u;
const email = /^[a-z0-9][a-z0-9._+-]*@(?:[a-z0-9-]+\.)+[a-z]{2,}$/i;
const copyright = /^(?:copyright\s*)?©\s*(?:19|20)\d\d(?:\s*[-–]\s*(?:19|20)\d\d)?(?![\p{N}.]|,\p{N})\P{N}*$/iu;
// Une ligne faite de plusieurs éléments collés n'est pas un nom : `Sous-total` et `12` se
// lisent « Sous-total12 ». Chaque texte de la page est donc aussi relevé séparément, sans tenir
// compte de la casse : la ligne est lue telle que le style l'affiche.
const alone = new Set();
for (const root of roots) {
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) alone.add(clean(walk.currentNode.data).toLowerCase());
}
const near = (i, test) => [lines[i - 1], lines[i + 1]].some(l => l !== undefined && test(l));
// Seule exception à `TRY`, la livre turque : le bouton « TRY AGAIN » de la vraie page. Écrit une
// fois de plus que de boutons, le texte vient d'ailleurs et redevient une devise.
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

// Mention légale qui engage l'utilisateur (âge, CLUF). Son texte est rendu entier, pour être
// comparé mot pour mot ; son nombre n'est toléré ici que parce que cette comparaison est exigée.
const isNotice = line => line.length >= 60 && /\bans\b|\bâge|CLUF|licence|affirm|certif/i.test(line);
const notices = lines.filter(isNotice).map(line =>
    every.some(e => clean(e.innerText ?? '') === line && shown(e, 0)) ? line.slice(0, 2000) : '');

// Raison d'un refus pour le journal : balise, forme et condition manquante, jamais le texte. Le mot
// d'une devise vient de la liste ci-dessus.
const tag = e => !e ? '?' : e.localName.includes('-') ? 'composant' : e.localName;
const why = (line, i) => {
    const from = `texte <${tag(every.findLast(e => clean(e.innerText ?? '') === line))}>`;
    const coin = money.exec(line);
    if (coin) return `${from} devise ${coin[0].toLowerCase()}`;
    if (!account.test(line) && !email.test(line)) return `${from} nombre`;
    const lack = wording.test(line) || wording.test(lines[i - 1] ?? '') ? 'libellé'
        : near(i, l => money.test(l)) ? 'devise voisine' : 'plusieurs textes';
    return `${from} nom, ${lack}`;
};

const amounts = [];
// Des nombres par motif, sans contenu : de quoi comprendre un refus sans lire la page.
const unknown = {};
// `samples` ne sort pas : seul le relevé de diagnostic s'en sert, après masquage.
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
    // Un composant fermé ne se laisse pas lire. Un élément ordinaire affiche ce qu'on y met ;
    // l'hôte d'un composant, non. L'ajout est retiré dans le même tour, sans être affiché.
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
    if (style.textDecorationLine.includes('line-through') && shown(e, 0) && digit.test(e.textContent)) odd(`texte barré <${tag(e)}>`, e.textContent);
    for (const side of ['::before', '::after', '::marker']) {
        const content = getComputedStyle(e, side).content;
        if (/counter|attr\(/.test(content) || digit.test(content.replace(/^url\(.*\)$/, '')) || money.test(content)) odd(`css ${side} <${tag(e)}>`, content);
    }
    if (e.matches('input:not([type=hidden]):not([type=checkbox]):not([type=radio]), textarea, select') && shown(e, 0)
        && (digit.test(e.value ?? '') || digit.test(e.placeholder ?? ''))) odd(`champ <${tag(e)}>`, e.value || e.placeholder);
    if (e.localName === 'details' && !e.open && (digit.test(e.textContent) || money.test(e.textContent))) odd(`replié <${tag(e)}>`, e.textContent);
    if (e.localName === 'img' && money.test(e.alt) && !isTitle(clean(e.alt))) odd('attribut alt <img>', e.alt);
    if (e.localName === 'canvas' && shown(e, 0)) odd('dessin <canvas>');
    if (opaque(e)) odd(`fermé <${tag(e)}>`);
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

/// Relevé de diagnostic pour `examples/releve-epic.js` : le script ci-dessus, répété pendant huit
/// secondes, avec la forme masquée de chaque ligne. Ne clique pas.
#[cfg(test)]
pub(crate) fn diagnostic_js() -> String {
    [
        r#"// Généré depuis `src/epic.rs`, ne pas modifier : RAZZIA_RELEVE=1 cargo test -p razzia-stores releve
// Relevé de la page de commande Epic, en lecture seule. Aucun clic.
//
// Corps de fonction asynchrone, à exécuter sur store.epicgames.com/purchase. Rend chaque état
// différent de la page, avec son heure en millisecondes. Les textes sont masqués : lettres en x ou
// X, chiffres en 9 (0 reste 0), e-mails retirés. Ajouter le titre français du jeu s'il manque.
const TITLES = ['Bunnyhop', 'Together After Dark', 'Wondering Heart', 'Messager des morts', 'Pinlody Midnight Gold'];
"#,
        crate::tab::TOOLS,
        r#"const mask = s => String(s ?? '').replace(/\s+/g, ' ').trim().slice(0, 80)
    .replace(/\S+@\S+/g, '@')
    .replace(/\p{L}/gu, c => c !== c.toLowerCase() ? 'X' : 'x')
    .replace(/[1-9]/g, '9')
    .replace(/[^\P{N}0-9]/gu, 'N')
    .replace(/[\p{Cf}\p{Co}\p{Cn}]/gu, c => '<U+' + c.codePointAt(0).toString(16) + '>')
    .replace(/@/g, '<e-mail>');
// Même calcul que `proof::fingerprint`.
const fnv = s => new TextEncoder().encode(s).reduce((h, b) => BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n), 0xcbf29ce484222325n).toString(16).padStart(16, '0');
const look = ARGS => {
"#,
        order!(),
        r#"
return {
    order: { ...order, offers: order.offers.length, notices: order.notices.map(n => ({ caracteres: [...n].length, empreinte: fnv(n), forme: mask(n) })) },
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
    try { state = { titre: TITLES.indexOf(title), ...look({ title, button: 'Ajouter à la bibliothèque' }) }; }
    catch (e) { state = { erreur: e.name }; }
    if (JSON.stringify(state) !== JSON.stringify(states.at(-1)?.state)) states.push({ ms: Math.round(performance.now() - start), state });
    await new Promise(r => setTimeout(r, 400));
}
return { largeur: innerWidth, hauteur: innerHeight, langue: document.documentElement.lang, visibilite: document.visibilityState, depuis: Math.round(start), etats: states };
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

/// Nombre de messages de fin affichés, chacun seul sur sa ligne. Un mot trouvé dans une phrase ne
/// compte pas, et un message déjà présent avant le clic non plus : c'est à l'appelant de comparer.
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

#[derive(Deserialize)]
struct Listed {
    sandbox: Option<String>,
    offer: Option<String>,
    title: Option<String>,
}

impl Listed {
    /// Seulement si la réponse porte sur l'offre demandée.
    fn title_of(&self, sandbox: &str, offer: &str) -> Option<String> {
        let same = self.sandbox.as_deref() == Some(sandbox) && self.offer.as_deref() == Some(offer);
        let title = self.title.as_deref().filter(|_| same)?;
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        (!title.is_empty()).then_some(title)
    }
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
                what: "bouton du produit en français",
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
    /// Revérifiées au moment du clic, comme tout le relevé.
    langs: Vec<String>,
    offers: Vec<String>,
    titled: bool,
    /// Montants seuls sur leur ligne.
    amounts: Vec<String>,
    /// Ce que rien n'explique, compté par motif. Jamais lu.
    unknown: BTreeMap<String, u32>,
    /// Mentions légales affichées, texte entier. Jamais journalisées.
    notices: Vec<String>,
    /// Cadres affichés, dont le contenu ne peut pas être lu. Le captcha connu n'en fait pas partie.
    frames: u32,
    buttons: u32,
    enabled: bool,
    boxes: u32,
    /// Boutons d'un bandeau de cookies encore affiché.
    cookies: u32,
    /// Boutons « accepter » déjà affichés avant le clic, hors cookies.
    asks: u32,
}

impl Order {
    /// Texte brut à soumettre au garde : l'unique montant d'une page où tout est expliqué. Un
    /// montant non nul est rendu dans tous les cas, pour que le refus dise pourquoi.
    pub fn total(&self) -> Option<String> {
        if let Some(due) = self.amounts.iter().find(|a| !is_exactly_zero(a)) {
            return Some(due.clone());
        }
        match self.amounts.as_slice() {
            [only] if self.unknown.is_empty() && self.frames == 0 => Some(only.clone()),
            amounts => {
                tracing::warn!(
                    montants = amounts.len(),
                    cadres = self.frames,
                    "commande Epic refusée, non expliqué : {:?}",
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
    titles: u32,
}

#[derive(Deserialize)]
struct DialogReply {
    dialog: Option<Dialog>,
    /// Fenêtres affichées, même sans bouton d'acceptation.
    windows: u32,
}

impl Dialog {
    /// Description pour le journal : des nombres, jamais un texte de la page.
    fn shape(&self) -> String {
        format!(
            "{} boutons dont {} d'acceptation, {} cases, {} titres, {} lignes, renonciation {}",
            self.buttons.len(),
            self.accepts,
            self.boxes,
            self.titles,
            self.text.lines().filter(|l| !l.trim().is_empty()).count(),
            if self.is_waiver() {
                "reconnue"
            } else {
                "non reconnue"
            }
        )
    }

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

/// Demande la page en français, sans toucher au compte ni au navigateur.
fn in_french(mut page: Url) -> Url {
    page.query_pairs_mut().append_pair("lang", "fr");
    page
}

fn url(raw: &'static str) -> Url {
    Url::parse(raw).expect("adresse constante")
}

/// Le site est un paramètre pour que les tests jouent le parcours entier sur des pages locales.
pub(crate) struct Epic {
    pub site: &'static Site,
    /// Seule mention légale sous laquelle cliquer est permis.
    pub is_notice: fn(&str) -> bool,
}

impl Epic {
    pub fn new() -> Self {
        Self {
            site: &SITE,
            is_notice: is_epic_order_notice,
        }
    }

    fn page(&self, path: &str) -> Url {
        let mut page = url("https://store.epicgames.com/");
        page.set_host(Some(self.site.host)).expect("hôte constant");
        page.set_path(path);
        page
    }

    /// `prefix` vaut `/fr` pour lire la page, rien pour la montrer à l'utilisateur.
    fn product_url(&self, prefix: &str, offer: &Offer) -> Result<Url, StoreError> {
        if is_slug(&offer.product_ref) {
            Ok(self.page(&format!("{prefix}/p/{}", offer.product_ref)))
        } else {
            Err(StoreError::Internal("référence Epic invalide"))
        }
    }

    fn order_url(&self, claim_ref: &str) -> Url {
        let mut page = self.page("/purchase");
        page.query_pairs_mut()
            .append_pair("offers", &format!("1-{claim_ref}"));
        page
    }

    /// La page doit être celle du jeu demandé : un bouton ne vaut que pour son jeu.
    async fn product(&self, tab: &Tab, offer: &Offer) -> Result<Product, StoreError> {
        let again = in_french(self.product_url("", offer)?);
        if tab.require_language(&PRODUCT_LANGUAGE, again).await? {
            // Page neuve : ses boutons ne valent qu'une fois la session relue.
            require_session(self, tab).await?;
        }
        let product: Product = tab
            .read_steady(
                "page produit Epic",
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
                what: "page d'un autre jeu",
            })
        }
    }

    /// Titre que la commande affichera. À demander depuis la page produit. Sans réponse utilisable,
    /// celui de la page produit reste exigé : rien n'est assoupli.
    async fn title(&self, tab: &Tab, gift: &Gift) -> Result<String, StoreError> {
        let Some((sandbox, offer)) = gift.claim_ref.split_once('-') else {
            return Ok(gift.title.clone());
        };
        let args = json!({ "sandbox": sandbox, "offer": offer });
        let listed = tab
            .fetch::<Listed>("catalogue Epic", args, CATALOG_JS)
            .await;
        let title = match listed {
            Err(e @ StoreError::Action(_)) => return Err(e),
            Err(_) => None,
            Ok(listed) => listed.title_of(sandbox, offer),
        };
        if title.is_none() {
            tracing::warn!("titre français Epic introuvable, titre de la page produit gardé");
        }
        Ok(title.unwrap_or_else(|| gift.title.clone()))
    }

    /// Relevé d'une page stable, sans bandeau de cookies. Il peut s'afficher en retard : dans ce
    /// cas, un second et dernier essai.
    async fn order(&self, tab: &Tab, args: &Value) -> Result<Order, StoreError> {
        for _ in 0..2 {
            self.clear_cookies(tab).await?;
            let order: Order = tab
                .read_steady("bouton de commande", args.clone(), ORDER_JS, |o: &Order| {
                    o.cookies != 0 || (o.enabled && !o.amounts.is_empty())
                })
                .await?;
            if order.cookies == 0 {
                return Ok(order);
            }
        }
        Err(StoreError::StoreChanged {
            what: "bandeau de cookies",
        })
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

    /// Après le clic : accepter la renonciation si c'est bien elle, et elle seule. `before` compte
    /// les messages de fin déjà affichés avant le clic. Sans message nouveau et exact, attendre la
    /// renonciation jusqu'au bout.
    async fn finish(&self, tab: &Tab, clicked: &Clicked, before: u32) -> Result<(), StoreError> {
        let start = Instant::now();
        let mut windows = 0;
        // Dernière fenêtre d'acceptation vue, encore affichée et non acceptée.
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
                    tracing::info!("commande Epic terminée sans renonciation");
                    return Ok(());
                }
                continue;
            };
            // Une page lente affiche sa fenêtre par morceaux : elle n'est jugée étrangère qu'au bout
            // de l'attente, et n'est acceptée que complète et inchangée.
            let known = dialog.is_waiver() && waiting.as_ref() == Some(&dialog);
            if !known {
                waiting = Some(dialog);
                continue;
            }
            let shape = dialog.shape();
            let args = json!({ "dialog": dialog });
            match tab.accept(clicked, args, ACCEPT_JS).await? {
                Gesture::Refused => continue,
                Gesture::Done => tracing::info!("renonciation Epic acceptée : {shape}"),
                Gesture::Unanswered => {
                    tracing::warn!("renonciation Epic sans réponse, possession à relire : {shape}");
                }
            }
            let until = Instant::now() + AFTER_ACCEPT;
            while Instant::now() < until && !finished(tab, clicked, before).await? {
                sleep(WAIVER_POLL).await;
            }
            return Ok(());
        }
        if let Some(dialog) = waiting {
            tracing::warn!("fenêtre Epic non acceptée : {}", dialog.shape());
            return Err(StoreError::Action(ActionReason::AcceptTerms));
        }
        tracing::warn!("aucune renonciation Epic après le clic, {windows} autres fenêtres");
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
        url(LOGIN)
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
            (_, Some(ActionReason::SessionExpired)) => Ok(url(LOGIN)),
            (Some(offer), _) => self.product_url("", offer),
            (None, _) => Ok(self.page("/")),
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
            title: self.title(tab, &gift).await?,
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

        let title = self.title(tab, &gift).await?;
        let page = self.order_url(&gift.claim_ref);
        tab.goto(page.clone()).await?;
        // Avant le bandeau de cookies, dont les textes dépendent aussi de la langue.
        tab.require_language(&ORDER_LANGUAGE, in_french(page))
            .await?;
        let args = json!({ "title": title, "button": FINAL_BUTTON });
        let order = self.order(tab, &args).await?;
        ORDER_LANGUAGE.require(&order.langs)?;
        let same_offer = order.offers == [format!("1-{}", gift.claim_ref)];
        if !same_offer || !order.titled {
            tracing::warn!(
                offre = same_offer,
                titre = order.titled,
                "commande Epic d'un autre jeu"
            );
            return refuse(FailureReason::ProofMismatch);
        }
        // Une case à cocher est un consentement que personne n'a validé.
        let terms = StoreError::Action(ActionReason::AcceptTerms);
        if order.boxes != 0 || order.asks != 0 {
            tracing::warn!(
                cases = order.boxes,
                boutons = order.asks,
                "commande Epic avec un texte à accepter"
            );
            return Err(terms);
        }
        // Cliquer vaut acceptation de cette mention. `CLICK_JS` la revérifie avec tout le relevé.
        match order.notices.as_slice() {
            [] => {
                return Err(StoreError::StoreChanged {
                    what: "mention légale de la commande",
                });
            }
            [notice] if (self.is_notice)(notice) => {}
            other => {
                tracing::warn!(
                    mentions = other.len(),
                    caracteres = other.iter().map(|n| n.chars().count()).sum::<usize>(),
                    "mention légale Epic non reconnue"
                );
                return Err(terms);
            }
        }
        let waiver: Waiver = tab
            .read("texte de renonciation", Value::Null, WAIVER_JS, |_| true)
            .await?;
        if !waiver.recognised() {
            tracing::warn!(
                titre = waiver.title.is_some(),
                texte = waiver.content.is_some(),
                "renonciation Epic non reconnue avant le clic"
            );
            return Err(terms);
        }

        let before: u32 = tab
            .read("page de commande", Value::Null, DONE_JS, |_| true)
            .await?;

        let proof = FreeProof::Total { raw: order.total() };
        let permit = match guard.authorize_final_click(&proof).await {
            Ok(permit) => permit,
            Err(refusal) => return Ok(ClaimOutcome::Stopped(refusal)),
        };
        let mut args = args;
        args["order"] = json!(order);
        let clicked = tab.final_click(args, CLICK_JS, permit).await?;
        self.finish(tab, &clicked, before).await?;
        Ok(ClaimOutcome::Clicked)
    }
}

/// Pour les tests qui lisent la fenêtre dans un vrai document.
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
