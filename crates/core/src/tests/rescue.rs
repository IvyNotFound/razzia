//! Mode réduit : la base reste telle quelle, et seule la mise à jour marche.

use super::{
    bench::{Recorder, minutes},
    update::{FakeUpdater, told},
};
use crate::{Db, Rescue};
use razzia_contracts::{api::*, offer::*, update::*};
use std::{fs, sync::Arc, time::Duration};
use tokio::time::sleep;

fn rescue(updater: Option<Arc<FakeUpdater>>) -> (Arc<Rescue>, Arc<Recorder>) {
    let shell = Arc::new(Recorder::default());
    let updater = updater.map(|u| u as Arc<dyn Updater>);
    let rescue = Arc::new(Rescue::new(ApiError::Storage, updater, shell.clone()));
    let running = rescue.clone();
    tokio::spawn(async move { running.run().await });
    (rescue, shell)
}

/// Du fichier abîmé à l'installation : ses octets ne changent jamais.
#[tokio::test(start_paused = true)]
async fn an_unreadable_base_still_gets_its_update() {
    let dir = std::env::temp_dir().join(format!("razzia-core-{}-rescue", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("razzia.db");
    let bytes = b"ceci n'est plus une base".repeat(400);
    fs::write(&path, &bytes).unwrap();
    let error = ApiError::from(Db::open(&path).err().unwrap());
    assert_eq!(error, ApiError::Storage);

    let updater = FakeUpdater::new("2.0.0");
    let (rescue, shell) = rescue(Some(updater.clone()));
    minutes(1).await;
    assert_eq!(shell.notices(), [told("2.0.0")]);
    minutes(3 * 24 * 60).await;
    assert_eq!((updater.count("find"), shell.notices().len()), (4, 1));
    assert_eq!(updater.count("download"), 0, "jamais sans demande");
    assert_eq!(rescue.install_update().await, Err(ApiError::Internal));
    assert_eq!(updater.count("install"), 1);

    let files: Vec<_> = fs::read_dir(&dir).unwrap().collect();
    assert_eq!((files.len(), fs::read(&path).unwrap()), (1, bytes));
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test(start_paused = true)]
async fn every_other_command_gives_the_reason() {
    let (r, shell) = rescue(Some(FakeUpdater::new("2.0.0")));
    let (offer, why) = (OfferId::new(StoreId::Epic, "a"), ApiError::Storage);
    assert_eq!(r.get_snapshot().await, Err(why));
    assert_eq!(r.get_history().await, Err(why));
    assert_eq!(r.get_details(offer.clone()).await, Err(why));
    for answer in [
        r.check_now().await,
        r.set_paused(false).await,
        r.login(StoreId::Epic).await,
        r.logout(StoreId::Epic).await,
        r.open_offer(offer.clone()).await,
        r.mark_owned(offer.clone()).await,
        r.unmark_owned(offer).await,
        r.save_settings(Settings::default()).await,
    ] {
        assert_eq!(answer, Err(why));
    }
    assert!(shell.phases.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_operation_at_a_time_and_clear_failures() {
    let updater = FakeUpdater::new("2.0.0");
    let (r, _shell) = rescue(Some(updater.clone()));
    // Rien de trouvé encore.
    assert_eq!(r.install_update().await, Err(ApiError::Internal));
    assert_eq!(updater.count("download"), 0);
    assert_eq!(r.search_update().await, Ok(Some("2.0.0".into())));
    // Une panne n'efface pas la version trouvée.
    updater.finds(Err(UpdateError::Network));
    assert_eq!(r.search_update().await, Err(ApiError::Offline));
    *updater.download.lock().unwrap() = Err(UpdateError::Refused);
    assert_eq!(r.install_update().await, Err(ApiError::UpdateRefused));
    assert_eq!(updater.count("install"), 0);

    // L'utilisateur quitte pendant le téléchargement.
    *updater.download.lock().unwrap() = Ok(());
    updater.slow(60);
    let (installed, ()) = tokio::join!(r.install_update(), async {
        sleep(Duration::from_secs(1)).await;
        assert_eq!(r.install_update().await, Err(ApiError::Busy));
        assert_eq!(r.search_update().await, Err(ApiError::Busy));
        r.signal(SystemSignal::Shutdown).await;
    });
    assert_eq!(
        (installed, updater.count("install")),
        (Err(ApiError::Internal), 0)
    );
}

#[tokio::test(start_paused = true)]
async fn without_an_updater_only_the_error_remains() {
    let (r, shell) = rescue(None);
    minutes(3 * 24 * 60).await;
    assert_eq!(r.search_update().await, Err(ApiError::Internal));
    assert_eq!(r.install_update().await, Err(ApiError::Internal));
    assert_eq!(shell.notices(), []);
}
