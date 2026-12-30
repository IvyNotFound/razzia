//! A store page: reading, states common to all stores, final click.
//!
//! Scripts only collect texts and states; Rust interprets them. No page content ever goes into an
//! error message or the log.

use async_trait::async_trait;
use razzia_contracts::{
    offer::{AccountId, ActionReason, StoreId},
    store::{FinalClickPermit, StoreError},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{sync::OnceLock, time::Duration};
use tokio::time::{Instant, sleep};
use url::Url;

const POLL: Duration = Duration::from_millis(400);
/// Gap between two identical reads before a page counts as settled.
const STEADY: Duration = Duration::from_millis(1500);
/// Time left for the request to be sent after the click: closing earlier could cancel it.
const AFTER_CLICK: Duration = Duration::from_secs(8);

/// Language reads before concluding: a page may declare it after loading.
const LANGUAGE_POLLS: u32 = 8;

/// Language that the texts read by a connector depend on.
pub(crate) struct Language {
    pub codes: &'static [&'static str],
    /// Returns every language the page declares.
    pub js: &'static str,
    /// Error returned if the page stays in another language.
    pub what: &'static str,
}

impl Language {
    /// No declaration, or a single one that differs: the language is not established.
    pub fn is_spoken(&self, langs: &[String]) -> bool {
        let same = |lang: &String| {
            let code = lang.split(['-', '_']).next().unwrap_or_default();
            self.codes.iter().any(|c| code.eq_ignore_ascii_case(c))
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

/// Kind of page, for the log and to tell the user what to do. A closed list: nothing read on the
/// page is ever logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Home,
    Product,
    Order,
    /// Answer to a claim.
    Answer,
    Settings,
    Age,
    /// The store knows the account but wants it confirmed by a click.
    AccountChoice,
    Login,
    Captcha,
    Code,
    Error,
    Unknown,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Home => "home",
            Kind::Product => "product",
            Kind::Order => "order",
            Kind::Answer => "claim answer",
            Kind::Settings => "settings",
            Kind::Age => "age check",
            Kind::AccountChoice => "account choice",
            Kind::Login => "login",
            Kind::Captcha => "captcha",
            Kind::Code => "code",
            Kind::Error => "error",
            Kind::Unknown => "unknown",
        }
    }
}

/// What a store is allowed to open.
pub(crate) struct Site {
    pub store: StoreId,
    pub name: &'static str,
    /// The only host scripts run on.
    pub host: &'static str,
    /// Allowed domains, subdomains and authentication included.
    pub allowed: &'static [&'static str],
    /// Forbidden path or subdomain segments: cart and payment.
    pub blocked: &'static [&'static str],
    /// Known pages: host, path (`*` at the end for any continuation) and kind. The first match
    /// wins. The only paths that may be written in the log.
    pub pages: &'static [(&'static str, &'static str, Kind)],
}

