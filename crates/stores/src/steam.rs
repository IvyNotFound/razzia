//! Steam : page du produit, dont le formulaire gratuit porte le `subid` annoncé.
//!
//! La page affiche plusieurs encadrés d'achat (jeu de base, DLC requis, lots). Seul celui dont le
//! formulaire vaut `freelicense/addfreelicense` pour ce `subid` est lu, en entier : son unique prix,
//! son unique bouton et rien d'autre. Le clic est celui du bouton de la page ; aucune requête n'est
//! fabriquée. La liste des jeux du compte ne quitte pas la page.

use crate::{
    shop::{Connector, require_session},
    tab::{Clicked, Language, Site, Tab, check_status},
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
    // Le service est celui du panier : le site l'appelle sans passer par `/cart`.
    blocked: &["checkout", "cart", "IAccountCartService"],
};

/// La page de réponse peut finir de se charger après le clic.
const ANSWER_READS: u32 = 10;
const ANSWER_PAUSE: Duration = Duration::from_millis(500);

/// Libellés du bouton d'ajout, en français et en anglais. Tout autre texte arrête l'ajout.
const BUTTONS: [&str; 2] = ["Ajouter au compte", "Add to Account"];

/// Deux indices indépendants. Seuls des booléens quittent la page, pas l'identifiant du compte.
pub(crate) const SESSION_JS: &str = r#"
let info = null;
try { info = JSON.parse(document.querySelector('[data-userinfo]').getAttribute('data-userinfo')).logged_in; } catch {}
const id = window.g_AccountID;
return { info: typeof info === 'boolean' ? info : null, id: typeof id === 'number' ? id > 0 : null };"#;

/// Le produit lui-même, ou le lot gratuit qui le contient. Rien d'autre ne quitte la page.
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
    what: "langue de la page Steam, français ou anglais attendu",
};

/// Relevé de l'encadré, partagé par la lecture et par la revérification avant le clic.
///
/// Tout chiffre accolé à une devise y est compté : le prix d'origine et le prix final, pas un de
/// plus. Le reste de la page n'est pas jugé, il propose légitimement d'autres achats.
macro_rules! order {
    () => {
        r#"
const drawn = e => e.getClientRects().length > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
const forms = [...document.querySelectorAll('form')].filter(f => [...f.elements].some(i => i.name === 'subid' && i.value === ARGS.sub));
const form = forms.length === 1 ? forms[0] : null, box = form?.closest('.game_area_purchase_game') ?? null;
const inside = css => box ? [...box.querySelectorAll(css)].filter(drawn) : [];
const field = name => form ? [...form.elements].filter(i => i.name === name).map(i => i.value) : [];
const buttons = inside('a, button, input[type=submit], input[type=button], [role=button]').filter(b => !b.matches('.tooltip'));
// Le titre est écarté : « DLC 2 » n'est pas un montant.
let words = '';
if (box) {
    const walk = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
        const e = walk.currentNode.parentElement;
        if (!e.closest('h1, h2, script, style, noscript') && drawn(e)) words += ' ' + walk.currentNode.data;
    }
}
// Sans tenir compte des majuscules, et collé ou non au nombre : « 5eur », « 5 euros », « EUR 5 ».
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
    // La fonction du site retrouve le formulaire par ce nom. Sans lui, elle remplit le panier.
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

/// Le formulaire a mené ailleurs.
const CLICK_DONE_JS: &str = "return !location.pathname.startsWith('/app/');";

/// Réponse de Steam à l'ajout. Un refus s'affiche dans `#error_box .error`, le même bloc dans toutes
/// les langues : la page peut être en français ou en anglais, son texte ne sert donc que de piste. Une
/// adresse jugée invalide a la même forme, mais ne dit rien du produit. La forme d'une réussite n'est pas connue : seule la possession la prouve.
///
/// Rien de la page n'en sort : une piste choisie dans une liste, une longueur et une empreinte, pour
/// reconnaître plus tard un texte déjà vu sans l'avoir écrit.
pub(crate) const ANSWER_JS: &str = r#"
if (location.pathname.startsWith('/app/')) return null;
const drawn = e => e.getClientRects().length > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
const boxes = [...document.querySelectorAll('#error_box')].filter(e => drawn(e) && [...e.querySelectorAll('.error')].some(s => drawn(s) && text(s)));
const said = boxes.map(text).join(' ');
const hints = [
    ['ajout refusé', /lors de l'ajout de ce produit à votre compte Steam/iu],
    ['jeu de base', /jeu de base|base game|require\w* ownership|nécessite/iu],
    ['région', /région|region|pays|country/iu],
    ['déjà possédé', /déjà|already/iu],
    ['plus tard', /plus tard|réessay|later|try again/iu],
    ['adresse invalide', /url valide|valid url/iu],
];
const print = s => new TextEncoder().encode(s).reduce((h, b) => BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n), 0xcbf29ce484222325n).toString(16).padStart(16, '0');
const hint = boxes.length ? hints.find(([, seen]) => seen.test(said))?.[0] ?? 'autre' : 'aucune';
return {
    added: location.pathname.startsWith('/freelicense/'),
    refused: boxes.length > 0 && hint !== 'adresse invalide', hint,
    length: [...said].length, print: print(said || text(document.querySelector('h2.pageheader, h1, h2'))),
};"#;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Answer {
    /// La page est bien celle qui répond à l'ajout.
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
    /// Âge demandé. À l'utilisateur de répondre.
    gate: bool,
    owned: bool,
    /// Avis « nécessite le jeu de base » affichés. Notés, jamais interprétés.
    needs: u32,
    forms: u32,
    /// Formulaires que le bouton enverrait : un seul, celui qui vient d'être lu.
    named: Vec<bool>,
    action: Option<String>,
    method: Option<String>,
    subs: Vec<String>,
    apps: Vec<String>,
    prices: Vec<String>,
    /// Prix hors promotion : un vrai montant, sans quoi le produit est gratuit en permanence.
    originals: Vec<String>,
    amounts: u32,
    /// L'encadré parle d'un paiement qui revient.
    lasting: bool,
    labels: Vec<String>,
    link: Option<String>,
    /// Champs ou cases à remplir dans l'encadré.
    asks: u32,
}

