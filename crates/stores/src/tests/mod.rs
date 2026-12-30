//! A fake page in place of WebView2. Each connector script gets a prepared answer, minimal and
//! without personal data; clicks and windows are counted.

mod common;
mod epic;
mod gog;
mod real;
mod steam;

use crate::{
    shop::{Connector, Shop},
    tab::{Browser, MARK_JS, MARKED_JS, POLL_JS, Page, SURVEY_JS, Site, View},
};
use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use razzia_contracts::{offer::*, proof::FreeProof, store::*};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};
use url::Url;

#[derive(Clone)]
pub(crate) enum Reply {
    /// The script returned this value.
    Value(Value),
    /// The whole page is in this state: captcha, network error, another host.
    Page(Value),
    /// `fetch` failed in the page.
    Offline,
    /// No answer.
    Silence,
}

#[derive(Default)]
pub(crate) struct World {
    replies: HashMap<&'static str, VecDeque<Reply>>,
    /// Replaces every answer.
    everywhere: Option<Reply>,
    pending: Value,
    /// Successive answers to the surveys; the last one repeats, none means no answer.
    pub survey: VecDeque<Value>,
    pub surveys: usize,
    evals: Vec<String>,
    pub visited: Vec<String>,
    pub open: usize,
    pub opened: usize,
    pub shown: usize,
    pub erased: usize,
    /// Navigation fails without leaving the previous page.
    pub stuck: bool,
    marked: bool,
    /// Script whose every answer is slow.
    pub slow: Option<(&'static str, std::time::Duration)>,
    pub user_closes: bool,
    pub google_refused: bool,
    /// No profile on disk.
    pub unknown: bool,
    /// Profiles folder unreadable.
    pub unreadable: bool,
}

pub(crate) type Shared = Arc<Mutex<World>>;

struct FakeBrowser(Shared);

struct FakePage {
    world: Shared,
    host: &'static str,
}

impl Drop for FakePage {
    fn drop(&mut self) {
        self.world.lock().unwrap().open -= 1;
    }
}

fn envelope(host: &str, v: Value) -> Value {
    json!({
        "protocol": "https:", "host": host, "status": 200,
        "interstitial": false, "captcha": false, "code": false, "v": v,
    })
}

/// Page state that differs from normal, for example `{"captcha": true}`.
pub(crate) fn page(host: &str, changes: Value) -> Reply {
    let mut page = envelope(host, Value::Null);
    for (key, value) in changes.as_object().unwrap() {
        page[key] = value.clone();
    }
    Reply::Page(page)
}

#[async_trait]
impl Browser for FakeBrowser {
    async fn open(
        &self,
        site: &'static Site,
        _: &AccountId,
        url: Url,
        view: View,
    ) -> Result<Box<dyn Page>, StoreError> {
        let mut world = self.0.lock().unwrap();
        world.open += 1;
        world.opened += 1;
        world.shown += usize::from(view == View::Visible);
        world.visited.push(url.into());
        Ok(Box::new(FakePage {
            world: self.0.clone(),
            host: site.host,
        }))
    }

    fn knows(&self, _: &'static Site, _: &AccountId) -> Result<bool, StoreError> {
        let world = self.0.lock().unwrap();
        if world.unreadable {
            return Err(StoreError::Internal("profile folder unreadable"));
        }
        Ok(!world.unknown)
    }

    async fn erase(&self, _: &'static Site, _: &AccountId) -> Result<(), StoreError> {
        self.0.lock().unwrap().erased += 1;
        Ok(())
    }
}

#[async_trait]
impl Page for FakePage {
    async fn goto(&self, url: Url) -> Result<(), StoreError> {
        let mut world = self.world.lock().unwrap();
        world.visited.push(url.into());
        world.marked &= world.stuck;
        Ok(())
    }

