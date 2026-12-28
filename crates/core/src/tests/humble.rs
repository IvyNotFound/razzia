//! Clés Humble Bundle : consentement, liste, révélation, et une clé qui ne reste nulle part.

use super::bench::*;
use crate::Clock;
use chrono::TimeDelta;
use razzia_contracts::{api::*, humble::*, offer::*, site::SiteId, store::*};
use razzia_fakes::{
    Call,
    humble::{HumbleCall, KEY, item},
};
use std::time::Duration;
use tokio::time::sleep;

const STEAM: usize = 0;
const GOG: usize = 1;
const BATTLE_NET: usize = 2;

/// Humble activé, liste lue, champ rempli partout où c'est permis.
async fn bench() -> Bench {
    bench_with(fill_all).await
}

fn fill_all(s: &mut Settings) {
    let choices = &mut s.humble_activation;
    for choice in [&mut choices.steam, &mut choices.battle_net] {
        choice.mode = ActivationMode::Fill;
    }
}

async fn bench_with(edit: impl FnOnce(&mut Settings)) -> Bench {
    let b = World::new().start_with(|s| {
        s.humble_enabled = true;
        edit(s);
    });
    b.humble.edit(|s| {
        s.list = Ok(vec![
            item("steam", "Le Phare", KeyPlatform::Steam),
            item("gog", "Cap sur Orion", KeyPlatform::Gog),
            item("bnet", "Petite Forge", KeyPlatform::BattleNet),
            item("x", "Inconnu", KeyPlatform::Unknown),
        ])
    });
    b.engine.humble_list(true).await.unwrap();
    b
}

fn id(id: &str) -> HumbleItemId {
    HumbleItemId(id.into())
}

fn seconds(n: u64) -> Duration {
    Duration::from_secs(n)
}

impl Bench {
    async fn open(&self, item: &str) -> Result<Redeemed, ApiError> {
        self.engine.humble_open(id(item)).await
    }

    async fn key(&self) -> Option<KeyReady> {
        self.snapshot().await.humble.key
    }

    fn copies(&self) -> Vec<String> {
        self.shell.clipboard.lock().unwrap().clone().unwrap()
    }

    async fn item_state(&self, item: &str) -> HumbleState {
        let list = self.engine.humble_list(false).await.unwrap();
        let entry = list.entries.iter().find(|e| e.item.id == id(item));
        entry.unwrap().state
    }

