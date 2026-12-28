//! Une page de boutique : lecture, états communs à toutes les boutiques, clic final.
//!
//! Les scripts ne font que relever des textes et des états ; c'est Rust qui les interprète.
//! Aucun contenu de page n'entre dans un message d'erreur ou dans le journal.

use crate::filter::Asked;
use async_trait::async_trait;
use razzia_contracts::{
    offer::{AccountId, ActionReason},
    site::SiteId,
    store::{FinalClickPermit, StoreError},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::time::Duration;
use tokio::time::{Instant, sleep};
use url::Url;

const POLL: Duration = Duration::from_millis(400);
/// Écart entre deux relevés identiques avant de tenir une page pour stable.
const STEADY: Duration = Duration::from_millis(1500);
/// Temps laissé à la demande pour partir après le clic : fermer plus tôt pourrait l'annuler.
const AFTER_CLICK: Duration = Duration::from_secs(8);

/// Relevés de langue avant de conclure : une page peut l'annoncer après son chargement.
const LANGUAGE_POLLS: u32 = 8;

/// Langue dont dépendent les textes lus par un connecteur.
pub(crate) struct Language {
    pub code: &'static str,
    /// Rend toutes les langues que la page annonce.
    pub js: &'static str,
    /// Erreur rendue si la page reste dans une autre langue.
    pub what: &'static str,
}

impl Language {
    /// Aucune annonce, ou une seule différente : la langue n'est pas établie.
    pub fn is_spoken(&self, langs: &[String]) -> bool {
        let same = |lang: &String| {
            let code = lang.split(['-', '_']).next().unwrap_or_default();
            code.eq_ignore_ascii_case(self.code)
        };
        !langs.is_empty() && langs.iter().all(same)
    }

    pub fn require(&self, langs: &[String]) -> Result<(), StoreError> {
        if self.is_spoken(langs) {
            Ok(())
        } else {
            Err(StoreError::StoreChanged { what: self.what })
        }
    }
}

/// Site, requête, puis action permise.
pub(crate) type Background = fn(&Site, &Asked, Option<&str>) -> bool;

/// Ce qu'une boutique a le droit d'ouvrir.
pub(crate) struct Site {
    pub id: SiteId,
    pub name: &'static str,
    /// Seul hôte sur lequel les scripts s'exécutent.
    pub host: &'static str,
    /// Domaines autorisés, sous-domaines compris, authentification comprise.
    pub allowed: &'static [&'static str],
    /// Segments de chemin ou de sous-domaine interdits : panier et paiement.
    pub blocked: &'static [&'static str],
    /// Règle de plus pour une fenêtre cachée, quand l'adresse seule ne dit pas ce que fait une
    /// requête. Reçoit l'action permise par [`Page::permit_action`].
    pub background: Option<Background>,
    /// Adresse permise malgré `blocked`. À n'ouvrir que pour un hôte et un chemin exacts.
    pub exception: Option<fn(&Url) -> bool>,
}

/// Décode `%63` en `c`, jusqu'à ce que plus rien ne change : un serveur peut décoder deux fois.
fn decoded(path: &str) -> String {
    let mut bytes = path.as_bytes().to_vec();
    loop {
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
            match (bytes[i], hex(i + 1), hex(i + 2)) {
                (b'%', Some(high), Some(low)) => {
                    // Deux chiffres hexadécimaux tiennent dans un octet.
                    out.push((high * 16 + low) as u8);
                    i += 3;
                }
                (byte, ..) => {
                    out.push(byte);
                    i += 1;
                }
            }
        }
        if out == bytes {
            return String::from_utf8_lossy(&out).into_owned();
        }
        bytes = out;
    }
}

/// Hôte sans son point final facultatif : `www.gog.com.` désigne le même serveur.
fn host(url: &Url) -> &str {
    url.host_str().unwrap_or_default().trim_end_matches('.')
}

/// Une adresse telle que le serveur la voit, donc sans son fragment.
pub(crate) fn without_fragment(url: &Url) -> String {
    let mut url = url.clone();
    url.set_fragment(None);
    url.into()
}

