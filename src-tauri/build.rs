use tauri_build::{AppManifest, Attributes};

/// Every `AppApi` method except `signal`, and those of `about.rs`. Declaring this list puts the
/// application's commands under the ACL: without a permission in `capabilities/`, no window can
/// call them.
const COMMANDS: &[&str] = &[
    "get_snapshot",
    "get_history",
    "check_now",
    "set_paused",
    "login",
    "logout",
    "open_offer",
    "mark_owned",
    "unmark_owned",
    "dismiss_offer",
    "restore_offer",
    "get_details",
    "save_settings",
    "get_version",
    "open_link",
    "search_update",
    "install_update",
    "open_trailer",
];

fn main() {
    // Tauri does not watch the icon: without this line, replacing it keeps the old one in the program.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    // Same for the interface, which is embedded in the program.
    println!("cargo:rerun-if-changed=../ui/dist");
    assert!(
        std::path::Path::new("../ui/dist/index.html").exists(),
        "interface missing: first run `npm ci` then `npm run build` in ui/"
    );
    tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(COMMANDS)))
        .expect("Tauri build setup failed");
}
