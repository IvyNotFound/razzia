//! Activation d'une clé : pages inventées, clés fausses, fenêtres cachées.

use super::{
    humble::{Unseen, close_after, serve},
    real::{Lab, app},
    *,
};
use crate::{
    activation::*,
    battlenet::{self, BattleNet, is_key_claim},
    gog::Gog,
    keys,
    shop::Desk,
    webview::Webviews,
};
use razzia_contracts::{
    humble::*,
    site::{Account, SiteId},
};
use std::time::Duration;

const KEY: &str = "AAAAA-BBBBB-CCCCC";

static LOCAL: Site = Site {
    host: "fixture.localhost",
    allowed: &["fixture.localhost"],
    ..crate::steam::SITE
};

fn code() -> HeldKey {
    HeldKey::new(Revealed::Code(SecretKey::new(KEY.into()).unwrap()))
}

fn fill_steam() -> Manner {
    Manner {
        platform: KeyPlatform::Steam,
        fill: true,
        checked: &[],
    }
}

// --- Battle.net et GOG, réponses préparées ---

#[tokio::test(start_paused = true)]
async fn an_amount_on_the_validation_page_closes_the_window() {
    let account = AccountId::default();
    for (host, shown, closes) in [
        ("eu.checkout.battle.net", true, true),
        ("eu.checkout.battle.net", false, false),
        // La page du compte affiche le solde : elle n'est pas jugée.
        ("account.battle.net", true, false),
    ] {
        let world = Shared::default();
        let bnet = BattleNet::new(Arc::new(FakeBrowser(world.clone())));
        let set = |script, reply| {
            world.lock().unwrap().replies.insert(script, [reply].into());
        };
        set(FILL_JS, Reply::Value(json!("ailleurs")));
        set(PAYMENT_JS, page(host, json!({ "v": shown })));
        let key = code();
        let call = bnet.activate(&account, &key);
        let out = tokio::time::timeout(Duration::from_secs(30), call).await;
        assert_eq!(out.is_ok(), closes, "{host} {shown}");
        if let Ok(out) = out {
            assert!(
                matches!(out, Err(StoreError::StoreChanged { what }) if what.contains("paiement"))
            );
        }
        assert_eq!(world.lock().unwrap().open, 0);
    }
}

#[tokio::test(start_paused = true)]
async fn battle_net_reads_its_session_and_nothing_about_games() {
    let account = AccountId::default();
    let world = Shared::default();
    let bnet = BattleNet::new(Arc::new(FakeBrowser(world.clone())));
    assert_eq!(bnet.owns_title(&account, "Jeu").await, Ok(Known::Unknown));
    assert_eq!(world.lock().unwrap().opened, 0);
    assert_eq!(bnet.site(), SiteId::BattleNet);
    for (status, on, want) in [
        (200, json!(true), Ok(SessionStatus::Connected)),
        (401, json!(false), Ok(SessionStatus::Disconnected)),
        (503, json!(null), Err(StoreError::Network)),
        (
            401,
            json!(true),
            Err(StoreError::StoreChanged {
                what: "session Battle.net",
            }),
        ),
        (
            200,
            json!(null),
            Err(StoreError::StoreChanged {
                what: "session Battle.net",
            }),
        ),
    ] {
        let reply = Reply::Value(json!({ "status": status, "on": on }));
        world
            .lock()
            .unwrap()
            .replies
            .insert(battlenet::SESSION_JS, [reply].into());
        assert_eq!(bnet.session(&account).await, want, "{status} {on}");
    }
}

/// Conditions de GOG non vérifiées : la page s'ouvre nue, même avec un lien complet.
#[tokio::test(start_paused = true)]
async fn gog_opens_its_page_and_touches_nothing() {
    let link = "https://www.gog.com/en/redeem/AAAAA";
    let link = Revealed::Link(ActivationLink::new(link.into()).unwrap());
    for key in [code(), HeldKey::new(link)] {
        let world = Shared::default();
        let gog = Shop::new(Arc::new(FakeBrowser(world.clone())), Gog);
        let account = AccountId::default();
        let call = Activation::activate(&gog, &account, &key);
        assert!(
            tokio::time::timeout(Duration::from_secs(30), call)
                .await
                .is_err()
        );
        let world = world.lock().unwrap();
        assert_eq!(world.visited, ["https://www.gog.com/en/redeem"]);
        assert!(world.evals.is_empty());
    }
}

#[test]
fn only_the_exact_validation_address_escapes_the_payment_block() {
    let site = &battlenet::SITE;
    for ok in [
        "https://eu.checkout.battle.net/shop/checkout/key-claim",
        "https://eu.checkout.battle.net/shop/checkout/key-claim?keyCode=x",
        "https://us.battle.net/shop/checkout/key-claim",
    ] {
        assert!(is_key_claim(&Url::parse(ok).unwrap()), "{ok}");
        assert!(
            site.allows_request(ok) && site.allows(&Url::parse(ok).unwrap()),
            "{ok}"
        );
    }
    for ko in [
        "https://eu.checkout.battle.net/shop/checkout",
        "https://eu.checkout.battle.net/shop/checkout/key-claim/pay",
        "https://eu.checkout.battle.net/shop/checkout/key-claim/",
        "https://eu.checkout.battle.net/shop/checkout/%6bey-claim",
        "https://eu.checkout.battle.net/shop/checkout/buy/1",
        "https://autre.checkout.battle.net/shop/checkout/key-claim",
        "http://eu.checkout.battle.net/shop/checkout/key-claim",
        "https://eu.checkout.battle.net:8443/shop/checkout/key-claim",
        "https://account.battle.net/wallet",
        "https://account.battle.net/payment/x",
    ] {
        assert!(!site.allows_request(ko), "{ko}");
        assert!(!site.allows(&Url::parse(ko).unwrap()), "{ko}");
    }
    assert!(site.allows(&Url::parse("https://account.battle.net/redeem").unwrap()));
}