    async fn eval(&self, js: String) -> Value {
        let wait = self
            .world
            .lock()
            .unwrap()
            .slow
            .map(|(script, wait)| (js.contains(script), wait));
        if let Some((true, wait)) = wait {
            tokio::time::sleep(wait).await;
        }
        let mut world = self.world.lock().unwrap();
        if js == MARK_JS {
            world.marked = true;
            return json!(true);
        }
        if js == MARKED_JS {
            return json!(world.marked);
        }
        let started = js.contains("window.__rz = {};");
        if js.contains(POLL_JS) {
            return envelope(self.host, world.pending.clone());
        }
        // The survey of a failed page: only the log would use it.
        if js.contains(SURVEY_JS) {
            world.surveys += 1;
            return if world.survey.len() > 1 {
                world.survey.pop_front().unwrap()
            } else {
                world.survey.front().cloned().unwrap_or_default()
            };
        }
        world.evals.push(js.clone());
        let reply = match &world.everywhere {
            Some(reply) => reply.clone(),
            None => {
                let queue = world
                    .replies
                    .iter_mut()
                    .find(|(script, _)| js.contains(**script))
                    .map(|(_, queue)| queue)
                    .expect("script without a prepared answer");
                // The last answer repeats.
                if queue.len() > 1 {
                    queue.pop_front().unwrap()
                } else {
                    queue[0].clone()
                }
            }
        };
        match reply {
            Reply::Page(page) => page,
            Reply::Silence => Value::Null,
            Reply::Value(v) if started => {
                world.pending = json!({ "v": v });
                envelope(self.host, json!(true))
            }
            Reply::Offline => {
                world.pending = json!({ "error": "network" });
                envelope(self.host, json!(true))
            }
            Reply::Value(v) => envelope(self.host, v),
        }
    }

    async fn closed(&self) {
        if !self.world.lock().unwrap().user_closes {
            std::future::pending::<()>().await;
        }
    }

    fn google_refused(&self) -> bool {
        self.world.lock().unwrap().google_refused
    }

    async fn close(&mut self) {}
}

pub(crate) struct Bench<C> {
    pub world: Shared,
    pub shop: Shop<C>,
    pub guard: TestGuard,
}

impl<C: Connector> Bench<C> {
    pub fn new(connector: C) -> Self {
        let world = Shared::default();
        Self {
            shop: Shop::new(Arc::new(FakeBrowser(world.clone())), connector),
            world,
            guard: TestGuard::default(),
        }
    }

    pub fn set(&self, script: &'static str, replies: impl IntoIterator<Item = Reply>) {
        let queue = replies.into_iter().collect();
        self.world.lock().unwrap().replies.insert(script, queue);
    }

    pub fn value(&self, script: &'static str, v: Value) {
        self.set(script, [Reply::Value(v)]);
    }

    pub fn everywhere(&self, reply: Reply) {
        self.world.lock().unwrap().everywhere = Some(reply);
    }

    pub fn count(&self, script: &str) -> usize {
        let world = self.world.lock().unwrap();
        world.evals.iter().filter(|js| js.contains(script)).count()
    }

    pub fn visited(&self) -> Vec<String> {
        self.world.lock().unwrap().visited.clone()
    }

    pub fn assert_closed(&self) {
        let world = self.world.lock().unwrap();
        assert!(world.opened > 0, "no page opened");
        assert_eq!(world.open, 0, "page left open");
    }

    pub async fn claim(&self, offer: &Offer) -> Result<ClaimOutcome, StoreError> {
        let out = self
            .shop
            .claim(&AccountId::default(), offer, &self.guard)
            .await;
        self.assert_closed();
        out
    }
}

/// Decides like the `core` guard: `FreeProof::verify`, then the dry run.
#[derive(Default)]
pub(crate) struct TestGuard {
    pub dry_run: bool,
    pub refuse_recovery: bool,
    pub proofs: Mutex<Vec<FreeProof>>,
    pub recovery: Mutex<Vec<RecoveryData>>,
    pub offer: Mutex<Option<Offer>>,
}

#[async_trait]
impl ClaimGuard for TestGuard {
    async fn authorize_final_click(&self, proof: &FreeProof) -> Result<FinalClickPermit, Refusal> {
        self.proofs.lock().unwrap().push(proof.clone());
        let offer = self.offer.lock().unwrap();
        let offer = offer.as_ref().expect("offer of the guard");
        proof.verify(offer, Utc::now()).map_err(Refusal::NotFree)?;
        if self.dry_run {
            return Err(Refusal::DryRun);
        }
        Ok(FinalClickPermit::after_commit())
    }

    async fn save_recovery(&self, data: &RecoveryData) -> Result<(), Refusal> {
        if self.refuse_recovery {
            return Err(Refusal::NotRecorded);
        }
        self.recovery.lock().unwrap().push(data.clone());
        Ok(())
    }
}

pub(crate) fn later() -> DateTime<Utc> {
    Utc::now() + TimeDelta::days(1)
}

pub(crate) fn offer(store: StoreId, product_ref: &str) -> Offer {
    Offer {
        id: OfferId::new(store, product_ref),
        store,
        kind: OfferKind::Game,
        title: "Jeu".into(),
        product_ref: product_ref.into(),
        claim_ref: None,
        page_url: "https://example.test/".into(),
        cover_url: None,
        original_price: None,
        starts_at: None,
        ends_at: Some(later()),
        sources: vec![],
        base_game: None,
    }
}
