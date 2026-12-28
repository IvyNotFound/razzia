//! Scénarios complets sur réponses enregistrées. Aucun accès au réseau : une adresse non
//! prévue répond comme une page introuvable.

use crate::{
    HttpDiscovery, details, epic, epic_catalog, gamerpower, gog,
    http::{Fetch, FetchError, Reply},
    steam,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use razzia_contracts::{
    api::{GameDetails, Trailer},
    offer::{BaseGame, FailureReason, Genre, Offer, OfferId, OfferKind, SourceId, StoreId},
    store::{Confirmation, Discovery, DiscoveryReport, SourceFailure, StoreError},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

const EPIC: &str = include_str!("../tests/fixtures/epic_feed.json");
const GOG_PAGE: &str = include_str!("../tests/fixtures/gog_page.json");
const GOG_GIVEAWAY: &str = include_str!("../tests/fixtures/gog_giveaway.json");
const STEAM_SEARCH: &str = include_str!("../tests/fixtures/steam_search.json");
const STEAM_ITEMS: &str = include_str!("../tests/fixtures/steam_items.json");
const STEAM_PARENTS: &str = include_str!("../tests/fixtures/steam_parents.json");
const EPIC_PRODUCTS: &str = include_str!("../tests/fixtures/epic_products.json");
const GAMERPOWER: &str = include_str!("../tests/fixtures/gamerpower.json");

const GOG_SECTION: &str = "5fc1d634-cb15-4288-a390-3d4da7d981b6";
/// Jeux de base des trois DLC, dans l'ordre de la requête.
const PARENTS: [&str; 3] = ["24010", "2424420", "4678800"];
const MONUMENT: &str = "monument-valley-3-e8f642";

fn now() -> DateTime<Utc> {
    "2026-12-27T18:33:00Z".parse().unwrap()
}

fn parse(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

#[derive(Default)]
struct FakeWeb {
    replies: Mutex<HashMap<String, Result<Reply, FetchError>>>,
    calls: Mutex<Vec<String>>,
}

#[async_trait]
impl Fetch for Arc<FakeWeb> {
    async fn get(&self, url: &str) -> Result<Reply, FetchError> {
        self.calls.lock().unwrap().push(url.to_owned());
        let known = self.replies.lock().unwrap().get(url).cloned();
        known.unwrap_or(Err(FetchError::Missing))
    }
}

impl FakeWeb {
    /// Rien en ligne : chaque source répond, sans aucune offre.
    fn empty() -> Arc<Self> {
        let web = Arc::new(Self::default());
        web.json(epic::FEED_URL, &epic_feed(vec![]))
            .json(gog::PAGE_URL, &json!({ "sections": [] }))
            .json(
                &steam::search_url(),
                &json!({ "response": { "metadata": { "total_matching_records": 0 } } }),
            )
            .json(&all_signals(), &json!({ "status": 0 }));
        web
    }

    /// Les réponses du 27 décembre 2026.
    fn recorded() -> Arc<Self> {
        let web = Arc::new(Self::default());
        web.text(epic::FEED_URL, EPIC)
            .text(gog::PAGE_URL, GOG_PAGE)
            .text(&gog::section_url(GOG_SECTION), GOG_GIVEAWAY)
            .text(&steam::search_url(), STEAM_SEARCH)
            .text(&steam::items_url(&PARENTS), STEAM_PARENTS)
            .text(&all_signals(), GAMERPOWER)
            .link(
                "monument-valley-3-epic-games-giveaway",
                "https://store.epicgames.com/p/monument-valley-3-e8f642",
            )
            .link(
                "together-after-dark-epic-games-giveaway",
                "https://store.epicgames.com/en-US/p/together-after-dark-fa0ce0",
            )
            .link(
                "memoria-gog-giveaway",
                "https://www.gog.com/en/game/memoria",
            );
        web
    }

    fn reply(self: &Arc<Self>, url: &str, reply: Result<Reply, FetchError>) -> &Arc<Self> {
        self.replies.lock().unwrap().insert(url.to_owned(), reply);
        self
    }

    fn text(self: &Arc<Self>, url: &str, body: &str) -> &Arc<Self> {
        self.reply(url, Ok(Reply::Body(body.into())))
    }

    fn json(self: &Arc<Self>, url: &str, body: &Value) -> &Arc<Self> {
        self.text(url, &body.to_string())
    }

    fn link(self: &Arc<Self>, name: &str, target: &str) -> &Arc<Self> {
        self.reply(&open_link(name), Ok(Reply::Redirect(target.into())))
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

fn all_signals() -> String {
    gamerpower::list_url(&StoreId::ALL)
}

fn open_link(name: &str) -> String {
    format!("https://www.gamerpower.com/open/{name}")
}

async fn discover(web: &Arc<FakeWeb>) -> DiscoveryReport {
    discovery(web).discover(now(), &StoreId::ALL).await
}

fn discovery(web: &Arc<FakeWeb>) -> HttpDiscovery {
    HttpDiscovery {
        http: Box::new(web.clone()),
    }
}

async fn confirm(web: &Arc<FakeWeb>, offer: &Offer) -> Result<Confirmation, StoreError> {
    discovery(web).confirm(offer, now()).await
}

fn ids(report: &DiscoveryReport) -> Vec<&str> {
    report.offers.iter().map(|o| o.id.0.as_str()).collect()
}

fn failure(source: SourceId, reason: FailureReason) -> Vec<SourceFailure> {
    vec![SourceFailure { source, reason }]
}

fn epic_feed(elements: Vec<Value>) -> Value {
    json!({ "data": { "Catalog": { "searchStore": { "elements": elements } } } })
}

/// Emplacement réel de Monument Valley 3, modifié.
fn epic_element(edit: impl FnOnce(&mut Value)) -> Value {
    let mut element = parse(EPIC)["data"]["Catalog"]["searchStore"]["elements"][0].take();
    edit(&mut element);
    element
}

/// Semaine ordinaire : un vrai produit, avec son prix et sa page dans `offerMappings`.
fn epic_weekly(edit: impl FnOnce(&mut Value)) -> Value {
    epic_element(|e| {
        e["title"] = json!("Jeu de la semaine");
        e["id"] = json!("0123456789abcdef0123456789abcdef");
        e["namespace"] = json!("fedcba9876543210fedcba9876543210");
        e["offerType"] = json!("BASE_GAME");
        e["isCodeRedemptionOnly"] = json!(false);
        e["productSlug"] = Value::Null;
        e["offerMappings"] =
            json!([{ "pageSlug": "jeu-de-la-semaine-1a2b3c", "pageType": "productHome" }]);
        e["price"]["totalPrice"]["originalPrice"] = json!(1999);
        edit(e);
    })
}

/// Fiche réelle : 0, DLC à garder ; 1, Train Simulator Classic ; 2, Team Fortress 2 ; 3, inconnu.
fn steam_item(index: usize) -> Value {
    parse(STEAM_ITEMS)["response"]["store_items"][index].take()
}

/// Le DLC réel à garder, renuméroté et présenté comme un jeu, puis modifié.
fn steam_gift(edit: impl FnOnce(&mut Value)) -> Value {
    let mut item = steam_item(0);
    item["id"] = json!(4242);
    item["appid"] = json!(4242);
    item["type"] = json!(0);
    edit(&mut item);
    item
}

fn steam_found(items: &[Value]) -> Value {
    json!({ "response": {
        "metadata": { "total_matching_records": items.len() },
        "store_items": items,
    } })
}

fn steam_items(items: &[Value]) -> Value {
    json!({ "response": { "store_items": items } })
}

/// Même fiche dans la recherche et à la confirmation.
fn with_steam(item: &Value) -> Arc<FakeWeb> {
    let web = FakeWeb::empty();
    let items = std::slice::from_ref(item);
    web.json(&steam::search_url(), &steam_found(items))
        .json(&steam::items_url(&["4242"]), &steam_items(items));
    web
}

async fn steam_offer() -> Offer {
    let web = with_steam(&steam_gift(|_| ()));
    discover(&web).await.offers.swap_remove(0)
}

fn with_gog(edit: impl FnOnce(&mut Value)) -> Arc<FakeWeb> {
    let web = FakeWeb::empty();
    let mut section = parse(GOG_GIVEAWAY);
    edit(&mut section["properties"]);
    web.text(gog::PAGE_URL, GOG_PAGE)
        .json(&gog::section_url(GOG_SECTION), &section);
    web
}

/// Une seule entrée GamerPower, réelle puis modifiée, menant à `target`.
fn with_signal(target: &str, edit: impl FnOnce(&mut Value)) -> Arc<FakeWeb> {
    let web = FakeWeb::empty();
    let mut entry = parse(GAMERPOWER)[1].take();
    entry["open_giveaway_url"] = json!(open_link("x"));
    edit(&mut entry);
    web.json(&all_signals(), &json!([entry])).link("x", target);
    web
}

// --- Journée réelle -----------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn recorded_day_gives_only_products_to_keep() {
    let web = FakeWeb::recorded();
    let report = discover(&web).await;
    assert_eq!(report.failures, vec![]);
    // Ni Train Simulator Classic, ni la clé, ni la bêta, ni le jeu mobile.
    assert_eq!(
        ids(&report),
        [
            "epic:monument-valley-3-e8f642",
            "epic:holidaysale-mysterygame13-2026",
            "gog:1207659803",
            "steam:222621",
            "steam:4680240",
            "steam:5557680",
            "epic:together-after-dark-fa0ce0",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn same_game_seen_twice_is_one_offer_with_two_sources() {
    let report = discover(&FakeWeb::recorded()).await;
    let sources = |id: &str| {
        let offer = report.offers.iter().find(|o| o.id.0 == id).unwrap();
        offer.sources.clone()
    };
    assert_eq!(
        sources("epic:monument-valley-3-e8f642"),
        [SourceId::EpicFeed, SourceId::GamerPower]
    );
    assert_eq!(
        sources("gog:1207659803"),
        [SourceId::GogSections, SourceId::GamerPower]
    );
}

#[tokio::test(start_paused = true)]
async fn only_known_hosts_are_contacted() {
    let web = FakeWeb::recorded();
    discover(&web).await;
    for url in web.calls() {
        assert!(
            [
                EPIC_HOST,
                GOG_HOST,
                STEAM_HOST,
                "https://www.gamerpower.com/",
                // Le catalogue seulement, jamais les pages.
                "https://store.epicgames.com/graphql?",
            ]
            .iter()
            .any(|host| url.starts_with(host)),
            "{url}"
        );
    }
}

// --- Boutiques actives ----------------------------------------------------------------------

/// Hôtes et liens GamerPower contactés quand seules `stores` sont actives.
async fn contacted(stores: &[StoreId]) -> (DiscoveryReport, Vec<String>) {
    let web = FakeWeb::recorded();
    // La vraie API filtre ; ici elle renvoie tout, pour prouver que le filtre local suffit.
    web.text(&gamerpower::list_url(stores), GAMERPOWER);
    let report = discovery(&web).discover(now(), stores).await;
    (report, web.calls())
}

const EPIC_HOST: &str = "https://store-site-backend-static.ak.epicgames.com/";
const GOG_HOST: &str = "https://sections.gog.com/";
const STEAM_HOST: &str = "https://api.steampowered.com/";

#[tokio::test(start_paused = true)]
async fn no_active_store_means_no_request() {
    let (report, calls) = contacted(&[]).await;
    assert_eq!(report, DiscoveryReport::default());
    assert_eq!(calls, Vec::<String>::new());
}

#[tokio::test(start_paused = true)]
async fn an_inactive_store_and_its_signals_are_left_alone() {
    let links = [
        (StoreId::Epic, "monument-valley-3-epic-games-giveaway"),
        (StoreId::Epic, "together-after-dark-epic-games-giveaway"),
        (StoreId::Gog, "memoria-gog-giveaway"),
    ];
    let hosts = [
        (StoreId::Epic, EPIC_HOST),
        (StoreId::Gog, GOG_HOST),
        (StoreId::Steam, STEAM_HOST),
    ];
    let subsets: [&[StoreId]; 6] = [
        &[StoreId::Epic],
        &[StoreId::Gog],
        &[StoreId::Steam],
        &[StoreId::Gog, StoreId::Epic],
        &[StoreId::Epic, StoreId::Steam],
        &[StoreId::Gog, StoreId::Steam],
    ];
    for stores in subsets {
        let (report, calls) = contacted(stores).await;
        assert_eq!(report.failures, vec![], "{stores:?}");
        assert!(report.offers.iter().all(|o| stores.contains(&o.store)));
        for (store, host) in hosts {
            let asked = calls.iter().any(|u| u.starts_with(host));
            assert_eq!(asked, stores.contains(&store), "{stores:?} {host}");
        }
        for (store, name) in links {
            let resolved = calls.contains(&open_link(name));
            assert_eq!(resolved, stores.contains(&store), "{stores:?} {name}");
        }
        assert!(calls.contains(&gamerpower::list_url(stores)));
    }
}

#[tokio::test(start_paused = true)]
async fn a_shared_signal_never_leads_to_an_inactive_store() {
    let web = with_signal("https://store.steampowered.com/app/4242/Jeu/", |e| {
        e["platforms"] = json!("PC, Steam, Epic Games Store");
    });
    let list = web.replies.lock().unwrap()[&all_signals()].clone();
    let stores = [StoreId::Epic];
    web.reply(&gamerpower::list_url(&stores), list);
    let report = discovery(&web).discover(now(), &stores).await;
    assert_eq!(report, DiscoveryReport::default());
    assert!(!web.calls().iter().any(|u| u.starts_with(STEAM_HOST)));
}

#[test]
fn the_signal_list_is_limited_to_active_stores() {
    let url = gamerpower::list_url(&[StoreId::Steam, StoreId::Epic]);
    assert_eq!(
        url,
        "https://www.gamerpower.com/api/filter?platform=epic-games-store.steam&type=game"
    );
}

// --- Epic -----------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn epic_holiday_slot_needs_the_product_page() {
    let web = FakeWeb::recorded();
    let offer = discover(&web).await.offers.swap_remove(0);
    assert_eq!(offer.kind, OfferKind::Game);
    assert_eq!(offer.product_ref, MONUMENT);
    assert_eq!(
        offer.page_url,
        "https://store.epicgames.com/p/monument-valley-3-e8f642"
    );
    // Les identifiants de l'emplacement ne sont pas ceux du jeu, et son prix ne prouve rien.
    assert_eq!(offer.claim_ref, None);
    assert_eq!(offer.original_price, None);
    assert_eq!(offer.ends_at, Some("2026-12-28T16:00:00Z".parse().unwrap()));
    assert_eq!(
        confirm(&web, &offer).await,
        Ok(Confirmation::NeedsStorePage)
    );
}

#[tokio::test(start_paused = true)]
async fn epic_mystery_game_is_shown_but_never_confirmed() {
    let web = FakeWeb::recorded();
    let offer = discover(&web).await.offers.swap_remove(1);
    assert_eq!(offer.kind, OfferKind::Mystery);
    assert_eq!(offer.page_url, "https://store.epicgames.com/free-games");
    assert!(!offer.is_live(now()));
    assert_eq!(
        discovery(&web)
            .confirm(&offer, "2026-12-28T17:00:00Z".parse().unwrap())
            .await,
        Ok(Confirmation::Rejected(FailureReason::Unavailable))
    );
}

#[tokio::test(start_paused = true)]
async fn epic_mystery_game_with_a_slug_stays_a_mystery() {
    let web = FakeWeb::empty();
    let slot = epic_element(|e| e["title"] = json!("Mystery Game 12 - Holiday Sale 2026"));
    web.json(epic::FEED_URL, &epic_feed(vec![slot]));
    let report = discover(&web).await;
    assert_eq!(ids(&report), ["epic:holidaysale-mysterygame12-2026"]);
    assert_eq!(report.offers[0].kind, OfferKind::Mystery);
}

#[tokio::test(start_paused = true)]
async fn epic_regular_game_is_confirmed_with_its_ids() {
    let web = FakeWeb::empty();
    web.json(epic::FEED_URL, &epic_feed(vec![epic_weekly(|_| ())]));
    let offer = discover(&web).await.offers.swap_remove(0);
    assert_eq!(offer.id.0, "epic:jeu-de-la-semaine-1a2b3c");
    let Ok(Confirmation::Confirmed(fresh)) = confirm(&web, &offer).await else {
        panic!("non confirmé");
    };
    assert_eq!(
        fresh.claim_ref.as_deref(),
        Some("fedcba9876543210fedcba9876543210-0123456789abcdef0123456789abcdef")
    );
    assert_eq!(fresh.original_price.unwrap().minor, 1999);
}

#[tokio::test(start_paused = true)]
async fn epic_edition_or_bundle_needs_the_product_page() {
    for kind in ["EDITION", "BUNDLE"] {
        let web = FakeWeb::empty();
        web.json(
            epic::FEED_URL,
            &epic_feed(vec![epic_weekly(|e| e["offerType"] = json!(kind))]),
        );
        let offer = discover(&web).await.offers.swap_remove(0);
        assert_eq!(offer.kind, OfferKind::Game);
        assert_eq!(offer.claim_ref, None);
        assert_eq!(offer.original_price.as_ref().unwrap().minor, 1999);
        assert_eq!(
            confirm(&web, &offer).await,
            Ok(Confirmation::NeedsStorePage)
        );
    }
}

#[tokio::test(start_paused = true)]
async fn covers_prefer_the_portrait_image() {
    let tall = "https://cdn1.epicgames.com/spt-assets/4b555b48044646f78cb7a98425cc083e/monument-valley-3-192ie.png";
    let wide = "https://cdn1.epicgames.com/spt-assets/4b555b48044646f78cb7a98425cc083e/monument-valley-3-128ta.png";
    let report = discover(&FakeWeb::recorded()).await;
    assert_eq!(report.offers[0].cover_url.as_deref(), Some(tall));

    let web = FakeWeb::empty();
    let without_tall = epic_element(|e| drop(e["keyImages"].as_array_mut().unwrap().remove(0)));
    web.json(epic::FEED_URL, &epic_feed(vec![without_tall]));
    let report = discover(&web).await;
    assert_eq!(report.offers[0].cover_url.as_deref(), Some(wide));

    let product = &parse(GOG_GIVEAWAY)["properties"]["product"];
    let cover = |web: Arc<FakeWeb>| async move { discover(&web).await.offers[0].cover_url.clone() };
    assert_eq!(
        cover(with_gog(|_| ())).await.as_deref(),
        product["coverVertical"].as_str()
    );
    let without_vertical = with_gog(|p| p["product"]["coverVertical"] = Value::Null);
    assert_eq!(
        cover(without_vertical).await.as_deref(),
        product["coverHorizontal"].as_str()
    );
}

#[tokio::test(start_paused = true)]
async fn epic_keeps_neither_dlc_nor_permanent_free_games_nor_discounts() {
    let discount = |e: &mut Value, left: u32| {
        e["promotions"]["promotionalOffers"][0]["promotionalOffers"][0]["discountSetting"]["discountPercentage"] =
            json!(left);
    };
    let web = FakeWeb::empty();
    web.json(
        epic::FEED_URL,
        &epic_feed(vec![
            epic_weekly(|e| e["offerType"] = json!("DLC")),
            epic_weekly(|e| e["offerType"] = json!("ADD_ON")),
            epic_weekly(|e| e["offerType"] = json!("DEMO")),
            epic_weekly(|e| {
                e["offerType"] = json!("EDITION");
                e["price"]["totalPrice"]["originalPrice"] = json!(0);
            }),
            epic_weekly(|e| e["price"]["totalPrice"]["originalPrice"] = json!(0)),
            // « 20 % du prix reste à payer » et « 100 % reste à payer ».
            epic_weekly(|e| discount(e, 20)),
            epic_weekly(|e| discount(e, 100)),
            epic_weekly(|e| e["promotions"] = Value::Null),
            epic_element(|e| e["categories"] = json!([{ "path": "games" }])),
        ]),
    );
    assert_eq!(discover(&web).await, DiscoveryReport::default());
}

#[tokio::test(start_paused = true)]
async fn epic_expired_offer_disappears_and_is_rejected() {
    let web = FakeWeb::recorded();
    let offer = discover(&web).await.offers.swap_remove(0);
    let later = "2026-12-28T16:00:00Z".parse().unwrap();
    // GamerPower l'annonce encore jusqu'à 23:59 : il ne doit pas la faire revenir.
    let report = discovery(&web).discover(later, &StoreId::ALL).await;
    assert!(!ids(&report).contains(&"epic:monument-valley-3-e8f642"));
    assert_eq!(
        discovery(&web).confirm(&offer, later).await,
        Ok(Confirmation::Rejected(FailureReason::Unavailable))
    );
}

#[tokio::test(start_paused = true)]
async fn epic_offer_outside_the_feed_needs_the_product_page() {
    let web = with_signal("https://store.epicgames.com/p/hors-flux-1a2b3c", |_| ());
    let report = discover(&web).await;
    assert_eq!(ids(&report), ["epic:hors-flux-1a2b3c"]);
    let offer = &report.offers[0];
    assert_eq!(offer.title, "Together After Dark");
    assert_eq!(offer.sources, [SourceId::GamerPower]);
    assert_eq!(offer.original_price, None);
    assert_eq!(offer.ends_at, None);
    assert_eq!(confirm(&web, offer).await, Ok(Confirmation::NeedsStorePage));
}

#[tokio::test(start_paused = true)]
async fn epic_missing_field_is_reported_without_losing_the_rest() {
    let web = FakeWeb::empty();
    let incomplete = epic_element(|e| {
        e["promotions"]["promotionalOffers"][0]["promotionalOffers"][0]["endDate"] = Value::Null;
    });
    let untitled = epic_element(|e| drop(e.as_object_mut().unwrap().remove("title")));
    web.json(
        epic::FEED_URL,
        &epic_feed(vec![incomplete, untitled, epic_weekly(|_| ())]),
    );
    let report = discover(&web).await;
    assert_eq!(ids(&report), ["epic:jeu-de-la-semaine-1a2b3c"]);
    assert_eq!(
        report.failures,
        failure(SourceId::EpicFeed, FailureReason::StoreChanged)
    );
}

#[tokio::test(start_paused = true)]
async fn hostile_values_never_reach_an_offer() {
    let web = FakeWeb::empty();
    web.json(
        epic::FEED_URL,
        &epic_feed(vec![epic_element(|e| {
            e["title"] = json!("Jeu\u{202e}\u{0}\n piégé");
            e["keyImages"] =
                json!([{ "type": "OfferImageWide", "url": "https://evil.test/x.png" }]);
        })]),
    );
    let offer = discover(&web).await.offers.swap_remove(0);
    assert_eq!(offer.title, "Jeu piégé");
    assert_eq!(offer.cover_url, None);

    // Un slug qui sortirait de la page produit n'est pas un slug.
    web.json(
        epic::FEED_URL,
        &epic_feed(vec![epic_weekly(|e| {
            e["offerMappings"][0]["pageSlug"] = json!("../purchase?offers=1");
        })]),
    );
    assert_eq!(discover(&web).await.offers, vec![]);
}

// --- GOG -----------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn gog_giveaway_is_kept_although_the_catalogue_price_stays_paid() {
    let raw = parse(GOG_GIVEAWAY);
    assert_eq!(
        raw["properties"]["product"]["price"]["finalMoney"]["amount"],
        "1.99"
    );
    let web = with_gog(|_| ());
    let offer = discover(&web).await.offers.swap_remove(0);
    assert_eq!(offer.product_ref, "1207659803");
    assert_eq!(offer.page_url, "https://www.gog.com/en/game/memoria");
    assert_eq!(offer.original_price.as_ref().unwrap().minor, 1999);
    // 16:00:59 +02:00.
    assert_eq!(offer.ends_at, Some("2026-12-28T14:00:59Z".parse().unwrap()));
    assert_eq!(
        confirm(&web, &offer).await,
        Ok(Confirmation::Confirmed(Box::new(offer)))
    );
}

#[tokio::test(start_paused = true)]
async fn gog_expired_or_unsuitable_giveaway_is_ignored() {
    for edit in [
        (|p| p["endDate"] = json!("2026-12-27T20:32:59.000+02:00")) as fn(&mut Value),
        |p| p["product"]["productType"] = json!("dlc"),
        |p| p["product"]["price"]["baseMoney"]["amount"] = json!("0.00"),
    ] {
        assert_eq!(discover(&with_gog(edit)).await, DiscoveryReport::default());
    }
}

#[tokio::test(start_paused = true)]
async fn gog_giveaway_without_a_readable_end_is_a_failure() {
    for edit in [
        (|p| p["endDate"] = json!("")) as fn(&mut Value),
        |p| drop(p.as_object_mut().unwrap().remove("endDate")),
        |p| drop(p["product"].as_object_mut().unwrap().remove("price")),
    ] {
        let report = discover(&with_gog(edit)).await;
        assert_eq!(report.offers, vec![]);
        assert_eq!(
            report.failures,
            failure(SourceId::GogSections, FailureReason::StoreChanged)
        );
    }
}

#[tokio::test(start_paused = true)]
async fn gog_two_giveaways_or_none_cannot_be_confirmed() {
    let web = with_gog(|_| ());
    let offer = discover(&web).await.offers.swap_remove(0);

    let mut page = parse(GOG_PAGE);
    page["sections"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "sectionId": "autre", "sectionType": "GIVEAWAY_SECTION" }));
    let mut other = parse(GOG_GIVEAWAY);
    other["properties"]["product"]["id"] = json!("42");
    web.json(gog::PAGE_URL, &page)
        .json(&gog::section_url("autre"), &other);
    assert_eq!(
        confirm(&web, &offer).await,
        Ok(Confirmation::Rejected(FailureReason::ProofMismatch))
    );

    assert_eq!(
        confirm(&FakeWeb::empty(), &offer).await,
        Ok(Confirmation::Rejected(FailureReason::Unavailable))
    );
}

#[tokio::test(start_paused = true)]
async fn gog_signal_without_a_giveaway_section_is_dropped() {
    let web = with_signal("https://www.gog.com/en/game/memoria", |_| ());
    assert_eq!(discover(&web).await, DiscoveryReport::default());
}

// --- Steam ---------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn steam_gift_is_found_and_confirmed_with_its_package_and_end() {
    let web = with_steam(&steam_gift(|_| ()));
    let report = discover(&web).await;
    assert_eq!(report.failures, vec![]);
    assert_eq!(ids(&report), ["steam:4242"]);
    let offer = &report.offers[0];
    assert_eq!(offer.claim_ref.as_deref(), Some("1998885"));
    assert_eq!(offer.ends_at, DateTime::from_timestamp(1_799_085_600, 0));
    let price = offer.original_price.as_ref().unwrap();
    assert_eq!((price.minor, price.currency.as_str()), (699, "EUR"));
    assert_eq!(
        offer.cover_url.as_deref(),
        Some(
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/222621/header.jpg?t=1796406978"
        )
    );
    // Une seule requête suffit à la recherche.
    let steam = |u: &&String| u.starts_with(STEAM_HOST);
    assert_eq!(web.calls().iter().filter(steam).count(), 1);
    assert_eq!(
        confirm(&web, offer).await,
        Ok(Confirmation::Confirmed(Box::new(offer.clone())))
    );
}

#[test]
fn steam_requests_are_grouped_and_encoded() {
    let url = url::Url::parse(&steam::items_url(&["10", "20"])).unwrap();
    assert_eq!(url.path(), "/IStoreBrowseService/GetItems/v1/");
    let (name, input) = url.query_pairs().next().unwrap();
    assert_eq!(name, "input_json");
    let input = parse(&input);
    assert_eq!(input["ids"], json!([{ "appid": 10 }, { "appid": 20 }]));
    assert_eq!(input["context"]["country_code"], "FR");
}

#[tokio::test(start_paused = true)]
async fn steam_keeps_only_paid_games_explicitly_free_to_keep() {
    let offer = steam_offer().await;
    let option = |d: &mut Value, key: &str, value: Value| d["purchase_options"][0][key] = value;
    // Train Simulator Classic, renvoyé à tort par la recherche, puis un free-to-play permanent.
    let renumbered = |index| {
        let mut item = steam_item(index);
        item["id"] = json!(4242);
        item["appid"] = json!(4242);
        item
    };
    for item in [
        renumbered(1),
        renumbered(2),
        // Démo, logiciel, bande-son.
        steam_gift(|d| d["type"] = json!(1)),
        steam_gift(|d| d["type"] = json!(6)),
        steam_gift(|d| d["type"] = json!(11)),
        steam_gift(|d| d["purchase_options"] = json!([])),
        // Week-end gratuit : jouable sans être à garder.
        steam_gift(|d| option(d, "is_free_to_keep", json!(false))),
        steam_gift(|d| option(d, "final_price_in_cents", json!("1"))),
        steam_gift(|d| option(d, "original_price_in_cents", json!("0"))),
        // Deux paquets gratuits : lequel garde le jeu ?
        steam_gift(|d| {
            let first = d["purchase_options"][0].clone();
            d["purchase_options"][1] = first;
        }),
    ] {
        let web = with_steam(&item);
        assert_eq!(discover(&web).await, DiscoveryReport::default(), "{item}");
        assert_eq!(
            confirm(&web, &offer).await,
            Ok(Confirmation::Rejected(FailureReason::NotFreeToKeep)),
            "{item}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn steam_expired_or_unknown_app_is_unavailable() {
    let offer = steam_offer().await;
    let mut unknown = steam_item(3);
    unknown["id"] = json!(4242);
    for item in [
        steam_gift(|d| {
            d["purchase_options"][0]["free_to_keep_ends"] = json!(now().timestamp());
        }),
        unknown,
    ] {
        let web = with_steam(&item);
        assert_eq!(discover(&web).await, DiscoveryReport::default());
        assert_eq!(
            confirm(&web, &offer).await,
            Ok(Confirmation::Rejected(FailureReason::Unavailable))
        );
    }
}

#[tokio::test(start_paused = true)]
async fn steam_missing_or_unexpected_field_is_a_failure_never_an_offer() {
    let offer = steam_offer().await;
    let changed = failure(SourceId::SteamSearch, FailureReason::StoreChanged);
    let without = |key: &str| {
        steam_gift(|d| {
            let option = d["purchase_options"][0].as_object_mut().unwrap();
            option.remove(key).unwrap();
        })
    };
    let with = |key: &str, value: Value| steam_gift(|d| d["purchase_options"][0][key] = value);
    for item in [
        without("packageid"),
        without("is_free_to_keep"),
        without("free_to_keep_ends"),
        without("final_price_in_cents"),
        without("original_price_in_cents"),
        without("formatted_original_price"),
        with("is_free_to_keep", json!("true")),
        with("free_to_keep_ends", json!(0)),
        with("free_to_keep_ends", json!("bientôt")),
        with("final_price_in_cents", json!(0)),
        with("original_price_in_cents", json!("6,99")),
        with("formatted_original_price", json!("$6.99")),
        steam_gift(|d| drop(d.as_object_mut().unwrap().remove("type"))),
        steam_gift(|d| drop(d.as_object_mut().unwrap().remove("success"))),
        // La fiche d'un autre jeu.
        steam_gift(|d| d["appid"] = json!(7)),
    ] {
        let web = with_steam(&item);
        let report = discover(&web).await;
        assert_eq!(report.offers, vec![], "{item}");
        assert_eq!(report.failures, changed, "{item}");
        assert!(
            matches!(
                confirm(&web, &offer).await,
                Err(StoreError::StoreChanged { .. })
            ),
            "{item}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn steam_search_without_a_working_filter_is_a_failure() {
    let changed = failure(SourceId::SteamSearch, FailureReason::StoreChanged);
    let mut ignored = steam_found(&[steam_gift(|_| ())]);
    // Total observé quand Steam ne reconnaît pas le filtre.
    ignored["response"]["metadata"]["total_matching_records"] = json!(79736);
    let mut emptied = steam_found(&[]);
    emptied["response"]["metadata"]["total_matching_records"] = json!(3);
    for answer in [ignored, emptied, json!({ "response": {} }), json!({})] {
        let web = FakeWeb::empty();
        web.json(&steam::search_url(), &answer);
        let report = discover(&web).await;
        assert_eq!((report.offers, report.failures), (vec![], changed.clone()));
    }
}

#[tokio::test(start_paused = true)]
async fn steam_signal_is_checked_like_a_search_result() {
    let details = steam::items_url(&["4242"]);
    let asked = |web: &Arc<FakeWeb>| web.calls().iter().filter(|u| **u == details).count();
    let web = with_signal("https://store.steampowered.com/app/4242/Jeu/", |_| ());
    web.json(&details, &steam_items(&[steam_gift(|_| ())]));
    let report = discover(&web).await;
    assert_eq!(ids(&report), ["steam:4242"]);
    assert_eq!(report.offers[0].sources, [SourceId::GamerPower]);
    assert_eq!(asked(&web), 1);

    // Signalé mais pas à garder : la boutique tranche.
    let soundtrack = steam_gift(|d| d["type"] = json!(11));
    web.json(&details, &steam_items(&[soundtrack]));
    assert_eq!(discover(&web).await.offers, vec![]);

    // Vu par les deux : une offre, deux sources, aucune requête de plus.
    let found = steam_found(&[steam_gift(|_| ())]);
    web.json(&steam::search_url(), &found);
    web.calls.lock().unwrap().clear();
    let report = discover(&web).await;
    assert_eq!(ids(&report), ["steam:4242"]);
    assert_eq!(
        report.offers[0].sources,
        [SourceId::SteamSearch, SourceId::GamerPower]
    );
    assert_eq!(asked(&web), 0);

    // Recherche refusée : on n'insiste pas auprès du même service.
    web.reply(&steam::search_url(), Err(FetchError::Refused));
    assert_eq!(discover(&web).await.offers, vec![]);
    assert_eq!(asked(&web), 0);
}

/// Réponse réelle réduite à un jeu de base, puis modifiée.
fn steam_parent(index: usize, edit: impl FnOnce(&mut Value)) -> Value {
    let mut item = parse(STEAM_PARENTS)["response"]["store_items"][index].take();
    edit(&mut item);
    item
}

fn with_dlc(parent: Result<Value, FetchError>) -> Arc<FakeWeb> {
    let web = with_steam(&steam_gift(|d| d["type"] = json!(4)));
    let reply = parent.map(|p| Reply::Body(steam_items(&[p]).to_string().into()));
    web.reply(&steam::items_url(&["24010"]), reply);
    web
}

#[tokio::test(start_paused = true)]
async fn steam_dlcs_come_with_their_base_game() {
    let web = FakeWeb::recorded();
    let report = discover(&web).await;
    let base = |id: &str| {
        let offer = report.offers.iter().find(|o| o.id.0 == id).unwrap();
        assert_eq!(offer.kind, OfferKind::Dlc);
        assert!(offer.claim_ref.is_some() && offer.ends_at.is_some());
        assert!(offer.original_price.is_some());
        offer.base_game.clone().unwrap()
    };
    let paid = |product_ref: &str, title: &str| BaseGame {
        product_ref: product_ref.into(),
        title: title.into(),
        is_free: Some(false),
    };
    // Steam le dit « is_free » et « is_free_temporarily » : il est pourtant payant.
    assert_eq!(
        base("steam:222621"),
        paid("24010", "Train Simulator Classic")
    );
    assert_eq!(base("steam:4680240"), paid("4678800", "Train Sim World® 7"));
    assert_eq!(
        base("steam:5557680"),
        paid("2424420", "Avatar Legends: The Fighting Game")
    );
    let games = report.offers.iter().filter(|o| o.kind != OfferKind::Dlc);
    assert!(games.into_iter().all(|o| o.base_game.is_none()));
    // Une seule requête pour les trois jeux de base.
    let asked = steam::items_url(&PARENTS);
    assert_eq!(web.calls().iter().filter(|u| **u == asked).count(), 1);
}

#[tokio::test(start_paused = true)]
async fn steam_dlcs_are_confirmed_with_their_base_game() {
    // Team Fortress 2, free-to-play qui vend un paquet.
    let mut free = steam_item(2);
    free["id"] = json!(24010);
    free["appid"] = json!(24010);
    for (parent, is_free) in [
        (steam_parent(0, |_| ()), Some(false)),
        (free, Some(true)),
        // Ni gratuit, ni en vente.
        (steam_parent(0, |p| p["purchase_options"] = json!([])), None),
    ] {
        let web = with_dlc(Ok(parent));
        let offer = discover(&web).await.offers.swap_remove(0);
        assert_eq!(offer.base_game.as_ref().unwrap().is_free, is_free);
        let Ok(Confirmation::Confirmed(fresh)) = confirm(&web, &offer).await else {
            panic!("DLC non confirmé");
        };
        assert_eq!(*fresh, offer);
    }
}

#[tokio::test(start_paused = true)]
async fn a_steam_dlc_whose_base_game_is_unknown_stays_an_offer() {
    // Jeu de base retiré, qui n'est pas un jeu, ou que Steam ne nomme pas.
    let gone = json!({ "id": 24010, "success": 15, "visible": false });
    let orphan = steam_gift(|d| {
        d["type"] = json!(4);
        drop(d.as_object_mut().unwrap().remove("related_items"));
    });
    for web in [
        with_dlc(Ok(gone)),
        with_dlc(Ok(steam_parent(0, |p| p["type"] = json!(6)))),
        with_steam(&orphan),
    ] {
        let report = discover(&web).await;
        assert_eq!(report.failures, []);
        let offer = &report.offers[0];
        assert_eq!((offer.kind, &offer.base_game), (OfferKind::Dlc, &None));
        assert_eq!(
            confirm(&web, offer).await,
            Ok(Confirmation::Confirmed(Box::new(offer.clone())))
        );
    }
}

/// Le DLC attend la prochaine recherche ; un jeu trouvé en même temps reste.
#[tokio::test(start_paused = true)]
async fn a_failure_on_the_base_game_is_reported() {
    let mut game = steam_gift(|_| ());
    game["id"] = json!(77);
    game["appid"] = json!(77);
    let dlc = steam_gift(|d| d["type"] = json!(4));
    let found = steam_found(&[game, dlc]);
    let offer = discover(&with_dlc(Ok(steam_parent(0, |_| ()))))
        .await
        .offers
        .swap_remove(0);
    let broken = steam_parent(0, |p| p["name"] = json!(1));
    for (parent, reason) in [
        (Err(FetchError::Network), FailureReason::Network),
        (Ok(broken), FailureReason::StoreChanged),
    ] {
        let web = with_dlc(parent);
        web.json(&steam::search_url(), &found);
        let report = discover(&web).await;
        assert_eq!(ids(&report), ["steam:77"]);
        assert_eq!(report.failures, failure(SourceId::SteamSearch, reason));
        let answer = confirm(&web, &offer).await;
        match reason {
            FailureReason::Network => assert_eq!(answer, Err(StoreError::Network)),
            _ => assert!(matches!(answer, Err(StoreError::StoreChanged { .. }))),
        }
    }
}

// --- GamerPower ----------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn stale_or_irrelevant_signals_are_dropped_before_any_request() {
    for edit in [
        (|e| e["end_date"] = json!("2026-12-27 18:00:00")) as fn(&mut Value),
        |e| e["end_date"] = json!("2026-12-27 23:59:00"),
        |e| e["end_date"] = json!("2020-05-31 23:59:00"),
        |e| e["end_date"] = json!("N/A"),
        |e| e["status"] = json!("Expired"),
        |e| e["type"] = json!("DLC"),
        |e| e["platforms"] = json!("Epic Games Store, Android, iOS"),
        |e| e["title"] = json!("Jeu (Steam) Key Giveaway"),
        |e| e["title"] = json!("Jeu (Beta) Giveaway"),
    ] {
        let web = with_signal("https://store.epicgames.com/p/jeu", edit);
        assert_eq!(discover(&web).await, DiscoveryReport::default());
        assert!(!web.calls().contains(&open_link("x")));
    }
}

#[tokio::test(start_paused = true)]
async fn signal_links_never_leave_the_allowed_hosts() {
    for target in [
        "https://na.alienwarearena.com/giveaway",
        "https://store.epicgames.com.evil.test/p/jeu",
        "http://store.epicgames.com/p/jeu",
        "https://store.epicgames.com/mobile?lang=en-US",
        "https://www.gamerpower.com/",
        "javascript:alert(1)",
        "/open/x", // boucle
    ] {
        let web = with_signal(target, |_| ());
        assert_eq!(discover(&web).await, DiscoveryReport::default(), "{target}");
        let outside = |u: &String| u.contains("alienware") || u.contains("evil");
        assert!(!web.calls().iter().any(outside), "{target}");
    }
    // Une entrée qui pointe d'emblée ailleurs n'est pas suivie non plus.
    let web = with_signal("https://store.epicgames.com/p/jeu", |e| {
        e["open_giveaway_url"] = json!("https://evil.test/open/x");
    });
    assert_eq!(discover(&web).await.offers, vec![]);
    assert!(!web.calls().contains(&"https://evil.test/open/x".to_owned()));
}

#[tokio::test(start_paused = true)]
async fn epic_game_with_two_slugs_stays_a_single_offer() {
    let web = with_signal("https://store.epicgames.com/p/monument-valley-3", |e| {
        e["title"] = json!("Monument Valley 3 (Epic Games) Giveaway");
    });
    web.text(epic::FEED_URL, EPIC);
    let report = discover(&web).await;
    assert_eq!(
        ids(&report),
        [
            "epic:monument-valley-3-e8f642",
            "epic:holidaysale-mysterygame13-2026"
        ]
    );
}

// --- Pannes --------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn one_broken_source_never_hides_the_others() {
    let sources = [
        (epic::FEED_URL, SourceId::EpicFeed, "epic:monument"),
        (gog::PAGE_URL, SourceId::GogSections, "gog:"),
        (&steam::search_url(), SourceId::SteamSearch, "steam:"),
        (&all_signals(), SourceId::GamerPower, "epic:together"),
    ];
    let errors = [
        (Err(FetchError::Network), FailureReason::Network),
        (Err(FetchError::Refused), FailureReason::Unavailable),
        (Err(FetchError::Down), FailureReason::Unavailable),
        (Err(FetchError::Missing), FailureReason::StoreChanged),
        // JSON tronqué, puis page HTML à la place du JSON.
        (
            Ok(Reply::Body(EPIC.as_bytes()[..EPIC.len() / 2].to_vec())),
            FailureReason::StoreChanged,
        ),
        (
            Ok(Reply::Body(b"<html>".to_vec())),
            FailureReason::StoreChanged,
        ),
    ];
    for (url, source, _) in sources {
        for (reply, reason) in &errors {
            let web = FakeWeb::recorded();
            web.json(&steam::search_url(), &steam_found(&[steam_gift(|_| ())]))
                .reply(url, reply.clone());
            let report = discover(&web).await;
            assert_eq!(report.failures, failure(source, *reason), "{url}");
            for (_, other, prefix) in sources {
                // GamerPower signale aussi Monument Valley 3 : il reste visible sans le flux.
                if other != source {
                    assert!(
                        ids(&report).iter().any(|id| id.starts_with(prefix)),
                        "{source:?} cache {other:?}"
                    );
                }
            }
            // Pas de nouvelle tentative.
            assert_eq!(web.calls().iter().filter(|u| *u == url).count(), 1);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_refusal_stops_the_series() {
    let web = FakeWeb::recorded();
    let first = open_link("monument-valley-3-epic-games-giveaway");
    web.reply(&first, Err(FetchError::Refused));
    let report = discover(&web).await;
    assert_eq!(
        report.failures,
        failure(SourceId::GamerPower, FailureReason::Unavailable)
    );
    let links = |u: &&String| u.contains("gamerpower.com/open/");
    assert_eq!(web.calls().iter().filter(links).count(), 1);
}

#[tokio::test(start_paused = true)]
async fn confirm_reports_store_errors_and_never_uses_a_cache() {
    let web = FakeWeb::recorded();
    let gift = [steam_gift(|_| ())];
    web.json(&steam::search_url(), &steam_found(&gift))
        .json(&steam::items_url(&["4242"]), &steam_items(&gift));
    let offers = discover(&web).await.offers;
    let offer = |store| offers.iter().find(|o| o.store == store).unwrap();
    let targets = [
        (offer(StoreId::Epic), epic::FEED_URL.to_owned()),
        (offer(StoreId::Gog), gog::PAGE_URL.to_owned()),
        (offer(StoreId::Gog), gog::section_url(GOG_SECTION)),
        (offer(StoreId::Steam), steam::items_url(&["4242"])),
    ];
    for (offer, url) in targets {
        web.calls.lock().unwrap().clear();
        assert!(confirm(&web, offer).await.is_ok());
        assert!(confirm(&web, offer).await.is_ok());
        assert_eq!(web.calls().iter().filter(|u| **u == url).count(), 2);

        let before = web.replies.lock().unwrap()[&url].clone();
        for (reply, network) in [
            (Err(FetchError::Network), true),
            (Err(FetchError::Down), true),
            (Err(FetchError::Refused), false),
            (Err(FetchError::Missing), false),
            (Ok(Reply::Body(b"{\"data\":".to_vec())), false),
        ] {
            web.reply(&url, reply);
            match confirm(&web, offer).await {
                Err(StoreError::Network) => assert!(network, "{url}"),
                Err(StoreError::StoreChanged { .. }) => assert!(!network, "{url}"),
                other => panic!("{url} : {other:?}"),
            }
        }
        web.reply(&url, before);
    }
}

// --- Fiches ---------------------------------------------------------------------------------

const EPIC_OFFER: &str = include_str!("../tests/fixtures/details_epic_offer.json");
const STEAM_TAGS: &str = include_str!("../tests/fixtures/details_steam_tags.json");
const DLC_FR: &str = include_str!("../tests/fixtures/details_dlc_fr.json");
const DLC_EN: &str = include_str!("../tests/fixtures/details_dlc_en.json");
const GOG_FR: &str = include_str!("../tests/fixtures/details_gog_fr.json");
const GOG_EN: &str = include_str!("../tests/fixtures/details_gog_en.json");
const STEAM_FR: &str = include_str!("../tests/fixtures/details_steam_fr.json");
const STEAM_EN: &str = include_str!("../tests/fixtures/details_steam_en.json");
const SANDBOX: &str = "a5a82a0ca371468cb35a9a47e4747082";
const EPIC_ID: &str = "359f0e7d08a14b6db656522f016e5ea5";
const MEMORIA: &str = "1207659803";
const TRAIN: &str = "24010";

fn game(store: StoreId, reference: &str) -> Offer {
    Offer {
        id: OfferId::new(store, reference),
        store,
        kind: OfferKind::Game,
        title: "Titre de l'offre".into(),
        product_ref: reference.into(),
        claim_ref: None,
        page_url: String::new(),
        cover_url: None,
        original_price: None,
        starts_at: None,
        ends_at: None,
        sources: vec![],
        base_game: None,
    }
}

/// Réponse pour un seul slug.
fn epic_product(index: usize) -> Value {
    let page = parse(EPIC_PRODUCTS)["data"]["StorePageMapping"][format!("p{index}")].take();
    json!({ "data": { "StorePageMapping": { "p0": page } } })
}

fn sheets() -> Arc<FakeWeb> {
    let web = Arc::new(FakeWeb::default());
    web.json(&epic_catalog::products_url(&[MONUMENT]), &epic_product(0))
        .text(&details::epic_offer_url(SANDBOX, EPIC_ID, "fr"), EPIC_OFFER)
        .text(&details::gog_url(MEMORIA, "fr-FR"), GOG_FR)
        .text(&details::gog_url(MEMORIA, "en-US"), GOG_EN)
        .text(&details::steam_url(TRAIN, "french"), STEAM_FR)
        .text(&details::steam_url(TRAIN, "english"), STEAM_EN)
        .text(&details::steam_tags_url(TRAIN), STEAM_TAGS);
    web
}

async fn details_of(web: &Arc<FakeWeb>, offer: &Offer) -> Result<GameDetails, StoreError> {
    discovery(web).details(offer, "fr-FR").await
}

fn title_only(offer: &Offer) -> GameDetails {
    GameDetails {
        id: offer.id.clone(),
        title: offer.title.clone(),
        description: None,
        language: None,
        developer: None,
        publisher: None,
        genres: vec![],
        genre_codes: vec![],
        released: None,
        screenshots: vec![],
        trailer: None,
    }
}

#[tokio::test]
async fn epic_sheet_comes_from_the_page_slug() {
    let web = sheets();
    let sheet = details_of(&web, &game(StoreId::Epic, MONUMENT))
        .await
        .unwrap();
    assert_eq!(sheet.id.0, format!("epic:{MONUMENT}"));
    assert_eq!(sheet.title, "Monument Valley 3");
    assert_eq!(sheet.language.as_deref(), Some("fr"));
    assert_eq!(sheet.developer.as_deref(), Some("ustwo games"));
    assert_eq!(sheet.publisher.as_deref(), Some("ustwo games"));
    assert_eq!(sheet.genres, ["Occasionnel", "Casse-tête", "Aventure"]);
    assert_eq!(
        sheet.genre_codes,
        [Genre::Adventure, Genre::Puzzle, Genre::Casual]
    );
    assert_eq!(sheet.released.as_deref(), Some("2025-07-22"));
    assert_eq!(sheet.screenshots.len(), 6);
    assert!(sheet.screenshots.iter().all(|s| {
        s.starts_with("https://cdn1.epicgames.com/spt-assets/") && s.contains(".png?w=1280")
    }));
    let text = sheet.description.unwrap();
    assert!(text.starts_with("Embarquez pour l’aventure"));
    assert!(text.contains("Monument Valley.\n\nUn nouveau voyage"));
    assert!(text.contains("\n• De nouveaux environnements"));
    assert!(!text.contains(['<', '#']));
}

#[tokio::test]
async fn epic_identifiers_already_known_save_a_request() {
    let web = sheets();
    let mut offer = game(StoreId::Epic, MONUMENT);
    offer.claim_ref = Some(format!("{SANDBOX}-{EPIC_ID}"));
    assert!(
        details_of(&web, &offer)
            .await
            .unwrap()
            .description
            .is_some()
    );
    assert_eq!(
        web.calls(),
        [details::epic_offer_url(SANDBOX, EPIC_ID, "fr")]
    );
}

#[tokio::test]
async fn gog_sheet_admits_a_missing_translation() {
    let sheet = details_of(&sheets(), &game(StoreId::Gog, MEMORIA))
        .await
        .unwrap();
    assert_eq!(sheet.title, "Memoria");
    assert_eq!(sheet.language.as_deref(), Some("en"));
    assert_eq!(sheet.genres, ["Fantasy", "Aventure", "Point-and-click"]);
    assert_eq!(
        sheet.genre_codes,
        [Genre::Adventure, Genre::Puzzle, Genre::Narrative]
    );
    assert_eq!(sheet.released.as_deref(), Some("2013-08-30"));
    assert_eq!(sheet.developer.as_deref(), Some("Daedalic Entertainment"));
    assert_eq!(sheet.screenshots.len(), 2);
    assert!(sheet.screenshots[0].ends_with("_1600.jpg"));
    let text = sheet.description.unwrap();
    assert!(text.contains("\n\n• Epic fantasy soundtrack"));
    assert!(!text.contains('<'));
}

#[tokio::test]
async fn steam_sheet_is_translated_with_an_exact_date() {
    let sheet = details_of(&sheets(), &game(StoreId::Steam, TRAIN))
        .await
        .unwrap();
    assert_eq!(sheet.title, "Train Simulator Classic");
    assert_eq!(sheet.language.as_deref(), Some("fr"));
    assert_eq!(sheet.released.as_deref(), Some("2015-09-17"));
    assert_eq!(sheet.genres, ["Simulation"]);
    assert_eq!(sheet.genre_codes, [Genre::Simulation]);
    assert_eq!(
        sheet.publisher.as_deref(),
        Some("Dovetail Games - Trains, Dovetail Games")
    );
    assert_eq!(sheet.screenshots.len(), 2);
    let text = sheet.description.unwrap();
    assert!(text.starts_with("LE LOISIR FERROVIAIRE PAR EXCELLENCE\n\nLe loisir"));
    assert!(!text.contains('<') && !text.contains("http"));
}

#[tokio::test]
async fn english_needs_a_single_request() {
    let web = sheets();
    for offer in [game(StoreId::Gog, MEMORIA), game(StoreId::Steam, TRAIN)] {
        let sheet = discovery(&web).details(&offer, "en").await.unwrap();
        assert_eq!(sheet.language.as_deref(), Some("en"));
    }
    // GOG, puis Steam et ses étiquettes.
    assert_eq!(web.calls().len(), 3);
}

/// `core` retient l'absence de fiche un jour, et ne retient jamais une panne.
#[tokio::test]
async fn a_missing_sheet_is_not_a_failure() {
    let web = Arc::new(FakeWeb::default());
    web.json(
        &epic_catalog::products_url(&["inconnu"]),
        &json!({ "data": { "StorePageMapping": { "p0": null } } }),
    )
    .json(
        &details::steam_url("42", "french"),
        &json!({ "42": { "success": false } }),
    )
    .json(
        &details::steam_url("42", "english"),
        &json!({ "42": { "success": false } }),
    )
    .json(
        &details::steam_tags_url("42"),
        &json!({ "response": { "store_items": [{ "id": 42, "success": 15 }] } }),
    );
    for offer in [
        game(StoreId::Epic, "inconnu"),
        game(StoreId::Gog, "42"),
        game(StoreId::Steam, "42"),
    ] {
        assert_eq!(details_of(&web, &offer).await, Ok(title_only(&offer)));
    }
    // Offre retirée du catalogue : réponse 200 avec une erreur 404.
    let gone = json!({
        "errors": [{ "status": 404 }],
        "data": { "Catalog": { "local": null, "english": null } },
    });
    let web = sheets();
    web.json(&details::epic_offer_url(SANDBOX, EPIC_ID, "fr"), &gone);
    let offer = game(StoreId::Epic, MONUMENT);
    assert_eq!(details_of(&web, &offer).await, Ok(title_only(&offer)));

    let mut mystery = game(StoreId::Epic, "mystery-game-13");
    mystery.kind = OfferKind::Mystery;
    let web = sheets();
    assert_eq!(details_of(&web, &mystery).await, Ok(title_only(&mystery)));
    assert!(web.calls().is_empty());
}

#[tokio::test]
async fn failures_and_foreign_sheets_are_errors() {
    let changed = |r: Result<GameDetails, StoreError>| {
        assert!(matches!(r, Err(StoreError::StoreChanged { .. })), "{r:?}");
    };
    let epic = game(StoreId::Epic, MONUMENT);
    let epic_url = details::epic_offer_url(SANDBOX, EPIC_ID, "fr");
    let web = sheets();
    web.json(
        &epic_url,
        &json!({ "errors": [{ "status": 500 }], "data": null }),
    );
    changed(details_of(&web, &epic).await);
    let mut other = parse(EPIC_OFFER);
    other["data"]["Catalog"]["local"]["id"] = json!("autre");
    web.json(&epic_url, &other);
    changed(details_of(&web, &epic).await);
    let mut other = epic_product(0);
    other["data"]["StorePageMapping"]["p0"]["pageSlug"] = json!("autre");
    web.json(&epic_catalog::products_url(&[MONUMENT]), &other);
    changed(details_of(&web, &epic).await);

    let gog = game(StoreId::Gog, MEMORIA);
    let mut other = parse(GOG_FR);
    other["_embedded"]["product"]["id"] = json!(1);
    web.json(&details::gog_url(MEMORIA, "fr-FR"), &other);
    changed(details_of(&web, &gog).await);
    web.reply(
        &details::gog_url(MEMORIA, "fr-FR"),
        Err(FetchError::Network),
    );
    assert_eq!(details_of(&web, &gog).await, Err(StoreError::Network));

    let steam = game(StoreId::Steam, TRAIN);
    let mut other = parse(STEAM_FR);
    other[TRAIN]["data"]["steam_appid"] = json!(1);
    web.json(&details::steam_url(TRAIN, "french"), &other);
    changed(details_of(&web, &steam).await);
    web.reply(
        &details::steam_url(TRAIN, "french"),
        Err(FetchError::Refused),
    );
    changed(details_of(&web, &steam).await);
}

#[tokio::test]
async fn invalid_references_never_reach_the_network() {
    let web = sheets();
    for offer in [
        game(StoreId::Epic, "a/../b"),
        game(StoreId::Gog, "42?x=1"),
        game(StoreId::Steam, "42&l=x"),
    ] {
        let answer = details_of(&web, &offer).await;
        assert!(matches!(answer, Err(StoreError::Internal(_))));
    }
    assert!(web.calls().is_empty());
}

#[tokio::test]
async fn images_from_elsewhere_are_dropped() {
    let web = sheets();
    let mut sheet = parse(STEAM_FR);
    sheet[TRAIN]["data"]["screenshots"] = json!([
        { "path_full": "https://evil.test/a.jpg" },
        { "path_full": "http://shared.akamai.steamstatic.com/a.jpg" },
        { "path_full": "https://shared.akamai.steamstatic.com/a.jpg" },
        { "path_full": "https://shared.akamai.steamstatic.com/a.jpg" },
    ]);
    web.json(&details::steam_url(TRAIN, "french"), &sheet);
    let sheet = details_of(&web, &game(StoreId::Steam, TRAIN))
        .await
        .unwrap();
    assert_eq!(
        sheet.screenshots,
        ["https://shared.akamai.steamstatic.com/a.jpg"]
    );
}

/// Une fiche mise en cache avant les codes reste lisible.
#[test]
fn sheets_without_codes_still_load() {
    let mut old = serde_json::to_value(title_only(&game(StoreId::Gog, "1"))).unwrap();
    let fields = old.as_object_mut().unwrap();
    fields.remove("genre_codes");
    // `core` distingue la clé absente, à relire, de la clé à `null`, déjà cherchée.
    assert_eq!(fields.remove("trailer"), Some(Value::Null));
    let sheet: GameDetails = serde_json::from_value(old).unwrap();
    assert_eq!(sheet.trailer, None);
    assert!(sheet.genre_codes.is_empty());
    assert_eq!(serde_json::to_value(Genre::Rpg).unwrap(), json!("rpg"));
}

#[tokio::test(start_paused = true)]
async fn epic_offers_seen_elsewhere_get_their_cover_and_identifiers() {
    const DARK: &str = "together-after-dark-fa0ce0";
    let web = with_signal(&format!("https://store.epicgames.com/p/{DARK}"), |_| ());
    let url = epic_catalog::products_url(&[DARK]);
    web.json(&url, &epic_product(1));
    let report = discover(&web).await;
    assert_eq!(report.failures, []);
    let [offer] = report.offers.as_slice() else {
        panic!("{report:?}");
    };
    assert_eq!(
        offer.claim_ref.as_deref(),
        Some("335a2061a040402896e62a5a2c8951b2-c2e1cfa7321d4ca4b619e3e1be8de86f")
    );
    let cover = offer.cover_url.as_deref().unwrap();
    assert!(cover.starts_with("https://cdn1.epicgames.com/"));
    // Des identifiants ne prouvent pas la gratuité.
    assert_eq!(confirm(&web, offer).await, Ok(Confirmation::NeedsStorePage));

    // Catalogue muet, refusé ou sans ce produit : l'offre reste, sans panne déclarée.
    let unknown = json!({ "data": { "StorePageMapping": { "p0": null } } });
    for reply in [
        Err(FetchError::Refused),
        Err(FetchError::Network),
        Ok(Reply::Body(unknown.to_string().into())),
    ] {
        web.reply(&url, reply);
        let report = discover(&web).await;
        assert_eq!(report.failures, []);
        assert_eq!(report.offers.len(), 1);
        assert_eq!(report.offers[0].claim_ref, None);
        assert_eq!(report.offers[0].cover_url, None);
    }
}

/// Une offre du flux officiel garde ses données : le catalogue ne sert qu'aux autres.
#[tokio::test(start_paused = true)]
async fn the_catalog_is_asked_once_and_only_for_unseen_offers() {
    let web = FakeWeb::recorded();
    discover(&web).await;
    let mut calls = web.calls();
    calls.retain(|u| u.contains("/graphql"));
    assert_eq!(
        calls,
        [epic_catalog::products_url(&["together-after-dark-fa0ce0"])]
    );
}

#[tokio::test]
async fn a_steam_dlc_has_its_own_sheet() {
    const EXPRESS: &str = "222621";
    let web = Arc::new(FakeWeb::default());
    web.text(&details::steam_url(EXPRESS, "french"), DLC_FR)
        .text(&details::steam_url(EXPRESS, "english"), DLC_EN)
        .json(
            &details::steam_tags_url(EXPRESS),
            &json!({ "response": { "store_items": [{ "id": 222621, "success": 1 }] } }),
        );
    let mut offer = game(StoreId::Steam, EXPRESS);
    offer.kind = OfferKind::Dlc;
    let sheet = details_of(&web, &offer).await.unwrap();
    assert_eq!(sheet.title, "The Holiday Express");
    assert_eq!(sheet.genre_codes, [Genre::Simulation]);
    assert_eq!(sheet.released.as_deref(), Some("2013-12-04"));
    assert!(sheet.description.is_some());
    assert_eq!(sheet.screenshots.len(), 1);
}

const TRAILER: &str = "https://video.akamai.steamstatic.com/store_trailers/24010/1458853278/67dde5e1bd0d23d4562b593712eb93621471cf21/1761057137/hls_264_master.m3u8?t=1761152492";

async fn steam_trailer(edit: impl FnOnce(&mut Value)) -> Option<Trailer> {
    let web = sheets();
    let mut sheet = parse(STEAM_FR);
    edit(&mut sheet[TRAIN]["data"]["movies"]);
    web.json(&details::steam_url(TRAIN, "french"), &sheet);
    let sheet = details_of(&web, &game(StoreId::Steam, TRAIN)).await;
    let sheet = sheet.unwrap();
    // La fiche ne dépend jamais de sa vidéo.
    assert!(sheet.description.is_some());
    sheet.trailer
}

#[tokio::test]
async fn steam_gives_its_first_playable_trailer() {
    let poster = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/257220528/283effac161aad182b8cbc81a52827b084e31620/movie_600x337.jpg?t=1761152492";
    let stream = |poster: Option<&str>| {
        Some(Trailer::Stream {
            url: TRAILER.into(),
            poster: poster.map(str::to_owned),
        })
    };
    assert_eq!(steam_trailer(|_| ()).await, stream(Some(poster)));
    // Une vidéo illisible laisse sa place à la suivante.
    let second = steam_trailer(|m| {
        let good = m[0].take();
        *m = json!([{ "hls_h264": "https://evil.test/a.m3u8" }, good]);
    });
    assert_eq!(second.await, stream(Some(poster)));
    // Image d'ailleurs, ou absente : la vidéo reste.
    for image in [json!("https://evil.test/a.jpg"), Value::Null] {
        let trailer = steam_trailer(|m| m[0]["thumbnail"] = image).await;
        assert_eq!(trailer, stream(None));
    }
}

#[tokio::test]
async fn an_unexpected_steam_trailer_is_ignored() {
    for url in [
        json!("http://video.akamai.steamstatic.com/a.m3u8"),
        json!("https://video.akamai.steamstatic.com.evil.test/a.m3u8"),
        json!("https://video.akamai.steamstatic.com/a.mpd"),
        json!("https://video.akamai.steamstatic.com/a.mpd?x=.m3u8"),
        json!("javascript:alert(1)//.m3u8"),
        json!(42),
        Value::Null,
    ] {
        let trailer = steam_trailer(|m| m[0]["hls_h264"] = url.clone()).await;
        assert_eq!(trailer, None, "{url}");
    }
    for movies in [
        json!([]),
        json!({}),
        json!("x"),
        json!([1, null]),
        Value::Null,
    ] {
        assert_eq!(steam_trailer(|m| *m = movies).await, None);
    }
}

async fn gog_trailer(videos: Value) -> Option<Trailer> {
    let web = sheets();
    let mut sheet = parse(GOG_FR);
    sheet["_embedded"]["videos"] = videos;
    web.json(&details::gog_url(MEMORIA, "fr-FR"), &sheet);
    let sheet = details_of(&web, &game(StoreId::Gog, MEMORIA))
        .await
        .unwrap();
    assert!(sheet.description.is_some());
    sheet.trailer
}

#[tokio::test]
async fn gog_gives_a_youtube_identifier_and_nothing_else() {
    // Première vidéo de Hollow Knight.
    let real = json!({
        "provider": "youtube",
        "videoId": "jFwdbtqsM8c",
        "thumbnailId": "jFwdbtqsM8c",
        "_links": { "self": { "href": "https://www.youtube.com/embed/jFwdbtqsM8c?wmode=opaque&rel=0" } },
    });
    let youtube = |id: &str| {
        Some(Trailer::Youtube {
            video_id: id.into(),
        })
    };
    assert_eq!(gog_trailer(json!([real])).await, youtube("jFwdbtqsM8c"));
    for id in [
        "",
        "jFwdbtqsM8",
        "jFwdbtqsM8cc",
        "jFwdbtqsM8?",
        "../../../ab",
        "jFwdbtqsM8\u{e9}",
        "https://x.y",
    ] {
        let bad = json!({ "provider": "youtube", "videoId": id });
        assert_eq!(gog_trailer(json!([bad])).await, None, "{id}");
        assert_eq!(
            gog_trailer(json!([bad, real])).await,
            youtube("jFwdbtqsM8c")
        );
    }
    let elsewhere = json!({ "provider": "vimeo", "videoId": "jFwdbtqsM8c" });
    for videos in [json!([elsewhere]), json!([]), json!("x"), Value::Null] {
        assert_eq!(gog_trailer(videos).await, None);
    }
    // Memoria n'a pas de vidéo, Epic n'en donne jamais.
    let web = sheets();
    for offer in [game(StoreId::Gog, MEMORIA), game(StoreId::Epic, MONUMENT)] {
        assert_eq!(details_of(&web, &offer).await.unwrap().trailer, None);
    }
}