/// Ce que l'encadré permet.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Total brut, à soumettre au garde.
    Total(Option<String>),
    /// Plus de formulaire gratuit pour ce `subid`.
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
            return changed("page d'un autre produit Steam");
        }
        if self.forms == 0 {
            return Ok(Verdict::Gone);
        }
        // Possédé et encore à prendre : la page se contredit.
        if self.owned {
            return changed("produit Steam déjà possédé");
        }
        let free = format!("https://{}/freelicense/addfreelicense/", site.host);
        let post = self.method.as_deref() == Some("post");
        // Deux formulaires pour le même `subid`, ou un achat : aucun n'est choisi.
        if self.forms != 1
            || self.named != [true]
            || !post
            || self.action.as_deref() != Some(free.as_str())
        {
            return changed("formulaire gratuit de Steam");
        }
        if self.subs != [sub] || self.apps != [app] {
            return changed("références du formulaire Steam");
        }
        if self.asks != 0 {
            return Err(StoreError::Action(ActionReason::AcceptTerms));
        }
        let known = matches!(self.labels.as_slice(), [one] if BUTTONS.contains(&one.as_str()));
        let link = format!("javascript:addToCart({sub});");
        if !known || self.link.as_deref() != Some(link.as_str()) {
            return changed("bouton d'ajout de Steam");
        }
        // Un seul prix d'origine et un seul prix final. Un montant de plus reste inexpliqué.
        let paid = matches!(self.originals.as_slice(), [one] if is_due(one));
        let alone = paid && self.amounts == 2 && !self.lasting;
        Ok(Verdict::Total(match self.prices.as_slice() {
            [price] if alone => Some(price.clone()),
            _ => None,
        }))
    }
}

/// Un montant dû : une devise, et au moins un chiffre qui n'est pas zéro.
fn is_due(price: &str) -> bool {
    let coin = price.chars().any(|c| matches!(c, '€' | '$' | '£'))
        || ["EUR", "USD", "GBP"].iter().any(|c| price.contains(c));
    coin && price.chars().any(|c| matches!(c, '1'..='9'))
}