// --- Vrai WebView2, caché ---

/// Page d'activation inventée. Compte les gestes que razzia ne doit jamais faire.
fn form(value: &str, extra: &str) -> String {
    format!(
        "<!doctype html><input id=product_key value='{value}'><input id=accept_ssa type=checkbox onclick='localStorage.coche = 1'>
         <button onclick='localStorage.valide = 1'>Continuer</button>
         <script>localStorage.clear(); const note = () => {{ localStorage.champ = product_key.value; }};
         product_key.addEventListener('input', () => {{ localStorage.saisies = Number(localStorage.saisies ?? 0) + 1; note(); }}); setInterval(note, 100);{extra}</script>"
    )
}

/// Ouvre la page, attend, puis la ferme comme le ferait l'utilisateur.
async fn play(
    lab: &Lab,
    key: &HeldKey,
    manner: &Manner,
    seconds: u64,
) -> (Result<Filled, StoreError>, Value) {
    let desk = Desk(Arc::new(Unseen(Webviews::new(app(), lab.root.clone()))));
    let close = close_after("/account/registerkey", seconds);
    let (out, ()) = tokio::join!(activate(&desk, &LOCAL, &lab.account, manner, key), close);
    serve("/activation-bilan", "<p>x</p>".into());
    let url = Url::parse("https://fixture.localhost/activation-bilan").unwrap();
    let tab = desk.shown(&LOCAL, &lab.account, url).await.unwrap();
    let js = "return ['champ', 'saisies', 'coche', 'valide'].map(k => localStorage[k] ?? null);";
    let seen = tab.read("bilan", Value::Null, js, |_: &Value| true).await;
    tab.close().await;
    (out, seen.unwrap())
}

/// Un seul test : la page d'activation a la même adresse dans tous les cas.
#[tokio::test(flavor = "multi_thread")]
async fn the_real_field_is_filled_once_and_nothing_is_validated() {
    let lab = Lab::new("activation");
    let path = "/account/registerkey";
    let run = async |body: String, key: HeldKey, manner: Manner, seconds| {
        serve(path, body);
        play(&lab, &key, &manner, seconds).await
    };
    let (out, seen) = run(form("", ""), code(), fill_steam(), 4).await;
    assert_eq!(
        (out, seen),
        (Ok(Filled::Yes), json!([KEY, "1", null, null]))
    );

    // Effacé par l'utilisateur ou par la page : jamais rempli de nouveau.
    let clears = "product_key.addEventListener('input', () => setTimeout(() => { product_key.value = ''; }, 300), { once: true });";
    let (out, seen) = run(form("", clears), code(), fill_steam(), 5).await;
    assert_eq!((out, seen), (Ok(Filled::Yes), json!(["", "1", null, null])));

    let (out, seen) = run(form("deja", ""), code(), fill_steam(), 4).await;
    assert_eq!(
        (out, seen),
        (Ok(Filled::No), json!(["deja", null, null, null]))
    );

    let erased = code();
    erased.erase();
    let (out, seen) = run(form("", ""), erased, fill_steam(), 4).await;
    assert_eq!((out, seen), (Ok(Filled::No), json!(["", null, null, null])));

    let copy = Manner {
        fill: false,
        ..fill_steam()
    };
    let (out, seen) = run(form("", ""), code(), copy, 4).await;
    assert_eq!((out, seen), (Ok(Filled::No), json!(["", null, null, null])));

    // Deux champs : on ne sait pas lequel.
    let twice = "document.body.insertAdjacentHTML('beforeend', '<input id=product_key>');";
    let (out, _) = run(form("", twice), code(), fill_steam(), 4).await;
    assert_eq!(out, Ok(Filled::No));
    lab.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_payment_is_recognised_on_a_real_page() {
    let lab = Lab::new("paiement");
    let desk = Desk(Arc::new(Unseen(Webviews::new(app(), lab.root.clone()))));
    for (n, (body, want)) in [
        (
            "<header>Solde 12,00 €</header><main>Saisissez votre code</main>",
            false,
        ),
        ("<main>Code accepté. Bon jeu en 2027 !</main>", false),
        ("<main>Total : 19,99 €</main>", true),
        ("<main>Total <b>19,99</b> <i>EUR</i></main>", true),
        ("<main>$ 5</main>", true),
        ("<main>Total : 0,00 €</main>", true),
        ("<main>Choisissez un moyen de paiement</main>", true),
        ("<main><input autocomplete=cc-number></main>", true),
        (
            "<main><p style='display:none'>19,99 €</p>Merci</main>",
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("/paiement-{n}");
        serve(
            &path,
            format!("<!doctype html><meta charset=utf-8><body>{body}</body>"),
        );
        let url = Url::parse(&format!("https://fixture.localhost{path}")).unwrap();
        let tab = desk.shown(&LOCAL, &lab.account, url).await.unwrap();
        let seen: bool = tab
            .read("page", Value::Null, PAYMENT_JS, |_| true)
            .await
            .unwrap();
        assert_eq!(seen, want, "{body}");
        tab.close().await;
    }
    lab.done().await;
}

#[test]
fn every_platform_has_one_exact_page() {
    for platform in [KeyPlatform::Steam, KeyPlatform::Gog, KeyPlatform::BattleNet] {
        let page = keys::page(platform).unwrap();
        assert!(page.path.starts_with('/') && page.field.starts_with('#'));
    }
    assert_eq!(keys::page(KeyPlatform::Unknown), None);
}