impl Site {
    fn owns(&self, url: &Url) -> bool {
        let host = host(url);
        self.allowed.iter().any(|domain| {
            host == *domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|rest| rest.ends_with('.'))
        })
    }

    /// Panier ou paiement, d'après l'hôte et le chemin.
    fn is_blocked(&self, url: &Url) -> bool {
        if self.exception.is_some_and(|open| open(url)) {
            return false;
        }
        let path = decoded(url.path());
        host(url)
            .split('.')
            .chain(path.split(['/', '\\', ';']))
            .any(|part| self.blocked.iter().any(|b| part.eq_ignore_ascii_case(b)))
    }

    /// Requête émise par une page, iframes comprises. Les autres sites restent joignables, une
    /// boutique en a besoin ; le panier, le paiement et toute adresse en clair, non.
    pub fn allows_request(&self, raw: &str) -> bool {
        match Url::parse(raw) {
            Ok(url) => match url.scheme() {
                "https" => !(self.owns(&url) && self.is_blocked(&url)),
                "data" | "blob" | "about" => true,
                _ => false,
            },
            Err(_) => false,
        }
    }

    /// Adresse que la fenêtre elle-même peut afficher.
    pub fn allows(&self, url: &Url) -> bool {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && self.owns(url)
            && !self.is_blocked(url)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Hidden,
    /// Comme `Visible`, sans rien afficher à l'écran.
    #[cfg(test)]
    AsUser,
    /// L'utilisateur agit lui-même. Seul mode où un lien « nouvelle fenêtre » est suivi, dans la
    /// même fenêtre.
    Visible,
}

#[async_trait]
pub(crate) trait Browser: Send + Sync {
    async fn open(
        &self,
        site: &'static Site,
        account: &AccountId,
        url: Url,
        view: View,
    ) -> Result<Box<dyn Page>, StoreError>;

    /// Efface le profil du disque. Sans effet s'il n'existe pas.
    async fn erase(&self, site: &'static Site, account: &AccountId) -> Result<(), StoreError>;
}

/// Une fenêtre. Sa destruction ferme tout, même si l'appelant est abandonné en cours de route.
#[async_trait]
pub(crate) trait Page: Send + Sync {
    /// Attend la fin du chargement. Erreur s'il ne se termine pas.
    async fn goto(&self, url: Url) -> Result<(), StoreError>;
    /// Évalue une expression synchrone. `Null` si la page n'a pas répondu.
    async fn eval(&self, js: String) -> Value;
    /// Se termine quand l'utilisateur ferme la fenêtre.
    async fn closed(&self);
    /// Google a refusé la connexion dans cette fenêtre.
    fn google_refused(&self) -> bool;
    /// Seule action que `Site::background` pourra laisser partir.
    fn permit_action(&self, id: String);
    /// Ferme et attend la destruction réelle.
    async fn close(&mut self);
}

/// Preuve que le clic final a eu lieu. Obtenue seulement par [`Tab::final_click`].
#[derive(Debug)]
pub(crate) struct Clicked(());

pub(crate) struct Tab {
    page: Box<dyn Page>,
    site: &'static Site,
    patience: Duration,
}

/// Relevé commun à toutes les pages.
#[derive(Debug, Deserialize)]
struct Envelope {
    protocol: String,
    host: String,
    status: u16,
    /// Page d'attente de Cloudflare. Peut se terminer seule ; on ne fait qu'attendre.
    interstitial: bool,
    captcha: bool,
    code: bool,
    /// Absent hors de l'hôte de la boutique, ou si le script a échoué.
    v: Option<Value>,
}

enum Seen {
    Value(Value),
    /// Rien d'utilisable pour l'instant, et l'erreur à rendre si cela dure.
    Pending(StoreError),
}

/// Outils offerts à tous les scripts.
pub(crate) const TOOLS: &str = r#"const shown = (e, min) => {
    const r = e.getBoundingClientRect();
    return r.width > min && r.height > min && r.bottom > 0 && r.right > 0
        && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
};
const text = e => (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
// `serde_json` trie les champs, pas la page : l'ordre ne doit pas compter.
const sorted = (_, v) => v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => a < b ? -1 : 1)) : v;
const same = (a, b) => JSON.stringify(a, sorted) === JSON.stringify(b, sorted);
"#;

