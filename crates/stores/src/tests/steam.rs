//! Steam est reporté : rien ne se connecte, rien ne clique.

use super::*;
use crate::steam::{SITE, Steam};

fn bench() -> (Shared, Steam) {
    let world = Shared::default();
    let steam = Steam(Arc::new(FakeBrowser(world.clone())));
    (world, steam)
}

#[tokio::test(start_paused = true)]
async fn no_operation_opens_a_page_or_asks_the_guard() {
    let (world, steam) = bench();
    let (account, offer) = (AccountId::default(), offer(StoreId::Steam, "42"));
    let guard = TestGuard::default();
    let session = steam.session(&account).await;
    assert_eq!(session, Ok(SessionStatus::Disconnected));
    assert!(steam.login(&account).await.is_err());
    let unknown = StoreError::Action(ActionReason::SessionExpired);
    let owned = steam.owns(&account, &offer).await;
    assert_eq!(owned, Err(unknown.clone()));
    let seen = steam.inspect(&account, &offer).await;
    assert_eq!(seen, Err(unknown.clone()));
    let claimed = steam.claim(&account, &offer, &guard).await;
    assert_eq!(claimed, Err(unknown));
    assert!(guard.proofs.lock().unwrap().is_empty());
    assert_eq!(world.lock().unwrap().opened, 0);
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
