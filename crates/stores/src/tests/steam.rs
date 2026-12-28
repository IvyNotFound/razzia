//! Steam : connexion et possession. Rien ne s'ajoute tout seul, connecté ou non.

use super::*;
use crate::steam::*;
use razzia_contracts::humble::{Activation, Known};

fn bench() -> (Shared, Steam) {
    let world = Shared::default();
    let steam = Steam::new(Arc::new(FakeBrowser(world.clone())));
    set(&world, SESSION_JS, json!({ "info": true, "id": true }));
    set(&world, OWNED_JS, json!({ "status": 200, "owned": true }));
    let games = json!([["42", "Jeu Inventé™"], ["43", "Double"], ["44", "double"]]);
    set(&world, SEARCH_JS, json!({ "status": 200, "games": games }));
    (world, steam)
}

fn set(world: &Shared, script: &'static str, v: Value) {
    let queue = [Reply::Value(v)].into();
    world.lock().unwrap().replies.insert(script, queue);
}

#[tokio::test(start_paused = true)]
async fn a_connected_account_never_leads_to_a_claim() {
    let (world, steam) = bench();
    let (account, offer) = (AccountId::default(), offer(StoreId::Steam, "42"));
    let guard = TestGuard::default();
    assert_eq!(steam.session(&account).await, Ok(SessionStatus::Connected));
    let opened = world.lock().unwrap().opened;
    let claimed = steam.claim(&account, &offer, &guard).await;
    assert!(matches!(claimed, Err(StoreError::Internal(_))));
    assert!(guard.proofs.lock().unwrap().is_empty());
    assert_eq!(world.lock().unwrap().opened, opened);
}

#[tokio::test(start_paused = true)]
async fn the_session_needs_two_signs_that_agree() {
    for (info, id, want) in [
        (json!(true), json!(true), Some(SessionStatus::Connected)),
        (
            json!(false),
            json!(false),
            Some(SessionStatus::Disconnected),
        ),
        (json!(true), json!(false), None),
        (json!(false), json!(true), None),
        (json!(null), json!(true), None),
        (json!(true), json!(null), None),
    ] {
        let (world, steam) = bench();
        set(&world, SESSION_JS, json!({ "info": info, "id": id }));
        let out = steam.session(&AccountId::default()).await;
        match want {
            Some(status) => assert_eq!(out, Ok(status)),
            None => assert!(matches!(out, Err(StoreError::StoreChanged { .. }))),
        }
    }
}

/// Steam rend une bibliothèque vide à un inconnu : elle ne prouve rien.
#[tokio::test(start_paused = true)]
async fn ownership_is_read_only_when_connected() {
    let account = AccountId::default();
    let game = offer(StoreId::Steam, "42");
    let (world, steam) = bench();
    assert_eq!(steam.owns(&account, &game).await, Ok(Ownership::Owned));
    set(&world, OWNED_JS, json!({ "status": 200, "owned": false }));
    assert_eq!(steam.owns(&account, &game).await, Ok(Ownership::NotOwned));
    set(&world, OWNED_JS, json!({ "status": 200, "owned": null }));
    assert!(steam.owns(&account, &game).await.is_err());
    set(&world, OWNED_JS, json!({ "status": 200, "owned": false }));
    set(&world, SESSION_JS, json!({ "info": false, "id": false }));
    let expired = StoreError::Action(ActionReason::SessionExpired);
    assert_eq!(steam.owns(&account, &game).await, Err(expired.clone()));
    let title = steam.owns_title(&account, "Jeu Inventé").await;
    assert_eq!(title, Err(expired));
    let world = world.lock().unwrap();
    assert_eq!((world.open, world.shown), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn a_title_is_known_only_when_exactly_one_game_bears_it() {
    let account = AccountId::default();
    let (world, steam) = bench();
    for (title, want) in [
        ("Jeu inventé", Known::Yes),
        ("Double", Known::Unknown),
        ("Jeu", Known::Unknown),
        ("™", Known::Unknown),
    ] {
        assert_eq!(steam.owns_title(&account, title).await, Ok(want), "{title}");
    }
    set(&world, OWNED_JS, json!({ "status": 200, "owned": false }));
    let out = steam.owns_title(&account, "Jeu Inventé").await;
    assert_eq!(out, Ok(Known::No));
    set(&world, SEARCH_JS, json!({ "status": 200, "games": null }));
    assert!(steam.owns_title(&account, "Jeu Inventé").await.is_err());
}

#[tokio::test(start_paused = true)]
async fn the_user_window_shows_the_game_and_closes() {
    let (world, steam) = bench();
    world.lock().unwrap().user_closes = true;
    let account = AccountId::default();
    let game = offer(StoreId::Steam, "42");
    let out = steam.open_for_user(&account, Some(&game), None).await;
    assert_eq!(out, Ok(()));
    for ko in ["", "../cart", "4a"] {
        let bad = offer(StoreId::Steam, ko);
        let out = steam.open_for_user(&account, Some(&bad), None).await;
        assert!(out.is_err(), "{ko}");
        assert!(steam.owns(&account, &bad).await.is_err(), "{ko}");
    }
    let world = world.lock().unwrap();
    assert_eq!(world.visited, ["https://store.steampowered.com/app/42/"]);
    assert_eq!(world.open, 0);
}

#[test]
fn cart_and_checkout_are_blocked() {
    for ko in [
        "https://store.steampowered.com/cart/",
        "https://checkout.steampowered.com/checkout/",
        "https://evilsteampowered.com/",
    ] {
        assert!(!SITE.allows(&Url::parse(ko).unwrap()), "{ko}");
    }
}