/// `ARGS` vient toujours de `serde_json` : aucune valeur ne peut sortir de sa chaîne.
fn wrap(hosts: &[&str], args: &Value, body: &str) -> String {
    let hosts = Value::from(hosts);
    format!(
        r#"(() => {{
const ARGS = {args};
{TOOLS}const out = {{
    protocol: location.protocol,
    host: location.host,
    status: performance.getEntriesByType('navigation')[0]?.responseStatus ?? 0,
    interstitial: typeof window._cf_chl_opt !== 'undefined' && !document.querySelector('main'),
    captcha: [...document.querySelectorAll('iframe[src*="hcaptcha.com"], iframe[src*="recaptcha"], iframe[src*="challenges.cloudflare.com"], iframe[src*="arkoselabs.com"]')].some(f => shown(f, 60)),
    code: [...document.querySelectorAll('input[autocomplete="one-time-code"]')].some(f => shown(f, 4)),
}};
if (location.protocol !== 'https:' || !{hosts}.includes(location.host) || out.interstitial || out.captcha || out.code) return out;
if (document.readyState === 'loading') return out;
try {{ out.v = (() => {{ {body} }})() ?? null; }} catch {{}}
return out;
}})()"#,
    )
}

/// Enveloppe d'un script asynchrone. WebView2 n'attend pas les promesses : le résultat est
/// déposé dans la page, puis relu par [`POLL_JS`].
fn start(body: &str) -> String {
    format!(
        r#"window.__rz = {{}};
const get = async (url, credentials = 'include') => {{
    let r;
    try {{ r = await fetch(url, {{ credentials, cache: 'no-store' }}); }} catch {{ throw 'network'; }}
    let json = null;
    try {{ json = await r.json(); }} catch {{}}
    return {{ status: r.status, json }};
}};
(async () => {{ {body} }})().then(
    v => {{ window.__rz = {{ v: v ?? null }}; }},
    e => {{ window.__rz = {{ error: e === 'network' ? 'network' : 'script' }}; }});
return true;"#
    )
}

pub(crate) const MARK_JS: &str = "window.__rzOld = true";
pub(crate) const MARKED_JS: &str = "window.__rzOld === true";
pub(crate) const POLL_JS: &str = "return window.__rz ?? null;";

fn interpret(hosts: &[&str], raw: Value) -> Result<Seen, StoreError> {
    let Ok(page) = serde_json::from_value::<Envelope>(raw) else {
        return Ok(Seen::Pending(StoreError::Network));
    };
    // Page d'erreur de WebView2 : hôte introuvable, connexion coupée, certificat refusé.
    if page.protocol == "chrome-error:" {
        return Err(StoreError::Network);
    }
    if page.interstitial {
        return Ok(Seen::Pending(StoreError::Action(ActionReason::Captcha)));
    }
    if page.captcha {
        return Err(StoreError::Action(ActionReason::Captcha));
    }
    if page.code {
        return Err(StoreError::Action(ActionReason::TwoFactor));
    }
    if page.protocol != "https:" {
        return Ok(Seen::Pending(StoreError::Network));
    }
    if !hosts.contains(&page.host.as_str()) {
        // Un détour par la page de connexion renouvelle parfois la session sans rien demander.
        return Ok(Seen::Pending(StoreError::Action(
            ActionReason::SessionExpired,
        )));
    }
    match page.status {
        500..=599 => return Err(StoreError::Network),
        403 | 429 => {
            return Err(StoreError::StoreChanged {
                what: "accès refusé par la boutique",
            });
        }
        _ => {}
    }
    Ok(match page.v {
        Some(v) => Seen::Value(v),
        None => Seen::Pending(StoreError::StoreChanged {
            what: "page illisible",
        }),
    })
}

/// Statut d'une réponse lue par `get` dans la page.
pub(crate) fn check_status(status: u16) -> Result<(), StoreError> {
    match status {
        200 => Ok(()),
        401 => Err(StoreError::Action(ActionReason::SessionExpired)),
        500..=599 => Err(StoreError::Network),
        _ => Err(StoreError::StoreChanged {
            what: "réponse de la boutique",
        }),
    }
}