    async fn site(&self, site: SiteId) -> Option<AccountView> {
        let accounts = self.snapshot().await.accounts;
        accounts.into_iter().find(|a| a.site == site)
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_reaches_humble_without_consent() {
    let b = World::new().start();
    b.first_check().await;
    let api = &b.engine;
    let refused = Err(ApiError::Internal);
    assert_eq!(api.humble_list(true).await.map(|_| ()), refused);
    assert_eq!(api.humble_list(false).await.map(|_| ()), refused);
    assert_eq!(b.open("steam").await.map(|_| ()), refused);
    assert_eq!(api.humble_copy_key().await, refused);
    assert_eq!(api.humble_confirm(id("steam"), true).await, refused);
    assert_eq!(api.login(SiteId::Humble).await, refused);
    assert_eq!(b.site(SiteId::Humble).await, None);
    assert_eq!(b.humble.calls(), []);
}

#[tokio::test(start_paused = true)]
async fn consent_is_dated_once_and_the_reminder_stays_off() {
    let b = World::new().start();
    let save = async |enabled: bool, date| {
        let settings = settings(|s| {
            (s.humble_enabled, s.humble_consent_at) = (enabled, date);
            s.humble_reminder = true;
        });
        b.engine.save_settings(settings).await.unwrap();
        let saved = b.snapshot().await.settings;
        assert!(!saved.humble_reminder);
        saved.humble_consent_at
    };
    let given = b.clock.now();
    // Une date venue de l'interface ne compte pas.
    let forged = Some(given - TimeDelta::days(400));
    assert_eq!(save(true, forged).await, Some(given));
    minutes(60).await;
    assert_eq!(save(true, None).await, Some(given));
    assert_eq!(save(false, Some(given)).await, None);
    assert_eq!(save(true, None).await, Some(b.clock.now()));
}

#[tokio::test(start_paused = true)]
async fn each_platform_has_its_own_consent() {
    let b = World::new().start();
    let fill = ActivationMode::Fill;
    let save = async |edit: fn(&mut ActivationChoices)| {
        let settings = settings(|s| edit(&mut s.humble_activation));
        b.engine.save_settings(settings).await.unwrap();
        let saved = b.snapshot().await.settings.humble_activation;
        [&saved.steam, &saved.gog, &saved.battle_net].map(|c| c.consent_at)
    };
    let first = Some(b.clock.now());
    assert_eq!(
        save(|c| c.steam.mode = ActivationMode::Fill).await,
        [first, None, None]
    );
    minutes(60).await;
    let second = Some(b.clock.now());
    let both = |c: &mut ActivationChoices| {
        (c.steam.mode, c.battle_net.mode) = (ActivationMode::Fill, ActivationMode::Fill);
        // Une date sans mode ne vaut pas accord.
        c.gog.consent_at = Some("2020-01-01T00:00:00Z".parse().unwrap());
    };
    assert_eq!(save(both).await, [first, None, second]);
    let modes = b.snapshot().await.settings.humble_activation;
    assert_eq!(modes.mode(KeyPlatform::BattleNet), fill);
    assert_eq!(modes.mode(KeyPlatform::Gog), ActivationMode::Copy);
    assert_eq!(modes.mode(KeyPlatform::Unknown), ActivationMode::Copy);
    assert_eq!(save(|_| ()).await, [None; 3]);
}

/// Par défaut, la page s'ouvre nue : rien n'y est rempli, rien n'est relu ensuite.
#[tokio::test(start_paused = true)]
async fn copy_mode_never_fills_nor_reads_the_platform() {
    let b = bench_with(|s| {
        s.humble_activation.battle_net.mode = ActivationMode::Fill;
        // Écrit à la main dans la base : GOG reste fermé.
        s.humble_activation.gog.mode = ActivationMode::Fill;
    })
    .await;
    for page in &b.activations {
        page.edit(|s| {
            s.owns = Ok(Known::Yes);
            s.delay = seconds(5);
        });
    }
    for (index, name) in [(STEAM, "steam"), (GOG, "gog")] {
        let (opened, ()) = tokio::join!(b.open(name), async {
            sleep(seconds(1)).await;
            // « Copier » est proposé dès l'ouverture.
            assert_eq!(b.key().await.unwrap().filled, Some(false));
            b.engine.humble_copy_key().await.unwrap();
        });
        assert_eq!(opened, Ok(Redeemed::ToCheck));
        assert_eq!(b.activations[index].calls(), [HumbleCall::Activate]);
        assert!(b.activations[index].filled.lock().unwrap().is_empty());
    }
    assert_eq!(b.open("bnet").await, Ok(Redeemed::Owned));
    assert_eq!(*b.activations[BATTLE_NET].filled.lock().unwrap(), [KEY]);
}

#[test]
fn settings_from_before_humble_are_still_read() {
    let old = r#"{"autostart":true,"check_interval_minutes":360,"notify_acquired":true,
        "notify_action":true,"modes":{"epic":"auto","gog":"auto","steam":"notify"},
        "onboarding_done":true}"#;
    let old: Settings = serde_json::from_str(old).unwrap();
    assert_eq!(old, settings(|_| ()));
}

#[tokio::test(start_paused = true)]
async fn humble_is_only_read_on_demand() {
    let b = bench().await;
    for _ in 0..4 {
        b.next_check().await;
    }
    b.engine.humble_list(false).await.unwrap();
    assert_eq!(b.humble.calls(), [HumbleCall::List]);
}

#[tokio::test(start_paused = true)]
async fn a_list_replaces_the_last_but_keeps_what_is_left_to_check() {
    let b = bench().await;
    b.open("steam").await.unwrap();
    b.engine.humble_confirm(id("gog"), true).await.unwrap();
    // Humble masque les clés révélées, et un jeu nouveau arrive.
    let expiry = KeyExpiry::On {
        date: "2027-01-31".parse().unwrap(),
    };
    let new = HumbleItem {
        expiry,
        keyless: true,
        ..item("new", "Nouveau", KeyPlatform::Gog)
    };
    let bnet = item("bnet", "Petite Forge", KeyPlatform::BattleNet);
    b.humble
        .edit(|s| s.list = Ok(vec![new.clone(), bnet.clone()]));
    let list = b.engine.humble_list(true).await.unwrap();
    assert_eq!(
        list.read_at.map(|d| d.timestamp()),
        Some(b.clock.now().timestamp())
    );
    let entry = |item, state| HumbleEntry { item, state };
    let steam = item("steam", "Le Phare", KeyPlatform::Steam);
    let expected = [
        entry(new, HumbleState::Available),
        entry(bnet, HumbleState::Available),
        entry(steam, HumbleState::ToCheck),
    ];
    assert_eq!(list.entries, expected);
    assert_eq!(b.engine.humble_list(false).await, Ok(list));
}

#[tokio::test(start_paused = true)]
async fn a_failed_read_keeps_the_old_list() {
    let b = bench().await;
    let old = b.engine.humble_list(false).await.unwrap();
    let twice = vec![item("a", "A", KeyPlatform::Gog); 2];
    let changed = StoreError::StoreChanged { what: "liste" };
    for (answer, expected) in [
        (Err(StoreError::Network), ApiError::Offline),
        (Err(changed), ApiError::StoreChanged),
        (Ok(twice), ApiError::StoreChanged),
        (
            Err(StoreError::Action(ActionReason::SessionExpired)),
            ApiError::Disconnected,
        ),
    ] {
        b.humble.edit(|s| s.list = answer);
        assert_eq!(b.engine.humble_list(true).await, Err(expected));
        assert_eq!(b.engine.humble_list(false).await, Ok(old.clone()));
    }
    let humble = b.site(SiteId::Humble).await.unwrap();
    assert_eq!(humble.state, AccountState::Expired);

    b.engine.signal(SystemSignal::NetworkDown).await;
    let calls = b.humble.calls().len();
    assert_eq!(b.engine.humble_list(true).await, Err(ApiError::Offline));
    assert_eq!(b.open("gog").await, Err(ApiError::Offline));
    assert_eq!(b.humble.calls().len(), calls);
}

#[tokio::test(start_paused = true)]
async fn humble_and_battle_net_accounts_connect_and_leave_nothing() {
    let b = bench().await;
    for site in [SiteId::Humble, SiteId::BattleNet] {
        b.engine.login(site).await.unwrap();
        assert_eq!(b.site(site).await.unwrap().state, AccountState::Connected);
    }
    b.open("bnet").await.unwrap();
    // Désactivé mais encore connecté : le compte reste visible, donc effaçable.
    b.engine.save_settings(settings(|_| ())).await.unwrap();
    assert_eq!(b.key().await, None);
    b.engine.logout(SiteId::Humble).await.unwrap();
    assert_eq!(b.site(SiteId::Humble).await, None);
    assert!(b.site(SiteId::BattleNet).await.is_some());
    assert!(b.humble.calls().contains(&HumbleCall::Logout));
    assert_eq!(b.engine.db.humble_list().unwrap(), HumbleList::default());

    b.humble.edit(|s| s.login = Ok(SessionStatus::Disconnected));
    let on = settings(|s| s.humble_enabled = true);
    b.engine.save_settings(on).await.unwrap();
    let closed = b.engine.login(SiteId::Humble).await;
    assert_eq!(closed, Err(ApiError::ClosedByUser));
}

#[tokio::test(start_paused = true)]
async fn a_revealed_key_fills_its_own_platform() {
    for (index, name) in [(STEAM, "steam"), (BATTLE_NET, "bnet")] {
        let b = bench().await;
        assert_eq!(b.open(name).await, Ok(Redeemed::ToCheck));
        for (i, page) in b.activations.iter().enumerate() {
            let filled = page.filled.lock().unwrap().clone();
            assert_eq!(filled, vec![KEY.to_owned(); usize::from(i == index)]);
        }
        assert_eq!(b.item_state(name).await, HumbleState::ToCheck);
        assert_eq!(b.key().await.unwrap().filled, Some(true));
    }
}

#[tokio::test(start_paused = true)]
async fn only_the_library_or_the_user_says_a_game_arrived() {
    let b = bench().await;
    b.open("steam").await.unwrap();
    b.engine.humble_confirm(id("steam"), false).await.unwrap();
    assert_eq!(b.item_state("steam").await, HumbleState::Available);
    assert!(b.key().await.is_some());
    b.engine.humble_confirm(id("steam"), true).await.unwrap();
    assert_eq!(b.item_state("steam").await, HumbleState::Owned);
    assert_eq!(b.key().await, None);

    for (owns, expected) in [
        (Err(StoreError::Network), Redeemed::ToCheck),
        (Ok(Known::No), Redeemed::ToCheck),
        (Ok(Known::Yes), Redeemed::Owned),
    ] {
        b.activations[BATTLE_NET].edit(|s| s.owns = owns);
        assert_eq!(b.open("bnet").await, Ok(expected));
        assert_eq!(b.key().await.is_some(), expected == Redeemed::ToCheck);
    }
    assert_eq!(b.item_state("bnet").await, HumbleState::Owned);
    let unknown = b.engine.humble_confirm(id("absent"), true).await;
    assert_eq!(unknown, Err(ApiError::UnknownOffer));
    assert_eq!(b.open("absent").await, Err(ApiError::UnknownOffer));
}

#[tokio::test(start_paused = true)]
async fn a_closed_page_without_a_key_changes_nothing() {
    let b = bench().await;
    for reveals in [Ok(None), Err(StoreError::ClosedByUser)] {
        b.humble.edit(|s| s.reveals = reveals);
        assert_eq!(b.open("steam").await, Ok(Redeemed::Nothing));
        assert_eq!(b.item_state("steam").await, HumbleState::Available);
        assert_eq!(b.key().await, None);
    }
    assert_eq!(b.activations[STEAM].calls(), []);
    let copied = b.engine.humble_copy_key().await;
    assert_eq!(copied, Err(ApiError::KeyExpired));
}

#[tokio::test(start_paused = true)]
async fn a_key_can_always_be_copied_when_its_page_fails() {
    let b = bench().await;
    b.activations[STEAM].edit(|s| s.activate = Err(StoreError::Network));
    b.activations[BATTLE_NET].edit(|s| s.activate = Ok(Filled::No));
    for name in ["steam", "bnet", "x"] {
        assert_eq!(b.open(name).await, Ok(Redeemed::ToCheck));
        assert_eq!(b.key().await.unwrap().filled, Some(false), "{name}");
        b.engine.humble_copy_key().await.unwrap();
    }
    assert_eq!(b.copies(), [KEY; 3]);
    *b.shell.clipboard.lock().unwrap() = Err(());
    let failed = b.engine.humble_copy_key().await;
    assert_eq!(failed, Err(ApiError::Internal));
}

#[tokio::test(start_paused = true)]
async fn a_key_lives_five_minutes_and_dies_with_the_session() {
    let b = bench().await;
    b.open("steam").await.unwrap();
    sleep(KEY_LIFETIME - seconds(1)).await;
    b.engine.humble_copy_key().await.unwrap();
    sleep(seconds(1)).await;
    assert_eq!(b.key().await, None);
    let late = b.engine.humble_copy_key().await;
    assert_eq!(late, Err(ApiError::KeyExpired));

    for signal in [
        SystemSignal::Locked,
        SystemSignal::Resumed,
        SystemSignal::Shutdown,
    ] {
        b.open("steam").await.unwrap();
        b.engine.signal(signal).await;
        assert_eq!(b.key().await, None, "{signal:?}");
    }
    b.open("steam").await.unwrap();
    b.engine.humble_forget_key().await.unwrap();
    assert_eq!(b.key().await, None);
    assert_eq!(b.copies().len(), 1);
}

/// La page d'activation attend une connexion : la clé s'efface quand même sous elle.
#[tokio::test(start_paused = true)]
async fn an_erased_key_never_reaches_an_open_page() {
    for lock in [true, false] {
        let b = bench().await;
        // Verrouillage bien avant la fin du délai, ou délai dépassé.
        let open = if lock {
            seconds(10)
        } else {
            KEY_LIFETIME + seconds(5)
        };
        b.activations[STEAM].edit(|s| s.delay = open);
        let (opened, ()) = tokio::join!(b.open("steam"), async {
            sleep(seconds(1)).await;
            assert_eq!(b.key().await.unwrap().filled, None);
            if lock {
                b.engine.signal(SystemSignal::Locked).await;
            }
        });
        assert_eq!(opened, Ok(Redeemed::ToCheck));
        assert!(b.activations[STEAM].filled.lock().unwrap().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn one_operation_at_a_time_but_the_key_stays_reachable() {
    let b = bench().await;
    b.activations[STEAM].edit(|s| s.delay = seconds(60));
    let (opened, ()) = tokio::join!(b.open("steam"), async {
        sleep(seconds(1)).await;
        let status = b.snapshot().await.humble;
        assert_eq!(status.task, Some(HumbleTask::Opening));
        let busy = ApiError::Busy;
        assert_eq!(b.open("gog").await, Err(busy));
        assert_eq!(b.engine.humble_list(true).await, Err(busy));
        assert_eq!(b.engine.login(SiteId::Humble).await, Err(busy));
        assert_eq!(b.engine.logout(SiteId::Humble).await, Err(busy));
        let confirmed = b.engine.humble_confirm(id("steam"), true).await;
        assert_eq!(confirmed, Err(busy));
        b.engine.humble_list(false).await.unwrap();
        b.engine.humble_copy_key().await.unwrap();
    });
    assert_eq!(opened, Ok(Redeemed::ToCheck));
    assert_eq!(b.snapshot().await.humble.task, None);

    // Un appel abandonné libère la place.
    b.humble.edit(|s| s.delay = seconds(60));
    let gone = tokio::time::timeout(seconds(1), b.open("gog")).await;
    assert!(gone.is_err());
    assert_eq!(b.snapshot().await.humble.task, None);
}

#[tokio::test(start_paused = true)]
async fn an_open_humble_page_never_delays_a_claim() {
    let world = World::new();
    let offers = [StoreId::Epic, StoreId::Gog].map(|s| world.offer(s, "7"));
    world.publish([offers[0].clone()]);
    let b = world.start_with(|s| s.humble_enabled = true);
    b.humble
        .edit(|s| s.list = Ok(vec![item("gog", "Orion", KeyPlatform::Gog)]));
    b.engine.humble_list(true).await.unwrap();
    // Fiche Humble puis page GOG, ouvertes pendant tout le contrôle.
    b.humble.edit(|s| s.delay = seconds(20));
    b.activations[GOG].edit(|s| s.delay = seconds(600));
    let (opened, ()) = tokio::join!(b.open("gog"), async {
        minutes(8).await;
        assert_eq!(b.state(&offers[0]), state(OfferState::Acquired));
        // Même profil : GOG attend sa fermeture, comme pour toute fenêtre de l'utilisateur.
        assert_eq!(b.gog.count(Call::Session), 0);
    });
    assert_eq!(opened, Ok(Redeemed::ToCheck));

    // Et un ajout en cours chez GOG passe avant la page d'activation.
    let world = World::new();
    world.publish([world.offer(StoreId::Gog, "7")]);
    world.gog.hang_at(Some(Point::Session));
    let b = world.start_with(|s| s.humble_enabled = true);
    b.humble
        .edit(|s| s.list = Ok(vec![item("gog", "Orion", KeyPlatform::Gog)]));
    b.engine.humble_list(true).await.unwrap();
    b.gog.reached().await;
    let waiting = tokio::time::timeout(seconds(30), b.open("gog")).await;
    assert!(waiting.is_err());
    assert_eq!(b.activations[GOG].calls(), []);
    b.engine.humble_copy_key().await.unwrap();
}

/// Section 4.C : même connecté, même réglé sur « auto » dans une vieille base, même après une
/// activation, Steam ne reçoit jamais de demande d'ajout.
#[tokio::test(start_paused = true)]
async fn a_steam_login_never_leads_to_a_claim() {
    let world = World::new();
    let offer = world.offer(StoreId::Steam, "42");
    world.publish([offer.clone()]);
    let b = world.start_with(|s| {
        s.humble_enabled = true;
        fill_all(s);
        s.modes.steam = StoreMode::Auto;
    });
    b.engine.login(SiteId::Steam).await.unwrap();
    let steam = b.site(SiteId::Steam).await.unwrap();
    assert_eq!(steam.state, AccountState::Connected);
    b.engine.humble_list(true).await.unwrap();
    b.activations[STEAM].edit(|s| s.owns = Ok(Known::Yes));
    assert_eq!(b.open("1").await, Ok(Redeemed::Owned));
    for _ in 0..3 {
        b.engine.check_now().await.unwrap();
        b.first_check().await;
        b.next_check().await;
    }
    assert!(!b.engine.may_claim(StoreId::Steam));
    assert_eq!(b.steam.count(Call::Claim), 0);
    assert_eq!(b.clicks(), 0);
    assert_eq!(b.state(&offer), state(OfferState::Confirmed));
    let told = Notice::Available {
        offers: vec![(StoreId::Steam, offer.title.clone())],
    };
    assert_eq!(b.shell.notices(), [told]);
}

/// Parcours complet sur disque : aucun fichier de la base ne contient la clé, ni l'instantané.
#[test]
fn a_key_never_reaches_the_base_nor_the_interface() {
    on_disk("humble-secret", async |file| {
        let world = World::new();
        let db = file.open("razzia");
        db.save_settings(&settings(|s| s.humble_enabled = true))
            .unwrap();
        let engine = world.engine(db);
        engine.humble_list(true).await.unwrap();
        assert_eq!(engine.humble_open(id("1")).await, Ok(Redeemed::ToCheck));
        engine.humble_copy_key().await.unwrap();
        let shown = serde_json::to_string(&engine.get_snapshot().await.unwrap()).unwrap();
        assert!(shown.contains("expires_at") && !shown.contains(KEY));
        let list = engine.humble_list(false).await.unwrap();
        assert!(!serde_json::to_string(&list).unwrap().contains(KEY));

        let conn = engine.db.conn();
        conn.pragma_update(None, "wal_checkpoint", "FULL").unwrap();
        let mut tables = conn
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table'")
            .unwrap();
        let tables = tables.query_map([], |r| r.get::<_, String>(0)).unwrap();
        for table in tables.map(|t| t.unwrap()) {
            let mut rows = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let columns = rows.column_count();
            let mut rows = rows.query([]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                for i in 0..columns {
                    let value = format!("{:?}", row.get_ref(i).unwrap().as_str_or_null());
                    assert!(!value.contains(KEY), "{table}");
                }
            }
        }
    });
}

#[tokio::test(start_paused = true)]
async fn gog_cannot_be_filled_for_now() {
    let b = World::new().start();
    let gog = settings(|s| s.humble_activation.gog.mode = ActivationMode::Fill);
    let refused = b.engine.save_settings(gog).await;
    assert_eq!(refused, Err(ApiError::InvalidSettings));
    assert_eq!(b.snapshot().await.settings, settings(|_| ()));
}

#[tokio::test(start_paused = true)]
async fn a_page_that_asks_for_money_is_reported_and_read_no_further() {
    let b = bench().await;
    b.activations[BATTLE_NET].edit(|s| {
        s.activate = Ok(Filled::PaymentShown);
        s.owns = Ok(Known::Yes);
    });
    assert_eq!(b.open("bnet").await, Ok(Redeemed::PaymentShown));
    assert_eq!(b.activations[BATTLE_NET].calls(), [HumbleCall::Activate]);
    assert_eq!(b.item_state("bnet").await, HumbleState::ToCheck);
    assert_eq!(b.key().await.unwrap().filled, Some(false));
    b.engine.humble_copy_key().await.unwrap();
}
