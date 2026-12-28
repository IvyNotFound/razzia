//! Real-world trial, reading and simulating. Never clicks, whatever the application settings: its
//! guard always refuses and never issues a permit.
//!
//! cargo run -p razzia-stores --example trial -- <profiles folder> <store> <action> [reference]
//!
//! Actions: login, session, logout, owns, inspect, claim, open.
//! `login` and `open` show a window: only with the user's explicit consent.
//! Prints no account, no address and no page content.

use async_trait::async_trait;
use chrono::Utc;
use razzia_contracts::{offer::*, proof::FreeProof, store::*};
use std::path::PathBuf;
use tauri::{
    Manager, RunEvent,
    test::{mock_context, noop_assets},
};

/// Applies the real free-of-charge rule, then refuses in every case.
struct AlwaysRefuse(Offer);

#[async_trait]
impl ClaimGuard for AlwaysRefuse {
    async fn authorize_final_click(&self, proof: &FreeProof) -> Result<FinalClickPermit, Refusal> {
        println!("proof: {proof:?}");
        proof
            .verify(&self.0, Utc::now())
            .map_err(Refusal::NotFree)?;
        println!("proof accepted, click refused by the dry run");
        Err(Refusal::DryRun)
    }

    async fn save_recovery(&self, data: &RecoveryData) -> Result<(), Refusal> {
        let on = data.toggles.iter().filter(|t| t.enabled).count();
        println!("subscriptions: {} read, {on} active", data.toggles.len());
        Ok(())
    }
}

fn offer(store: StoreId, args: &[String]) -> Offer {
    let product_ref = args.first().cloned().unwrap_or_default();
    Offer {
        id: OfferId::new(store, &product_ref),
        store,
        kind: OfferKind::Game,
        title: "trial".into(),
        product_ref,
        claim_ref: args.get(1).cloned(),
        page_url: String::new(),
        cover_url: None,
        original_price: None,
        starts_at: None,
        ends_at: None,
        sources: vec![],
        base_game: None,
    }
}

async fn run(store: &dyn Store, action: &str, rest: &[String]) -> String {
    let account = AccountId::default();
    let offer = offer(store.id(), rest);
    match action {
        "login" => format!("{:?}", store.login(&account).await),
        "session" => format!("{:?}", store.session(&account).await),
        "logout" => format!("{:?}", store.logout(&account).await),
        "owns" => format!("{:?}", store.owns(&account, &offer).await),
        "inspect" => format!("{:?}", store.inspect(&account, &offer).await),
        "open" => format!("{:?}", store.open_for_user(&account, None, None).await),
        "claim" => {
            let guard = AlwaysRefuse(offer.clone());
            format!("{:?}", store.claim(&account, &offer, &guard).await)
        }
        _ => "unknown action".into(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, store, action, rest @ ..] = args.as_slice() else {
        eprintln!("usage: trial <profiles folder> <epic|gog|steam> <action> [reference]");
        std::process::exit(2);
    };
    let (root, store) = (PathBuf::from(root), store.clone());
    let (action, rest) = (action.clone(), rest.to_vec());
    tauri::Builder::default()
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let stores = razzia_stores::all(&handle, root);
                let Some(store) = stores.iter().find(|s| s.id().as_str() == store) else {
                    eprintln!("unknown store");
                    return handle.exit(2);
                };
                let start = std::time::Instant::now();
                let out = run(store.as_ref(), &action, &rest).await;
                println!("{action}: {out}");
                println!(
                    "{} ms, windows left: {}",
                    start.elapsed().as_millis(),
                    handle.webview_windows().len()
                );
                handle.exit(0);
            });
            Ok(())
        })
        .build(mock_context(noop_assets()))
        .expect("starting Tauri")
        .run(|_, event| {
            if let RunEvent::ExitRequested {
                api, code: None, ..
            } = event
            {
                api.prevent_exit();
            }
        });
}