impl Tab {
    pub fn new(page: Box<dyn Page>, site: &'static Site, patience: Duration) -> Self {
        Self {
            page,
            site,
            patience,
        }
    }

    /// Charge une autre page. L'ancienne ne doit jamais être relue à sa place : elle est marquée
    /// avant, et la marque doit avoir disparu après.
    pub async fn goto(&self, url: Url) -> Result<(), StoreError> {
        if self.page.eval(MARK_JS.into()).await != Value::Bool(true) {
            return Err(StoreError::Internal("page muette"));
        }
        self.page.goto(url).await?;
        let until = Instant::now() + self.patience;
        while self.page.eval(MARKED_JS.into()).await != Value::Bool(false) {
            if Instant::now() >= until {
                return Err(StoreError::Network);
            }
            sleep(POLL).await;
        }
        Ok(())
    }

    pub async fn closed(&self) {
        self.page.closed().await;
    }

    pub fn google_refused(&self) -> bool {
        self.page.google_refused()
    }

    pub fn permit_action(&self, id: String) {
        self.page.permit_action(id);
    }

    /// Lit une page où l'utilisateur agit. Captcha, erreurs et autres sites sont à lui : `None`.
    pub async fn peek<T: DeserializeOwned>(&self, args: &Value, body: &str) -> Option<T> {
        self.peek_on(&[self.site.host], args, body).await
    }

    /// De même sur d'autres hôtes du site.
    pub async fn peek_on<T: DeserializeOwned>(
        &self,
        hosts: &[&str],
        args: &Value,
        body: &str,
    ) -> Option<T> {
        match self.look_on(hosts, args, body).await {
            Ok(Seen::Value(v)) => serde_json::from_value(v).ok(),
            _ => None,
        }
    }

    pub async fn close(mut self) {
        self.page.close().await;
    }

    async fn look_on(&self, hosts: &[&str], args: &Value, body: &str) -> Result<Seen, StoreError> {
        interpret(hosts, self.page.eval(wrap(hosts, args, body)).await)
    }

    async fn look(&self, args: &Value, body: &str) -> Result<Seen, StoreError> {
        self.look_on(&[self.site.host], args, body).await
    }

    /// Relit la page jusqu'à ce que `ready` soit satisfait. `what` nomme le repère attendu.
    pub async fn read<T: DeserializeOwned>(
        &self,
        what: &'static str,
        args: Value,
        body: &str,
        ready: impl Fn(&T) -> bool + Send + Sync,
    ) -> Result<T, StoreError> {
        let until = Instant::now() + self.patience;
        loop {
            let late = match self.look(&args, body).await? {
                Seen::Value(v) => match serde_json::from_value::<T>(v) {
                    Ok(v) if ready(&v) => return Ok(v),
                    _ => StoreError::StoreChanged { what },
                },
                Seen::Pending(e) => e,
            };
            if Instant::now() >= until {
                return Err(late);
            }
            sleep(POLL).await;
        }
    }

    /// Comme [`Tab::read`], mais attend deux relevés identiques : une page qui se remplit
    /// affiche d'abord des états par défaut.
    pub async fn read_steady<T: DeserializeOwned + PartialEq + Send + Sync>(
        &self,
        what: &'static str,
        args: Value,
        body: &str,
        ready: impl Fn(&T) -> bool + Send + Sync,
    ) -> Result<T, StoreError> {
        let until = Instant::now() + self.patience;
        let mut last = self.read(what, args.clone(), body, &ready).await?;
        loop {
            sleep(STEADY).await;
            let next = self.read(what, args.clone(), body, &ready).await?;
            if next == last {
                return Ok(next);
            }
            if Instant::now() >= until {
                return Err(StoreError::StoreChanged { what });
            }
            last = next;
        }
    }

    async fn langs(&self, language: &Language) -> Result<Vec<String>, StoreError> {
        let mut langs = vec![];
        for _ in 0..LANGUAGE_POLLS {
            langs = self
                .read(language.what, Value::Null, language.js, |_| true)
                .await?;
            if language.is_spoken(&langs) {
                break;
            }
            sleep(POLL).await;
        }
        Ok(langs)
    }

