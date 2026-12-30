//! Epic's account click, alone, with the user at the screen.
//!
//! cargo run -p razzia-stores --features observe --example confirm -- <profiles folder> <check|click>
//!
//! `check` reads the session and clicks on nothing. `click` MAKES ONE REAL CLICK: only with the
//! user's explicit consent, just before. No window is shown, and it ends within a minute. Prints
//! words and numbers only. Exit code: 0 if it worked, 1 otherwise.

use razzia_contracts::store::SessionStatus;
use razzia_stores::{epic_session, try_account_click};
use std::{path::PathBuf, time::Duration};
use tauri::{
    RunEvent,
    test::{mock_context, noop_assets},
};

const LIMIT: Duration = Duration::from_secs(60);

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
                let work = async {
                    if click {
                        let out = try_account_click(&handle, root).await;
                        let word = if out.worked() { "SUCCESS" } else { "FAILURE" };
                        println!("{word}: {out:?}");
                        out.worked()
                    } else {
                        let out = epic_session(&handle, root).await;
                        println!("session: {out:?}");
                        out == Ok(SessionStatus::Connected)
                    }
                };
                // Out of time, the window is destroyed with the work in progress.
                let done = tokio::time::timeout(LIMIT, work).await.unwrap_or_else(|_| {
                    println!("FAILURE: not finished after {} s", LIMIT.as_secs());
                    false
                });
                let code = i32::from(!done);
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