/// Decodes `%63` into `c` until nothing changes any more: a server may decode twice.
fn decoded(path: &str) -> String {
    let mut bytes = path.as_bytes().to_vec();
    loop {
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
            match (bytes[i], hex(i + 1), hex(i + 2)) {
                (b'%', Some(high), Some(low)) => {
                    // Two hexadecimal digits fit in one byte.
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

/// Host without its optional trailing dot: `www.gog.com.` is the same server.
fn host(url: &Url) -> &str {
    url.host_str().unwrap_or_default().trim_end_matches('.')
}

/// An address as the server sees it, hence without its fragment.
pub(crate) fn without_fragment(url: &Url) -> String {
    let mut url = url.clone();
    url.set_fragment(None);
    url.into()
}

impl Site {
    /// A page of the store itself, as opposed to its login.
    pub fn is_store(&self, kind: Kind) -> bool {
        matches!(kind, Kind::Home | Kind::Product | Kind::Order)
    }

    /// Kind of a known page, and its path as written in the list above.
    fn page(&self, at: &str, path: &str) -> (Kind, &'static str) {
        let known = self.pages.iter().find(|(host, known, _)| {
            *host == at
                && match known.strip_suffix('*') {
                    Some(start) => path.starts_with(start),
                    None => path == *known,
                }
        });
        known.map_or((Kind::Unknown, "other"), |(_, path, kind)| (*kind, *path))
    }

    fn owns(&self, url: &Url) -> bool {
        let host = host(url);
        self.allowed.iter().any(|domain| {
            host == *domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|rest| rest.ends_with('.'))
        })
    }

    /// Cart or payment, judging by the host and the path.
    fn is_blocked(&self, url: &Url) -> bool {
        let path = decoded(url.path());
        host(url)
            .split('.')
            .chain(path.split(['/', '\\', ';']))
            .any(|part| self.blocked.iter().any(|b| part.eq_ignore_ascii_case(b)))
    }

    /// Request sent by a page, iframes included. Other sites stay reachable, a store needs them;
    /// the cart, the payment and any clear-text address do not.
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

    /// Address the window itself may show.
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
    /// Like `Visible`, with nothing on screen.
    #[cfg(test)]
    AsUser,
    /// The user acts by themselves. The only mode where a "new window" link is followed, in the
    /// same window.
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

    /// The account has already been used on this computer. Otherwise, nobody is logged in to it.
    /// Error if the disk cannot tell.
    fn knows(&self, site: &'static Site, account: &AccountId) -> Result<bool, StoreError>;

    /// Erases the profile from disk. Does nothing if it does not exist.
    async fn erase(&self, site: &'static Site, account: &AccountId) -> Result<(), StoreError>;
}

/// A window. Dropping it closes everything, even if the caller is abandoned halfway.
#[async_trait]
pub(crate) trait Page: Send + Sync {
    /// Waits for loading to finish. Error if it never does.
    async fn goto(&self, url: Url) -> Result<(), StoreError>;
    /// Evaluates a synchronous expression. `Null` if the page did not answer.
    async fn eval(&self, js: String) -> Value;
    /// Completes when the user closes the window.
    async fn closed(&self);
    /// Google refused the login in this window.
    fn google_refused(&self) -> bool;
    /// Closes and waits for the actual destruction.
    async fn close(&mut self);
}

/// Sign that a claim is over on the store's side. Never a proof of ownership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    Message,
    Store,
}

/// Proof that the final click happened. Only obtained from [`Tab::final_click`].
#[derive(Debug)]
pub(crate) struct Clicked(());

/// Outcome of a gesture that is evaluated only once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gesture {
    Done,
    /// The page refused it, or was in no state to receive it: nothing was clicked.
    Refused,
    /// No answer in time. The script may have clicked, or may still do so: never try again, and
    /// read the result elsewhere.
    Unanswered,
}

pub(crate) struct Tab {
    page: Box<dyn Page>,
    site: &'static Site,
    patience: Duration,
    /// Failures are not explained in the log.
    quiet: bool,
    /// When the final click was attempted.
    clicked: OnceLock<Instant>,
    /// How the store showed that the claim was over.
    ended: OnceLock<End>,
    /// What the log received.
    #[cfg(test)]
    told: std::sync::Mutex<Vec<String>>,
}

/// Reading common to all pages.
#[derive(Debug, Deserialize)]
struct Envelope {
    protocol: String,
    host: String,
    status: u16,
    /// Cloudflare waiting page. It may end by itself; we only wait.
    interstitial: bool,
    captcha: bool,
    code: bool,
    /// Missing outside the store's host, or if the script failed.
    v: Option<Value>,
}

enum Seen {
    Value(Value),
    /// Nothing usable for now, and the error to return if that lasts.
    Pending(StoreError),
}

/// Tools available to every script.
pub(crate) const TOOLS: &str = r#"const shown = (e, min) => {
    const r = e.getBoundingClientRect();
    return r.width > min && r.height > min && r.bottom > 0 && r.right > 0
        && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
};
const text = e => (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
// `serde_json` sorts the fields, the page does not: the order must not matter.
const sorted = (_, v) => v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => a < b ? -1 : 1)) : v;
const same = (a, b) => JSON.stringify(a, sorted) === JSON.stringify(b, sorted);
"#;

/// `ARGS` always comes from `serde_json`: no value can break out of its string.
fn wrap(host: &str, args: &Value, body: &str) -> String {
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
if (location.origin !== 'https://{host}' || out.interstitial || out.captcha || out.code) return out;
if (document.readyState === 'loading') return out;
try {{ out.v = (() => {{ {body} }})() ?? null; }} catch {{}}
return out;
}})()"#
    )
}

/// Wrapper for an asynchronous script. WebView2 does not await promises: the result is left in the
/// page, then read back by [`POLL_JS`].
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

