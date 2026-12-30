//! Observes Epic's account page, or an order page, with the user at the screen.
//!
//! cargo run -p razzia-stores --features observe --example observe -- <profiles folder> [claim ref]
//!
//! SHOWS A WINDOW on the user's account: only with their explicit consent, just before, and with
//! the application closed. It never clicks; prints the structure of the page, without any text,
//! address, name, email or cookie.

use std::path::PathBuf;
use tauri::{
    RunEvent,
    test::{mock_context, noop_assets},
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, rest @ ..] = args.as_slice() else {
        eprintln!("usage: observe <profiles folder> [claim ref]");
        std::process::exit(2);
    };
    let (root, claim_ref) = (PathBuf::from(root), rest.first().cloned());
    tauri::Builder::default()
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let out = razzia_stores::observe_epic(&handle, root, claim_ref.as_deref()).await;
                println!("observation finished: {out:?}");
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
