//! Squelette. La lane `system` le remplace.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("démarrage de Tauri");
}
