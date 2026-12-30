//! First real click on the only account of Epic's account page, with the user at the screen.
//!
//! cargo run -p razzia-stores --features observe --example confirm -- <profiles folder> <check|click>
//!
//! `check` reads the session and clicks on nothing. `click` MAKES ONE REAL CLICK if the session is
//! closed: only with the user's explicit consent, just before. No window is shown. Prints words
//! and numbers only. Exit code: 0 connected, 3 nothing tried, 1 anything else.

use razzia_contracts::store::SessionStatus;
use razzia_stores::{Confirmed, confirm_epic_account, epic_session};
use std::path::PathBuf;
use tauri::{
    RunEvent,
    test::{mock_context, noop_assets},
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (root, click) = match args.as_slice() {
        [root, action] if action == "check" => (PathBuf::from(root), false),
        [root, action] if action == "click" => (PathBuf::from(root), true),
        _ => {
            eprintln!("usage: confirm <profiles folder> <check|click>");
            std::process::exit(2);
        }
    };
    tracing_subscriber::fmt().with_ansi(false).init();
    tauri::Builder::default()
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let code = if click {
                    let out = confirm_epic_account(&handle, root).await;
                    println!("account click: {out:?}");
                    match out {
                        Confirmed::NotNeeded => 3,
                        Confirmed::Tried { after, .. } => {
                            i32::from(after != Ok(SessionStatus::Connected))
                        }
                    }
                } else {
                    let out = epic_session(&handle, root).await;
                    println!("session: {out:?}");
                    i32::from(out != Ok(SessionStatus::Connected))
                };
                handle.exit(code);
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