/// `/app/<id>`, suivi ou non du nom du produit.
fn is_product(path: &str, app: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    parts.next() == Some("app") && parts.next() == Some(app)
}

fn number(text: &str) -> bool {
    (1..=19).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_digit())
        && !text.starts_with('0')
}

/// Le site est un paramètre pour que les tests jouent le parcours entier sur des pages locales.
pub(crate) struct Steam {
    pub site: &'static Site,
}

impl Steam {
    pub fn new() -> Self {
        Self { site: &SITE }
    }

    fn page(&self, path: &str) -> Url {
        let mut page = Url::parse("https://store.steampowered.com/").expect("adresse constante");
        page.set_host(Some(self.site.host)).expect("hôte constant");
        page.set_path(path);
        page
    }

    fn product_url(&self, offer: &Offer) -> Result<Url, StoreError> {
        if number(&offer.product_ref) {
            Ok(self.page(&format!("/app/{}/", offer.product_ref)))
        } else {
            Err(StoreError::Internal("référence Steam invalide"))
        }
    }

    /// Réponse affichée après le clic. `None` si la page n'a pas été quittée ou reste illisible.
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
        let what = "bibliothèque Steam";
        let args = json!({ "app": offer.product_ref, "sub": offer.claim_ref });
        let r: Owned = tab.fetch(what, args, OWNED_JS).await?;
        check_status(r.status)?;
        r.owned.ok_or(StoreError::StoreChanged { what })
    }

    /// L'encadré gratuit de la page déjà ouverte, dans une langue connue.
    async fn order(&self, tab: &Tab, offer: &Offer, sub: &str) -> Result<Order, StoreError> {
        let mut again = self.product_url(offer)?;
        again.query_pairs_mut().append_pair("l", "french");
        // Une page d'âge n'est pas celle du produit : la recharger ne servirait à rien.
        let args = json!({ "sub": sub });
        let first: Order = tab
            .read("page produit Steam", args.clone(), ORDER_JS, |_| true)
            .await?;
        if !first.gate && tab.require_language(&LANGUAGE, again).await? {
            require_session(self, tab).await?;
        }
        let order: Result<Order, _> = tab
            .read_steady("formulaire Steam", args.clone(), ORDER_JS, Order::settled)
            .await;
        match order {
            // Rien à attendre de plus si la page n'a aucun formulaire gratuit. Avec un formulaire,
            // elle n'a pas cessé de changer : une lecture de plus ne prouverait rien.
            Err(unsettled @ StoreError::StoreChanged { .. }) => {
                let last: Order = tab
                    .read("page produit Steam", args, ORDER_JS, |_| true)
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

    /// Page légère, qui porte les deux indices de session.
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
        let what = "session Steam";
        tab.read(what, Value::Null, SESSION_JS, |s: &Signs| {
            s.status().is_some()
        })
        .await?
        .status()
        .ok_or(StoreError::StoreChanged { what })
    }

    async fn owns(&self, tab: &Tab, offer: &Offer) -> Result<Ownership, StoreError> {
        // Steam rend une bibliothèque vide à un inconnu : sans session, elle ne prouve rien.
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
        // Des nombres et des booléens : aucun texte de la page.
        tracing::info!(
            formulaires = order.forms,
            montants = order.amounts,
            boutons = order.labels.len(),
            champs = order.asks,
            avis_jeu_de_base = order.needs,
            age = order.gate,
            deja_possede = order.owned,
            "page Steam avant l'ajout"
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
                page_attendue = a.added,
                refus = a.refused,
                piste = a.hint.as_str(),
                caracteres = a.length,
                empreinte = a.print.as_str(),
                "clic Steam envoyé"
            ),
            None => tracing::warn!("clic Steam envoyé, aucune réponse lisible"),
        }
        // Refus affiché : `core` relit une fois la possession, qui l'emporte, puis le dit.
        if answer.is_some_and(|a| a.added && a.refused) {
            return Err(StoreError::Action(ActionReason::StoreRefused));
        }
        Ok(ClaimOutcome::Clicked)
    }
}
