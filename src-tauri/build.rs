use tauri_build::{AppManifest, Attributes};

/// Chaque méthode d'`AppApi` sauf `signal`. Déclarer cette liste soumet les commandes de
/// l'application à l'ACL : sans permission dans `capabilities/`, aucune fenêtre ne les appelle.
const COMMANDS: &[&str] = &[
    "get_snapshot",
    "get_history",
    "check_now",
    "set_paused",
    "login",
    "logout",
    "open_offer",
    "save_settings",
];

fn main() {
    tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(COMMANDS)))
        .expect("préparation du build Tauri");
}
