//! The path of an offer, up to the click or its refusal.

use super::bench::*;
use crate::Clock;
use chrono::TimeDelta;
use razzia_contracts::{
    api::*,
    money::Money,
    offer::*,
    policy::{CLICK_POLICY, ClickPolicy},
    proof::FreeProof,
    store::*,
};
use razzia_fakes::Call;
use std::{sync::atomic::Ordering, time::Duration};

fn total(raw: Option<&str>) -> FreeProof {
    FreeProof::Total {
        raw: raw.map(str::to_owned),
    }
}

fn giveaway(offer: &Offer) -> FreeProof {
    FreeProof::GogGiveaway {
        announced_product_id: offer.product_ref.clone(),
        announced_title: offer.title.clone(),
        announced_slug: "game".into(),
        ends_at: offer.ends_at.unwrap(),
        giveaway_count: 1,
        banner_title: offer.title.clone(),
        banner_slug: "game".into(),
        banner_has_payment_link: false,
    }
}

fn one_epic_offer() -> (World, Offer) {
    let world = World::new();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    (world, offer)
}

#[tokio::test(start_paused = true)]
async fn free_games_are_acquired_once_and_announced_together() {
    let world = World::new();
    let offers = ["a", "b"].map(|r| world.offer(StoreId::Epic, r));
    world.publish(offers.clone());
    let b = world.start();
    b.first_check().await;
    b.next_check().await;
    assert_eq!(b.clicks(), 2);
    let items = offers.iter().map(|o| (o.kind, o.title.clone())).collect();
    assert_eq!(b.shell.notices(), [Notice::Acquired { items }]);
    let history = b.engine.get_history().await.unwrap();
    assert_eq!(history.items.len(), 2);
    let total = Money {
        minor: 2 * 1999,
        currency: "EUR".into(),
    };
    assert_eq!(history.saved, [total]);
    for phase in [Phase::Checking, Phase::Claiming, Phase::Idle] {
        assert!(b.shell.saw(phase), "{phase:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_total_that_is_not_zero_is_never_clicked() {
    for (raw, reason) in [
        (Some("4,99 €"), FailureReason::TotalNotZero),
        (Some("0,01 €"), FailureReason::TotalNotZero),
        (Some("Gratuit"), FailureReason::TotalUnreadable),
        (Some(""), FailureReason::TotalUnreadable),
        (None, FailureReason::TotalUnreadable),
    ] {
        let (world, offer) = one_epic_offer();
        world.epic.fake.edit(|s| s.proof = total(raw));
        let b = world.start();
        b.first_check().await;
        assert_eq!(b.clicks(), 0, "{raw:?}");
        assert_eq!(b.state(&offer), failed(reason), "{raw:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_offer_is_retried_once_per_check_three_times_at_most() {
    let (world, offer) = one_epic_offer();
    world.epic.fake.edit(|s| s.proof = total(None));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.epic.count(Call::Claim), 1);
    b.next_check().await;
    assert_eq!(b.epic.count(Call::Claim), 2);
    for _ in 0..6 {
        b.next_check().await;
    }
    assert_eq!(b.epic.count(Call::Claim), 4);
    assert_eq!(b.state(&offer), failed(FailureReason::TotalUnreadable));
    assert_eq!(b.clicks(), 0);
}

#[tokio::test(start_paused = true)]
async fn an_offer_ending_during_the_claim_is_not_clicked() {
    let (world, offer) = one_epic_offer();
    let clock = world.clock.clone();
    world
        .epic
        .before_permit(move || clock.jump(TimeDelta::days(11)));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.clicks(), 0);
    assert_eq!(b.state(&offer), state(OfferState::Expired));
}

#[tokio::test(start_paused = true)]
async fn an_owned_game_is_left_alone() {
    let (world, offer) = one_epic_offer();
    world.epic.fake.edit(|s| {
        s.owned.insert("a".into());
    });
    let b = world.start();
    b.first_check().await;
    b.next_check().await;
    assert_eq!(b.state(&offer), state(OfferState::AlreadyOwned));
    assert_eq!(b.epic.count(Call::Claim), 0);
    assert!(b.acquired().await.is_empty());
    assert_eq!(b.shell.notices(), []);
}

#[tokio::test(start_paused = true)]
async fn an_expired_session_asks_once_then_resumes_after_login() {
    let world = World::new();
    let offers = ["a", "b"].map(|r| world.offer(StoreId::Epic, r));
    let b = world.start();
    b.engine.login(StoreId::Epic).await.unwrap();
    b.publish(offers.clone());
    b.epic
        .fake
        .edit(|s| s.session = Ok(SessionStatus::Disconnected));
    b.first_check().await;
    b.next_check().await;
    for offer in &offers {
        assert_eq!(b.state(offer), action(ActionReason::SessionExpired));
    }
    assert_eq!(b.snapshot().await.accounts[0].state, AccountState::Expired);
    let asked = Notice::Action {
        store: StoreId::Epic,
        item: None,
        reason: ActionReason::SessionExpired,
    };
    assert_eq!(b.shell.notices(), [asked]);
    assert_eq!(b.epic.count(Call::Claim), 0);
    // Written once, when it is seen, however many checks follow.
    let sql = "SELECT count(*), max(detail) FROM journal WHERE code = 'logged_out'";
    let written: (i64, String) = {
        let db = b.engine.db.conn();
        db.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
    };
    assert_eq!(written, (1, "epic".into()));

    b.engine.login(StoreId::Epic).await.unwrap();
    minutes(3).await;
    assert_eq!(b.clicks(), 2);
    assert_eq!(b.acquired().await.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_session_lost_during_the_claim_is_not_a_failure() {
    let (world, offer) = one_epic_offer();
    world
        .epic
        .fake
        .edit(|s| s.before_click = Some(StoreError::Action(ActionReason::SessionExpired)));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.state(&offer), action(ActionReason::SessionExpired));
    assert_eq!(b.shell.notices().len(), 1);
    assert_eq!(b.clicks(), 0);
}

#[tokio::test(start_paused = true)]
async fn an_account_never_connected_is_told_not_nagged() {
    let (world, offer) = one_epic_offer();
    world
        .epic
        .fake
        .edit(|s| s.session = Ok(SessionStatus::Disconnected));
    let b = world.start();
    b.first_check().await;
    b.next_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    let offers = vec![(StoreId::Epic, offer.kind, offer.title.clone())];
    assert_eq!(b.shell.notices(), [Notice::Available { offers }]);
    assert_eq!(
        b.snapshot().await.accounts[0].state,
        AccountState::Disconnected
    );
}

#[tokio::test(start_paused = true)]
async fn a_captcha_waits_for_the_user_and_is_announced_once() {
    let (world, offer) = one_epic_offer();
    world
        .epic
        .fake
        .edit(|s| s.before_click = Some(StoreError::Action(ActionReason::Captcha)));
    let b = world.start();
    b.first_check().await;
    b.next_check().await;
    b.next_check().await;
    assert_eq!(b.state(&offer), action(ActionReason::Captcha));
    assert_eq!(b.epic.count(Call::Claim), 1);
    let asked = Notice::Action {
        store: StoreId::Epic,
        item: Some((offer.kind, offer.title.clone())),
        reason: ActionReason::Captcha,
    };
    assert_eq!(b.shell.notices(), std::slice::from_ref(&asked));

    // Window closed without doing anything, then game added by hand.
    b.engine.open_offer(offer.id.clone()).await.unwrap();
    assert_eq!(b.state(&offer), action(ActionReason::Captcha));
    b.epic.fake.edit(|s| {
        s.owned.insert("a".into());
    });
    b.engine.open_offer(offer.id.clone()).await.unwrap();
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    b.next_check().await;
    assert_eq!(b.shell.notices(), [asked]);
    assert_eq!(b.clicks(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_network_cut_before_the_click_is_retried_at_the_next_check() {
    let (world, offer) = one_epic_offer();
    world
        .epic
        .fake
        .edit(|s| s.before_click = Some(StoreError::Network));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.state(&offer), failed(FailureReason::Network));
    b.epic.fake.edit(|s| s.before_click = None);
    minutes(60).await;
    assert_eq!(b.epic.count(Call::Claim), 1, "not before the next check");
    b.next_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_network_cut_after_the_click_is_never_clicked_again() {
    let (world, offer) = one_epic_offer();
    world
        .epic
        .fake
        .edit(|s| s.after_click = Some(StoreError::Network));
    let epic = world.epic.clone();
    world
        .epic
        .before_permit(move || epic.fake.edit(|s| s.owns_error = Some(StoreError::Network)));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
    assert_eq!(b.clicks(), 1);
    b.epic.fake.edit(|s| s.owns_error = None);
    b.next_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    assert_eq!(b.acquired().await, [offer.id]);
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_game_listed_late_is_acquired_and_stays_claiming_meanwhile() {
    let (world, offer) = one_epic_offer();
    world.epic.late_reads.store(2, Ordering::Relaxed);
    let b = world.start();
    while b.clicks() == 0 {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let reads = b.epic.count(Call::Owns);
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert_eq!(b.epic.count(Call::Owns), reads + 2);
    assert_eq!(b.state(&offer), state(OfferState::Claiming));
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(b.epic.count(Call::Owns), reads + 3);
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    b.next_check().await;
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.epic.count(Call::Claim), 1);
    let items = vec![(offer.kind, offer.title.clone())];
    assert_eq!(b.shell.notices(), [Notice::Acquired { items }]);
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_is_proven_by_the_library_then_settled() {
    let (world, offer) = one_epic_offer();
    world
        .epic
        .fake
        .edit(|s| s.after_click = Some(StoreError::Network));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    let calls = b.epic.fake.calls();
    assert!(calls.ends_with(&[Call::FinalClick, Call::Owns, Call::Settle]));
    b.next_check().await;
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.epic.count(Call::Claim), 1);
}

#[tokio::test(start_paused = true)]
async fn a_click_without_the_game_is_never_repeated() {
    let (world, offer) = one_epic_offer();
    world.epic.fake.edit(|s| s.click_grants = false);
    let b = world.start();
    b.first_check().await;
    for _ in 0..4 {
        assert_eq!(b.state(&offer), action(ActionReason::CheckPossession));
        b.next_check().await;
    }
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.shell.notices().len(), 1);
    minutes(11 * 24 * 60).await;
    assert_eq!(b.state(&offer), state(OfferState::Expired));
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_offer_that_returns_later_gets_a_new_cycle() {
    let (world, offer) = one_epic_offer();
    world.epic.fake.edit(|s| s.click_grants = false);
    let b = world.start();
    b.first_check().await;
    minutes(11 * 24 * 60).await;
    assert_eq!(b.state(&offer), state(OfferState::Expired));

    b.epic.fake.edit(|s| s.click_grants = true);
    b.publish([b.offer(StoreId::Epic, "a")]);
    b.next_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    assert_eq!(b.clicks(), 2);
    let calls = b.epic.fake.calls();
    let claim = calls.iter().rposition(|c| *c == Call::Claim).unwrap();
    assert_eq!(calls[claim - 1], Call::Owns);
}

#[tokio::test(start_paused = true)]
async fn a_mystery_game_is_shown_but_never_touched() {
    let world = World::new();
    let now = world.clock.now();
    let mystery = Offer {
        kind: OfferKind::Mystery,
        starts_at: Some(now + TimeDelta::hours(2)),
        ends_at: Some(now + TimeDelta::hours(26)),
        ..world.offer(StoreId::Epic, "mystery")
    };
    world.publish([mystery.clone()]);
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.snapshot().await.upcoming.len(), 1);
    b.next_check().await;
    assert_eq!(b.snapshot().await.current.len(), 1);
    assert_eq!(b.state(&mystery), state(OfferState::Detected));
    assert_eq!(b.epic.fake.calls(), []);

    // The real game takes the place of the slot.
    b.publish([b.offer(StoreId::Epic, "revealed")]);
    b.next_check().await;
    assert_eq!(b.state(&mystery), state(OfferState::Expired));
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn notify_mode_announces_once_and_never_claims() {
    let world = World::new();
    let offer = world.offer(StoreId::Steam, "42");
    world.publish([offer.clone()]);
    let b = world.start();
    b.first_check().await;
    b.next_check().await;
    let offers = vec![(StoreId::Steam, offer.kind, offer.title.clone())];
    assert_eq!(b.shell.notices(), [Notice::Available { offers }]);
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    assert_eq!(b.steam.count(Call::Claim), 0);

    b.steam.fake.edit(|s| {
        s.owned.insert("42".into());
    });
    b.engine.open_offer(offer.id.clone()).await.unwrap();
    assert_eq!(b.acquired().await, [offer.id]);
}

#[tokio::test(start_paused = true)]
async fn a_disabled_store_is_never_contacted_nor_shown() {
    let (world, offer) = one_epic_offer();
    let b = world.start_with(|s| s.modes.epic = StoreMode::Off);
    b.first_check().await;
    assert_eq!(b.epic.fake.calls(), []);
    assert_eq!(b.snapshot().await.current, []);
    let asked = b.discovery.inner.asked.lock().unwrap().clone();
    assert_eq!(asked, [vec![StoreId::Gog, StoreId::Steam]]);
    assert!(b.engine.db.offer(&offer.id).unwrap().is_none());

    b.engine.save_settings(settings(|_| ())).await.unwrap();
    minutes(3).await;
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

#[tokio::test(start_paused = true)]
async fn no_source_is_searched_when_every_store_is_off() {
    let (world, _) = one_epic_offer();
    let off = StoreMode::Off;
    let modes = StoreModes {
        epic: off,
        gog: off,
        steam: off,
    };
    let b = world.start_with(|s| s.modes = modes);
    b.first_check().await;
    assert_eq!(b.searches(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_dry_run_goes_to_the_button_and_never_clicks() {
    let (mut world, offer) = one_epic_offer();
    world.policy = ClickPolicy::Never;
    let b = world.start();
    b.first_check().await;
    b.next_check().await;
    assert!(b.epic.count(Call::Claim) >= 1);
    assert_eq!(b.clicks(), 0);
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    assert!(b.snapshot().await.dry_run);
    assert_eq!(b.shell.notices(), []);
}

#[test]
fn production_uses_the_shared_lock() {
    assert_eq!(crate::Config::new("1").policy, CLICK_POLICY);
}

/// Trial compiled for `epic:a` only.
fn trial() -> World {
    let mut world = World::new();
    world.policy = ClickPolicy::Only("epic:a");
    world
}

#[tokio::test(start_paused = true)]
async fn a_trial_clicks_its_offer_and_still_announces_a_simulation() {
    let world = trial();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
    assert!(b.snapshot().await.dry_run);
    let traced: String = b
        .engine
        .db
        .conn()
        .query_row(
            "SELECT detail FROM journal WHERE code = 'click_policy'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(traced, "only epic:a");
}

#[tokio::test(start_paused = true)]
async fn a_trial_only_simulates_another_offer_or_store() {
    for (store, reference) in [
        (StoreId::Epic, "b"),
        (StoreId::Epic, "a-deluxe"),
        (StoreId::Gog, "a"),
        (StoreId::Steam, "a"),
    ] {
        let world = trial();
        let offer = world.offer(store, reference);
        world.publish([offer.clone()]);
        for probe in world.stores() {
            let proof = match store {
                StoreId::Gog => giveaway(&offer),
                _ => total(Some("0,00 €")),
            };
            probe.fake.edit(|s| s.proof = proof);
        }
        let b = world.start_with(|s| s.modes.steam = StoreMode::Auto);
        b.first_check().await;
        let claims: usize = b.stores().iter().map(|s| s.count(Call::Claim)).sum();
        assert_eq!(claims, 1, "{}", offer.id);
        assert_eq!(b.clicks(), 0, "{}", offer.id);
        assert_eq!(b.state(&offer), state(OfferState::Confirmed));
        assert_eq!(b.shell.notices(), []);
    }
}

#[tokio::test(start_paused = true)]
async fn a_trial_clicks_one_of_two_offers_in_a_row() {
    // The allowed offer goes before the other one, then after it.
    for other in ["b", "0"] {
        let world = trial();
        let offers = ["a", other].map(|r| world.offer(StoreId::Epic, r));
        world.publish(offers.clone());
        let b = world.start();
        b.first_check().await;
        b.next_check().await;
        assert!(b.epic.count(Call::Claim) >= 3);
        assert_eq!(b.clicks(), 1);
        assert_eq!(b.state(&offers[0]), state(OfferState::Acquired));
        assert_eq!(b.state(&offers[1]), state(OfferState::Confirmed));
    }
}

#[tokio::test(start_paused = true)]
async fn a_trial_never_clicks_again_in_a_second_cycle() {
    let world = trial();
    let offer = world.offer(StoreId::Epic, "a");
    world.publish([offer.clone()]);
    world.epic.fake.edit(|s| s.click_grants = false);
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.clicks(), 1);
    minutes(11 * 24 * 60).await;
    assert_eq!(b.state(&offer), state(OfferState::Expired));

    let claims = b.epic.count(Call::Claim);
    b.publish([b.offer(StoreId::Epic, "a")]);
    b.next_check().await;
    assert!(b.epic.count(Call::Claim) > claims);
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_claimed_before_the_first_run_is_over() {
    let (world, offer) = one_epic_offer();
    let b = world.start_with(|s| s.onboarding_done = false);
    b.first_check().await;
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    assert_eq!(b.epic.count(Call::Claim), 0);
    assert_eq!(b.shell.notices(), []);
    b.engine.save_settings(settings(|_| ())).await.unwrap();
    minutes(3).await;
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_settle_keeps_the_game_and_asks_for_the_opt_out() {
    let world = World::new();
    let offer = world.offer(StoreId::Gog, "7");
    world.publish([offer.clone()]);
    world.gog.fake.edit(|s| {
        s.proof = FreeProof::GogGiveaway {
            announced_product_id: "7".into(),
            announced_title: "Game 7".into(),
            announced_slug: "game_7".into(),
            ends_at: offer.ends_at.unwrap(),
            giveaway_count: 1,
            banner_title: "Game 7".into(),
            banner_slug: "game_7".into(),
            banner_has_payment_link: false,
        };
        s.settle = Err(StoreError::StoreChanged { what: "cases" });
    });
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.clicks(), 1);
    assert_eq!(b.acquired().await, std::slice::from_ref(&offer.id));
    let shown = b.snapshot().await.current[0].clone();
    assert_eq!(shown.action, Some(ActionReason::MarketingOptOut));
    let notices = b.shell.notices();
    assert_eq!(notices.len(), 2, "action, then acquired game: {notices:?}");

    for _ in 0..6 {
        b.next_check().await;
    }
    assert_eq!(b.gog.count(Call::Settle), 4);
    assert_eq!(b.shell.notices(), notices);

    b.gog.fake.edit(|s| s.settle = Ok(()));
    b.engine.open_offer(offer.id.clone()).await.unwrap();
    let shown = b.snapshot().await.current[0].clone();
    assert_eq!((shown.state, shown.action), (OfferState::Acquired, None));
    assert_eq!(b.clicks(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_offer_that_needs_the_store_page_is_inspected() {
    let (world, offer) = one_epic_offer();
    *world.discovery.inner.confirmation.lock().unwrap() = Some(Ok(Confirmation::NeedsStorePage));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.epic.count(Call::Inspect), 1);
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

#[tokio::test(start_paused = true)]
async fn a_rejected_offer_never_reaches_the_store() {
    let (world, offer) = one_epic_offer();
    let rejected = Confirmation::Rejected(FailureReason::NotFreeToKeep);
    *world.discovery.inner.confirmation.lock().unwrap() = Some(Ok(rejected));
    let b = world.start();
    b.first_check().await;
    assert_eq!(b.state(&offer), failed(FailureReason::NotFreeToKeep));
    assert_eq!(b.epic.fake.calls(), []);
}

#[tokio::test(start_paused = true)]
async fn unknown_terms_wait_for_the_user_before_or_after_the_click() {
    let refused = Some(StoreError::Action(ActionReason::AcceptTerms));
    for clicked in [false, true] {
        let (world, offer) = one_epic_offer();
        world.epic.fake.edit(|s| {
            s.click_grants = false;
            if clicked {
                s.after_click = refused.clone();
            } else {
                s.before_click = refused.clone();
            }
        });
        let b = world.start();
        for _ in 0..3 {
            b.next_check().await;
        }
        assert_eq!(b.state(&offer), action(ActionReason::AcceptTerms));
        assert_eq!(b.shell.notices().len(), 1);
        b.epic.fake.edit(|s| {
            s.owned.insert("a".into());
        });
        b.engine.open_offer(offer.id.clone()).await.unwrap();
        assert_eq!(b.state(&offer), state(OfferState::Acquired));
        assert_eq!(b.epic.count(Call::Claim), 1);
        assert_eq!(b.clicks(), usize::from(clicked));
    }
}

#[tokio::test(start_paused = true)]
async fn an_undated_offer_ends_after_two_healthy_reports_without_it() {
    for clicked in [false, true] {
        let world = World::new();
        let offer = Offer {
            ends_at: None,
            sources: vec![SourceId::GamerPower],
            ..world.offer(StoreId::Epic, "a")
        };
        world.publish([offer.clone()]);
        world.epic.fake.edit(|s| s.click_grants = false);
        let b = world.start_with(|s| {
            if !clicked {
                s.modes.epic = StoreMode::Notify;
            }
        });
        b.first_check().await;
        let before = b.state(&offer);
        b.publish([]);
        b.next_check().await;
        assert_eq!(b.state(&offer), before, "one absence");
        // A failing source proves nothing.
        b.sources_fail(vec![SourceFailure {
            source: SourceId::GamerPower,
            reason: FailureReason::Network,
        }]);
        b.next_check().await;
        assert_eq!(b.state(&offer), before, "failing source");
        b.sources_fail(vec![]);
        // Seen once more: the count starts again from zero.
        b.publish([offer.clone()]);
        b.next_check().await;
        b.publish([]);
        b.next_check().await;
        assert_eq!(b.state(&offer), before, "seen in between");
        b.next_check().await;
        assert_eq!(b.state(&offer), state(OfferState::Expired));
        assert_eq!(b.clicks(), usize::from(clicked));
    }
}

fn needs_page(world: &World) {
    *world.discovery.inner.confirmation.lock().unwrap() = Some(Ok(Confirmation::NeedsStorePage));
}

#[tokio::test(start_paused = true)]
async fn the_store_page_is_opened_as_little_as_possible() {
    // Notify only: once at detection.
    let (world, _) = one_epic_offer();
    needs_page(&world);
    let b = world.start_with(|s| s.modes.epic = StoreMode::Notify);
    for _ in 0..4 {
        b.next_check().await;
    }
    assert_eq!(b.epic.count(Call::Inspect), 1);
    assert_eq!(b.shell.notices().len(), 1);

    // Confirmed before the end of the first run, then read again once just before the claim.
    let (world, offer) = one_epic_offer();
    needs_page(&world);
    let b = world.start_with(|s| s.onboarding_done = false);
    b.first_check().await;
    b.next_check().await;
    assert_eq!(b.epic.count(Call::Inspect), 1);
    b.engine.save_settings(settings(|_| ())).await.unwrap();
    b.next_check().await;
    b.next_check().await;
    assert_eq!(b.epic.count(Call::Inspect), 2);
    assert_eq!(b.state(&offer), state(OfferState::Acquired));
}

#[tokio::test(start_paused = true)]
async fn an_expired_session_is_seen_before_any_inspection() {
    let world = World::new();
    needs_page(&world);
    let b = world.start();
    b.engine.login(StoreId::Epic).await.unwrap();
    b.publish(["a", "b", "c"].map(|r| b.offer(StoreId::Epic, r)));
    b.epic
        .fake
        .edit(|s| s.session = Ok(SessionStatus::Disconnected));
    b.first_check().await;
    b.next_check().await;
    assert_eq!(b.epic.count(Call::Inspect), 0);
    assert_eq!(b.shell.notices().len(), 1);
    b.engine.login(StoreId::Epic).await.unwrap();
    b.first_check().await;
    assert_eq!(b.clicks(), 3);
    assert_eq!(b.epic.count(Call::Inspect), 3);
}
