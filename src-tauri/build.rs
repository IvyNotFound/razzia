use tauri_build::{AppManifest, Attributes};

/// Chaque méthode d'`AppApi` sauf `signal`, et celles de `about.rs`. Déclarer cette liste soumet les commandes de
/// l'application à l'ACL : sans permission dans `capabilities/`, aucune fenêtre ne les appelle.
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
    // Tauri ne surveille pas l'icône : sans cette ligne, la remplacer laisse l'ancienne dans l'exécutable.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    // De même pour l'interface, embarquée dans l'exécutable.
    println!("cargo:rerun-if-changed=../ui/dist");
    assert!(
        std::path::Path::new("../ui/dist/index.html").exists(),
        "interface absente : lancer d'abord `npm ci` puis `npm run build` dans ui/"
    );
    tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(COMMANDS)))
        .expect("préparation du build Tauri");
}