/// Look at a page that did not become ready. Counts, and names from the closed lists below. The
/// addresses returned are only compared with [`Site::pages`]: neither they nor any text is logged.
/// On a host that is not listed there, nothing is read at all.
pub(crate) const SURVEY_JS: &str = r#"
const out = {
    protocol: location.protocol, host: location.host, path: location.pathname,
    status: performance.getEntriesByType('navigation')[0]?.responseStatus ?? 0,
    loaded: document.readyState === 'complete',
};
if (!ARGS.hosts.includes(location.host)) return out;
const roots = [document];
for (const root of roots) for (const e of root.querySelectorAll('*')) if (e.shadowRoot) roots.push(e.shadowRoot);
const every = roots.flatMap(r => [...r.querySelectorAll('*')]);
const isCookie = e => !!e.closest('[id^="onetrust-"], [id*="cookie" i], [class*="cookie" i]');
const seen = every.filter(e => shown(e, 4));
const all = seen.filter(e => e.matches('button, [role=button], input[type=submit]'));
const controls = all.filter(e => !isCookie(e));
const frames = every.filter(e => e.localName === 'iframe' && shown(e, 60));
const LABELS = {
    'add to library': /ajouter à la bibliothèque|add to library/, 'add to account': /ajouter au compte|add to account/,
    order: /commande|acheter|payer|place order|buy/, get: /obtenir|^get$/,
    accept: /accept/, continue: /continue|suivant|^next$/, retry: /réessayer|try again/,
    'log in': /connecter|connexion|sign in|log in/,
};
// Long lines are legal texts: the usual Epic notice names the age and the EULA on every order.
const lines = (document.body?.innerText ?? '').split('\n').map(l => l.trim().toLowerCase()).filter(l => l && l.length < 120);
const TOPICS = {
    age: /date de naissance|vérif\S* (?:de |votre |l['’])+âge|réservé aux adultes|contenu (?:pour adultes|sensible)|date of birth/,
    licence: /contrat de licence|cluf|license agreement/, 'parental control': /contrôle parental|code (?:pin|parental)|parental control/,
    'two factors': /deux facteurs|double authentification|two-factor/,
    region: /(?:région|pays|region|country)(?!\p{L}).*(?:disponible|available)|(?:disponible|available).*(?:région|pays|region|country)(?!\p{L})/u,
    owned: /déjà|dans la bibliothèque|already/, free: /^(?:gratuit|free)/,
    error: /erreur|problème|échec|indisponible|error|went wrong/,
    'security check': /enquête de sécurité|encore une étape|security check|one more step/,
    processing: /traitement|en cours|patiente|processing/, thanks: /^merci|^thank/,
};
const label = e => (text(e) || e.value || '').toLowerCase();
const named = (list, texts) => Object.keys(list).filter(k => texts.some(t => list[k].test(t)));
// Controls showing an address, masked or not. A guess, to compare with the real page: an account
// shown by its name alone is not counted.
const rows = seen.filter(e => e.matches('button, [role=button], a') && /\S@\S/.test(text(e))).length;
const calls = performance.getEntriesByType('resource').filter(e => ['fetch', 'xmlhttprequest'].includes(e.initiatorType));
out.seen = {
    controls: controls.length,
    disabled: controls.filter(e => e.disabled || e.getAttribute('aria-disabled') === 'true').length,
    labels: named(LABELS, controls.map(label)),
    topics: named(TOPICS, lines),
    unticked: every.filter(e => e.matches('input[type=checkbox], [role=checkbox]') && !e.checked && e.getAttribute('aria-checked') !== 'true').length,
    fields: seen.filter(e => e.matches('input:not([type=hidden]):not([type=checkbox]):not([type=radio]):not([type=submit]), select, [role=combobox]')).length,
    passwords: seen.filter(e => e.matches('input[type=password]')).length,
    dialogs: seen.filter(e => e.matches('dialog[open], [role=dialog], [role=alertdialog], [aria-modal=true]') && !isCookie(e)).length,
    banner: all.some(isCookie),
    captcha: frames.some(f => /^https:\/\/[^\/]*(?:hcaptcha\.com|recaptcha\.net|challenges\.cloudflare\.com|arkoselabs\.com)\//.test(f.src) || /\/recaptcha\//.test(f.src)) || (typeof window._cf_chl_opt !== 'undefined' && !document.querySelector('main')),
    code: seen.some(e => e.matches('input[autocomplete="one-time-code"]')),
    frames: frames.map(f => { try { const u = new URL(f.src, location.href); return [u.host, u.pathname]; } catch { return ['', '']; } }),
    busy: seen.filter(e => e.matches('[role=progressbar], [aria-busy=true], progress')).length,
    // Finished requests only. A status hidden by another site counts as zero, hence as not refused.
    requests: calls.length, refused: calls.filter(c => c.responseStatus >= 400).length,
    rows, lines: lines.length,
};
return out;"#;

/// Answer of [`SURVEY_JS`].
#[derive(Debug, Deserialize)]
struct Survey {
    protocol: String,
    host: String,
    path: String,
    status: u16,
    loaded: bool,
    seen: Option<Shape>,
}

#[derive(Debug, Deserialize)]
struct Shape {
    controls: u32,
    disabled: u32,
    labels: Vec<String>,
    topics: Vec<String>,
    unticked: u32,
    fields: u32,
    passwords: u32,
    dialogs: u32,
    banner: bool,
    captcha: bool,
    code: bool,
    frames: Vec<(String, String)>,
    busy: u32,
    requests: u32,
    refused: u32,
    rows: u32,
    lines: u32,
}

impl Survey {
    fn kind(&self, site: &Site) -> Kind {
        let shape = self.seen.as_ref();
        if self.protocol == "chrome-error:" || self.status >= 400 {
            Kind::Error
        } else if shape.is_some_and(|s| s.captcha) {
            Kind::Captcha
        } else if shape.is_some_and(|s| s.code) {
            Kind::Code
        } else {
            site.page(&self.host, &self.path).0
        }
    }

    /// Kinds of the frames on screen.
    fn frames(&self, site: &Site) -> Vec<Kind> {
        let shape = self.seen.iter();
        shape
            .flat_map(|s| &s.frames)
            .map(|(host, path)| site.page(host, path).0)
            .collect()
    }

    /// For the log: only numbers and words chosen here.
    fn told(&self, site: &Site) -> String {
        let yes = |b| if b { "yes" } else { "no" };
        let mut told = format!(
            "page {}, path {}, loaded {}",
            self.kind(site).word(),
            site.page(&self.host, &self.path).1,
            yes(self.loaded)
        );
        let Some(s) = &self.seen else {
            return format!("{told}, not a page of the store");
        };
        let frames: Vec<&str> = self.frames(site).into_iter().map(Kind::word).collect();
        told += &format!(
            ", {} buttons, {} disabled, {} dialogs, {} iframes {frames:?}, {} account rows, {} fields, \
             {} passwords, {} unticked, cookie banner {}, {} busy, {} requests, {} refused, {} short lines, labels {:?}, topics {:?}",
            s.controls,
            s.disabled,
            s.dialogs,
            frames.len(),
            s.rows,
            s.fields,
            s.passwords,
            s.unticked,
            yes(s.banner),
            s.busy,
            s.requests,
            s.refused,
            s.lines,
            s.labels,
            s.topics,
        );
        told
    }
}

/// What the successive reads of a page showed.
struct Watch {
    start: Instant,
    last: Option<Value>,
    reads: u32,
    changes: u32,
    /// The last read differed from the one before.
    moving: bool,
}

impl Watch {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            last: None,
            reads: 0,
            changes: 0,
            moving: false,
        }
    }

    fn note(&mut self, v: &Value) {
        self.reads += 1;
        self.moving = self.last.as_ref().is_some_and(|last| last != v);
        self.changes += u32::from(self.moving);
        self.last = Some(v.clone());
    }
}

pub(crate) const MARK_JS: &str = "window.__rzOld = true";
pub(crate) const MARKED_JS: &str = "window.__rzOld === true";
pub(crate) const POLL_JS: &str = "return window.__rz ?? null;";

fn interpret(host: &str, raw: Value) -> Result<Seen, StoreError> {
    let Ok(page) = serde_json::from_value::<Envelope>(raw) else {
        return Ok(Seen::Pending(StoreError::Network));
    };
    // WebView2 error page: host not found, connection lost, certificate refused.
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
    if page.host != host {
        // A detour through the login page sometimes renews the session without asking anything.
        return Ok(Seen::Pending(StoreError::Action(
            ActionReason::SessionExpired,
        )));
    }
    match page.status {
        500..=599 => return Err(StoreError::Network),
        403 | 429 => {
            return Err(StoreError::StoreChanged {
                what: "access refused by the store",
            });
        }
        _ => {}
    }
    Ok(match page.v {
        Some(v) => Seen::Value(v),
        None => Seen::Pending(StoreError::StoreChanged {
            what: "unreadable page",
        }),
    })
}

/// Status of an answer read by `get` in the page.
pub(crate) fn check_status(status: u16) -> Result<(), StoreError> {
    match status {
        200 => Ok(()),
        401 => Err(StoreError::Action(ActionReason::SessionExpired)),
        500..=599 => Err(StoreError::Network),
        _ => Err(StoreError::StoreChanged {
            what: "store answer",
        }),
    }
}

/// The store wants the account confirmed. The user is asked to log in: the login page is the one
/// that shows this choice, and no attempt is counted as failed.
const CONFIRM_ACCOUNT: StoreError = StoreError::Action(ActionReason::SessionExpired);

impl Tab {
    pub fn new(page: Box<dyn Page>, site: &'static Site, patience: Duration) -> Self {
        Self {
            page,
            site,
            patience,
            quiet: false,
            clicked: OnceLock::new(),
            ended: OnceLock::new(),
            #[cfg(test)]
            told: Default::default(),
        }
    }

    pub fn quiet(self) -> Self {
        Self {
            quiet: true,
            ..self
        }
    }

    #[cfg(test)]
    pub fn told(&self) -> Vec<String> {
        self.told.lock().unwrap().clone()
    }

    async fn survey(&self) -> Option<Survey> {
        let hosts: Vec<&str> = self.site.pages.iter().map(|(host, ..)| *host).collect();
        let args = json!({ "hosts": hosts });
        let js = format!("(() => {{\nconst ARGS = {args};\n{TOOLS}{SURVEY_JS}\n}})()");
        serde_json::from_value(self.page.eval(js).await).ok()
    }

    /// Writes in the log what the window shows at the end of a claim, before it closes, if the final
    /// click was attempted. Same rules as [`Tab::explain`]; reads once, never clicks.
    pub async fn tell_after_click(&self) {
        if let Some(at) = self.clicked.get() {
            let when = format!("{} s after the click", at.elapsed().as_secs());
            self.tell(&when).await;
        }
    }

    pub fn set_end(&self, end: End) {
        let _ = self.ended.set(end);
    }

    /// For the log, after a final click: a click whose end was seen, or not. Empty without a click.
    pub fn end(&self) -> &'static str {
        match (self.clicked.get(), self.ended.get()) {
            (None, _) => "",
            (_, Some(End::Message)) => ", end seen: message",
            (_, Some(End::Store)) => ", end seen: back to the store",
            (_, None) => ", end not seen",
        }
    }

    pub async fn tell(&self, when: &str) {
        let page = self.survey().await;
        let page = page.map_or("page not answering".into(), |s| s.told(self.site));
        tracing::info!(store = self.site.store.as_str(), "{when}: {page}");
        #[cfg(test)]
        self.told.lock().unwrap().push(format!("{when}: {page}"));
    }

    /// Writes in the log why a page did not become ready. Looks at it once, changes nothing.
    /// Returns the error to report: a page that shows the account choice has not changed, it waits
    /// for the user.
    async fn explain(
        &self,
        what: &str,
        watch: &Watch,
        facts: &str,
        error: StoreError,
    ) -> StoreError {
        if self.quiet {
            return error;
        }
        let page = self.survey().await;
        let choice = page.as_ref().is_some_and(|s| {
            s.kind(self.site) == Kind::AccountChoice
                || s.frames(self.site).contains(&Kind::AccountChoice)
        });
        let page = page.map_or("page not answering".into(), |s| s.told(self.site));
        let word = match error {
            StoreError::StoreChanged { .. } => "not found",
            StoreError::Network => "network",
            StoreError::Action(ActionReason::SessionExpired) => "outside the store",
            StoreError::Action(_) => "user needed",
            _ => "other",
        };
        let told = format!(
            "{what} not ready: {word} after {} s, {} reads, {} changes, still changing {}; \
             {facts}{page}",
            watch.start.elapsed().as_secs(),
            watch.reads,
            watch.changes,
            if watch.moving { "yes" } else { "no" },
        );
        tracing::warn!(store = self.site.store.as_str(), "{told}");
        #[cfg(test)]
        self.told.lock().unwrap().push(told);
        match error {
            StoreError::StoreChanged { .. } | StoreError::Network if choice => CONFIRM_ACCOUNT,
            error => error,
        }
    }

    /// Loads another page. The old one must never be read in its place: it is marked before, and
    /// the mark must be gone after.
    pub async fn goto(&self, url: Url) -> Result<(), StoreError> {
        if self.page.eval(MARK_JS.into()).await != Value::Bool(true) {
            return Err(StoreError::Internal("page not answering"));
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

    pub async fn close(mut self) {
        self.page.close().await;
    }

    async fn look_at(&self, host: &str, args: &Value, body: &str) -> Result<Seen, StoreError> {
        interpret(host, self.page.eval(wrap(host, args, body)).await)
    }

    /// Reads a page of another known host once. `None` if it has nothing usable to say.
    pub async fn glance_at<T: DeserializeOwned>(
        &self,
        host: &str,
        args: &Value,
        body: &str,
    ) -> Result<Option<T>, StoreError> {
        Ok(match self.look_at(host, args, body).await? {
            Seen::Value(v) => serde_json::from_value(v).ok(),
            Seen::Pending(_) => None,
        })
    }

    /// Known hosts of the store, each once.
    #[cfg(any(feature = "observe", test))]
    pub fn hosts(&self) -> Vec<&'static str> {
        let mut hosts: Vec<_> = self.site.pages.iter().map(|(host, ..)| *host).collect();
        hosts.sort_unstable();
        hosts.dedup();
        hosts
    }

    /// The page on screen, in the words of the log.
    #[cfg(any(feature = "observe", test))]
    pub async fn describe(&self) -> String {
        let page = self.survey().await;
        page.map_or("page not answering".into(), |s| s.told(self.site))
    }

    /// Kind of the page on screen. Error if it is up to the user: captcha, code or password.
    pub async fn whereabouts(&self) -> Result<Kind, StoreError> {
        let Some(page) = self.survey().await else {
            return Ok(Kind::Unknown);
        };
        match page.kind(self.site) {
            Kind::Captcha => Err(StoreError::Action(ActionReason::Captcha)),
            Kind::Code => Err(StoreError::Action(ActionReason::TwoFactor)),
            _ if page.seen.is_some_and(|s| s.passwords > 0) => Ok(Kind::Login),
            kind => Ok(kind),
        }
    }

    async fn look(&self, args: &Value, body: &str) -> Result<Seen, StoreError> {
        self.look_at(self.site.host, args, body).await
    }

    /// Reads the page again until `ready` is satisfied. `what` names the expected landmark.
    pub async fn read<T: DeserializeOwned>(
        &self,
        what: &'static str,
        args: Value,
        body: &str,
        ready: impl Fn(&T) -> bool + Send + Sync,
    ) -> Result<T, StoreError> {
        let mut watch = Watch::new();
        match self.wait(what, args, body, &ready, &mut watch).await {
            Err(e) => Err(self.explain(what, &watch, "", e).await),
            out => out,
        }
    }

    async fn wait<T: DeserializeOwned>(
        &self,
        what: &'static str,
        args: Value,
        body: &str,
        ready: &(impl Fn(&T) -> bool + Send + Sync),
        watch: &mut Watch,
    ) -> Result<T, StoreError> {
        let until = Instant::now() + self.patience;
        loop {
            let seen = self.look(&args, body).await?;
            if let Seen::Value(v) = &seen {
                watch.note(v);
            }
            let late = match seen {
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

    /// Like [`Tab::read`], but waits for two identical reads: a page that is filling in shows
    /// default states first.
    pub async fn read_steady<T: DeserializeOwned + PartialEq + Send + Sync>(
        &self,
        what: &'static str,
        args: Value,
        body: &str,
        ready: impl Fn(&T) -> bool + Send + Sync,
    ) -> Result<T, StoreError> {
        self.settle(what, args, body, ready, |_| String::new())
            .await
    }

    /// Like [`Tab::read_steady`]. On failure, `facts` describes the last reading for the log:
    /// numbers and constant words, never any page text.
    pub async fn settle<T: DeserializeOwned + PartialEq + Send + Sync>(
        &self,
        what: &'static str,
        args: Value,
        body: &str,
        ready: impl Fn(&T) -> bool + Send + Sync,
        facts: fn(&T) -> String,
    ) -> Result<T, StoreError> {
        let mut watch = Watch::new();
        let error = match self.steady(what, args, body, &ready, &mut watch).await {
            Err(e) => e,
            out => return out,
        };
        let last = watch.last.clone();
        let mut told = last
            .and_then(|v| serde_json::from_value(v).ok())
            .map_or(String::new(), |last| facts(&last));
        if !told.is_empty() {
            told += "; ";
        }
        Err(self.explain(what, &watch, &told, error).await)
    }

    async fn steady<T: DeserializeOwned + PartialEq + Send + Sync>(
        &self,
        what: &'static str,
        args: Value,
        body: &str,
        ready: &(impl Fn(&T) -> bool + Send + Sync),
        watch: &mut Watch,
    ) -> Result<T, StoreError> {
        let until = Instant::now() + self.patience;
        let mut last = self.wait(what, args.clone(), body, ready, watch).await?;
        loop {
            sleep(STEADY).await;
            let next = self.wait(what, args.clone(), body, ready, watch).await?;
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

    /// Requires the language before any text is read. Otherwise loads `again`, only once, which
    /// asks the site for it; the account is never changed. True if the page was reloaded.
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
            tracing::warn!(expected = ?language.codes, "{}", language.what);
            return Err(e);
        }
        tracing::info!(
            language = ?language.codes,
            "page requested again in the expected language"
        );
        Ok(true)
    }

    /// Runs an asynchronous script, which can use `get(url)`.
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

    /// Final click. `body` checks the page again and clicks within the same script turn, then
    /// returns `true`; it returns `false` without clicking if the page changed since the proof.
    ///
    /// Evaluated only once. A lost answer counts as a click: `owns` will conclude.
    pub async fn final_click(
        &self,
        args: Value,
        body: &str,
        permit: FinalClickPermit,
    ) -> Result<Clicked, StoreError> {
        let _consumed = permit;
        let _ = self.clicked.set(Instant::now());
        let raw = self.page.eval(wrap(self.site.host, &args, body)).await;
        if raw.is_null() {
            return Ok(Clicked(()));
        }
        match interpret(self.site.host, raw)? {
            Seen::Value(Value::Bool(true)) => Ok(Clicked(())),
            Seen::Pending(e @ StoreError::Action(_)) => Err(e),
            Seen::Value(_) | Seen::Pending(_) => Err(StoreError::StoreChanged {
                what: "page changed before the click",
            }),
        }
    }

    /// Lets the request leave. Only a captcha or a 2FA is worth reporting: everything else will be
    /// read in the library.
    pub async fn after_click(&self, clicked: &Clicked, done: &str) -> Result<(), StoreError> {
        let until = Instant::now() + AFTER_CLICK;
        while Instant::now() < until {
            sleep(POLL).await;
            if self.after::<bool>(clicked, done).await? == Some(true) {
                self.set_end(End::Message);
                break;
            }
        }
        Ok(())
    }

    /// Reads the page after the click. `None` if it has nothing useful to say; only captcha and 2FA
    /// are reported.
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

    /// Accepts a text already recognised, as a continuation of the authorised click. Evaluated
    /// once.
    pub async fn accept(
        &self,
        _: &Clicked,
        args: Value,
        body: &str,
    ) -> Result<Gesture, StoreError> {
        match self.act(args, body).await {
            // Same as `after`: a failure says nothing about the claim already requested.
            Err(e) if !matches!(e, StoreError::Action(_)) => Ok(Gesture::Refused),
            out => out,
        }
    }

    /// Gesture unrelated to a claim, evaluated only once.
    pub async fn act(&self, args: Value, body: &str) -> Result<Gesture, StoreError> {
        self.act_at(self.site.host, &args, body).await
    }

    /// Like [`Tab::act`], on another known host of the store.
    pub async fn act_at(
        &self,
        host: &str,
        args: &Value,
        body: &str,
    ) -> Result<Gesture, StoreError> {
        let raw = self.page.eval(wrap(host, args, body)).await;
        if raw.is_null() {
            return Ok(Gesture::Unanswered);
        }
        Ok(match interpret(host, raw)? {
            Seen::Value(Value::Bool(true)) => Gesture::Done,
            _ => Gesture::Refused,
        })
    }
}
