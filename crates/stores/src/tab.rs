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
use serde_json::Value;
use std::time::Duration;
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
fn wrap(site: &Site, args: &Value, body: &str) -> String {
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
}})()"#,
        host = site.host,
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

pub(crate) const MARK_JS: &str = "window.__rzOld = true";
pub(crate) const MARKED_JS: &str = "window.__rzOld === true";
pub(crate) const POLL_JS: &str = "return window.__rz ?? null;";

fn interpret(site: &Site, raw: Value) -> Result<Seen, StoreError> {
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
    if page.host != site.host {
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

impl Tab {
    pub fn new(page: Box<dyn Page>, site: &'static Site, patience: Duration) -> Self {
        Self {
            page,
            site,
            patience,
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

    async fn look(&self, args: &Value, body: &str) -> Result<Seen, StoreError> {
        interpret(self.site, self.page.eval(wrap(self.site, args, body)).await)
    }

    /// Reads the page again until `ready` is satisfied. `what` names the expected landmark.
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

    /// Like [`Tab::read`], but waits for two identical reads: a page that is filling in shows
    /// default states first.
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

    /// Reads the page once, for the log. `None` if it has nothing usable to say.
    pub async fn glance<T: DeserializeOwned>(&self, body: &str) -> Option<T> {
        match self.look(&Value::Null, body).await {
            Ok(Seen::Value(v)) => serde_json::from_value(v).ok(),
            _ => None,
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
        let raw = self.page.eval(wrap(self.site, &args, body)).await;
        if raw.is_null() {
            return Ok(Clicked(()));
        }
        match interpret(self.site, raw)? {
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
        let raw = self.page.eval(wrap(self.site, &args, body)).await;
        if raw.is_null() {
            return Ok(Gesture::Unanswered);
        }
        Ok(match interpret(self.site, raw)? {
            Seen::Value(Value::Bool(true)) => Gesture::Done,
            _ => Gesture::Refused,
        })
    }
}