    /// Exige la langue avant tout relevé de texte. Sinon charge `again` une seule fois, qui la
    /// demande au site ; le compte n'est jamais modifié. Vrai si la page a été rechargée.
    pub async fn require_language(
        &self,
        language: &Language,
        again: Url,
    ) -> Result<bool, StoreError> {
        if language.is_spoken(&self.langs(language).await?) {
            return Ok(false);
        }
        self.goto(again).await?;
        let langs = self.langs(language).await?;
        if let Err(e) = language.require(&langs) {
            tracing::warn!(attendue = language.code, "{}", language.what);
            return Err(e);
        }
        tracing::info!(
            langue = language.code,
            "page redemandée dans la langue attendue"
        );
        Ok(true)
    }

    /// Exécute un script asynchrone, qui dispose de `get(url)`.
    pub async fn fetch<T: DeserializeOwned>(
        &self,
        what: &'static str,
        args: Value,
        body: &str,
    ) -> Result<T, StoreError> {
        #[derive(Deserialize)]
        struct Reply {
            v: Option<Value>,
            error: Option<String>,
        }
        self.read::<bool>(what, args, &start(body), |started| *started)
            .await?;
        let reply: Reply = self
            .read(what, Value::Null, POLL_JS, |r: &Reply| {
                r.v.is_some() || r.error.is_some()
            })
            .await?;
        if reply.error.as_deref() == Some("network") {
            return Err(StoreError::Network);
        }
        reply
            .v
            .and_then(|v| serde_json::from_value(v).ok())
            .ok_or(StoreError::StoreChanged { what })
    }

    /// Clic final. `body` revérifie la page et clique dans le même tour de script, puis rend
    /// `true` ; il rend `false` sans cliquer si la page a changé depuis la preuve.
    ///
    /// Évalué une seule fois. Une réponse perdue compte comme un clic : `owns` conclura.
    pub async fn final_click(
        &self,
        args: Value,
        body: &str,
        permit: FinalClickPermit,
    ) -> Result<Clicked, StoreError> {
        let _consumed = permit;
        let raw = self.page.eval(wrap(&[self.site.host], &args, body)).await;
        if raw.is_null() {
            return Ok(Clicked(()));
        }
        match interpret(&[self.site.host], raw)? {
            Seen::Value(Value::Bool(true)) => Ok(Clicked(())),
            Seen::Pending(e @ StoreError::Action(_)) => Err(e),
            Seen::Value(_) | Seen::Pending(_) => Err(StoreError::StoreChanged {
                what: "page modifiée avant le clic",
            }),
        }
    }

    /// Laisse partir la demande. Seul un captcha ou une 2FA mérite d'être signalé : tout le
    /// reste se lira dans la bibliothèque.
    pub async fn after_click(&self, clicked: &Clicked, done: &str) -> Result<(), StoreError> {
        let until = Instant::now() + AFTER_CLICK;
        while Instant::now() < until {
            sleep(POLL).await;
            if self.after::<bool>(clicked, done).await? == Some(true) {
                break;
            }
        }
        Ok(())
    }

    /// Lit la page après le clic. `None` si elle n'a rien d'utile à dire ; captcha et 2FA
    /// seuls remontent.
    pub async fn after<T: DeserializeOwned>(
        &self,
        _: &Clicked,
        body: &str,
    ) -> Result<Option<T>, StoreError> {
        match self.look(&Value::Null, body).await {
            Ok(Seen::Value(v)) => Ok(serde_json::from_value(v).ok()),
            Err(e @ StoreError::Action(_)) => Err(e),
            _ => Ok(None),
        }
    }

    /// Accepte un texte déjà reconnu, dans le prolongement du clic autorisé. Évalué une fois.
    pub async fn accept(&self, _: &Clicked, args: Value, body: &str) -> Result<bool, StoreError> {
        self.act(args, body).await
    }

    /// Geste sans rapport avec un ajout, évalué une seule fois. Vrai s'il a eu lieu.
    pub async fn act(&self, args: Value, body: &str) -> Result<bool, StoreError> {
        Ok(matches!(
            self.look(&args, body).await?,
            Seen::Value(Value::Bool(true))
        ))
    }
}
