use std::path::PathBuf;

/// Même dossier que l'identifiant dans `tauri.conf.json` : c'est celui que le désinstallateur
/// propose d'effacer.
pub const IDENTIFIER: &str = "io.github.ivynotfound.razzia";

/// Base, sessions, journaux et cache de l'interface. `RAZZIA_DATA_DIR` sert aux mesures et aux
/// essais, pour ne jamais toucher aux vraies données.
pub fn data_dir() -> PathBuf {
    std::env::var_os("RAZZIA_DATA_DIR").map_or_else(
        || {
            let local = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA absent");
            PathBuf::from(local).join(IDENTIFIER)
        },
        PathBuf::from,
    )
}

pub fn logs_dir() -> PathBuf {
    data_dir().join("journaux")
}

/// Cache WebView2 de la fenêtre locale, séparé des sessions des boutiques.
pub fn interface_dir() -> PathBuf {
    data_dir().join("interface")
}
