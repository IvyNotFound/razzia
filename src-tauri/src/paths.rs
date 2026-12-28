use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
};

/// Displayed name. The program, its folders and its keys keep "razzia".
pub const NAME: &str = "Razzia";
/// Same folder as the identifier in `tauri.conf.json`: the one the uninstaller offers to delete.
pub const IDENTIFIER: &str = "io.github.ivynotfound.razzia";

/// Database, sessions, logs and interface cache. `RAZZIA_DATA_DIR` is for measures and tests, so that
/// they never touch the real data.
pub fn data_dir() -> PathBuf {
    std::env::var_os("RAZZIA_DATA_DIR").map_or_else(
        || {
            let local = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA is missing");
            PathBuf::from(local).join(IDENTIFIER)
        },
        PathBuf::from,
    )
}

/// Tells the installed application from a test started in another data folder: both can run together
/// without answering each other.
pub fn instance_name() -> String {
    let Some(dir) = std::env::var_os("RAZZIA_DATA_DIR") else {
        return IDENTIFIER.into();
    };
    let mut hasher = DefaultHasher::new();
    dir.hash(&mut hasher);
    format!("{IDENTIFIER}.{:x}", hasher.finish())
}

pub fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}

/// WebView2 cache of the local window, apart from the store sessions.
pub fn interface_dir() -> PathBuf {
    data_dir().join("interface")
}
