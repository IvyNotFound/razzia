//! Store clients: installed or not, and opened on a game's page. Never to launch or install
//! anything.

use crate::win32::{self, registry};
use razzia_contracts::{offer::StoreId, product::ProductRef};
use std::{path::PathBuf, sync::Mutex};

fn scheme(store: StoreId) -> &'static str {
    match store {
        StoreId::Epic => "com.epicgames.launcher",
        StoreId::Gog => "goggalaxy",
        StoreId::Steam => "steam",
    }
}

/// Clients found by the last read. `None`: never read.
static KNOWN: Mutex<Option<Vec<StoreId>>> = Mutex::new(None);

/// Reads the registry again when the window opens. Nothing watches it in between.
pub fn refresh() {
    *KNOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(find());
}

/// Kept in memory: `core` asks for it at every snapshot.
pub fn installed(store: StoreId) -> bool {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known.get_or_insert_with(find).contains(&store)
}

fn find() -> Vec<StoreId> {
    let mut found = StoreId::ALL.to_vec();
    found.retain(|store| registered(scheme(*store)));
    found
}

/// The protocol is declared and its program exists: an uninstall sometimes leaves the key behind.
fn registered(scheme: &str) -> bool {
    registry::class(scheme, "URL Protocol").is_some()
        && registry::class(&format!(r"{scheme}\shell\open\command"), "")
            .and_then(|command| program(&command))
            .is_some_and(|program| program.is_file())
}

/// The program of a command such as `"C:\…\a.exe" "%1"`, or `C:\…\a.exe %1` without quotes.
fn program(command: &str) -> Option<PathBuf> {
    let command = command.trim_start();
    let path = match command.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        // The path may contain spaces: it stops at the first ".exe".
        None => {
            let end = command.to_ascii_lowercase().find(".exe")? + ".exe".len();
            &command[..end]
        }
    };
    let path = PathBuf::from(path);
    path.is_absolute().then_some(path)
}

/// False if the client is missing or could not be called: the caller then opens the web page.
pub fn open(product: &ProductRef) -> bool {
    let store = product.store();
    let Some(address) = address(store, product.as_str()) else {
        tracing::warn!(store = store.as_str(), "reference refused");
        return false;
    };
    // Read again now: the client may have gone since the window opened.
    let opened = registered(scheme(store)) && win32::open_url(&address);
    tracing::info!(store = store.as_str(), opened, "store client");
    opened
}

/// The only addresses handed to a store client. The reference is the only variable part, and it is
/// checked again here, right before Windows gets it.
///
/// - Steam: `steam://store/<appid>`, which the client uses in its own interface. Also works for a
///   game already owned.
/// - Epic: `store/p/<slug>`. The older `store/product/<slug>` falls back to the home page.
/// - GOG: `openGameView/gog_<id>`, the game key Galaxy expects. The result for a game not owned yet
///   is not documented anywhere.
fn address(store: StoreId, product_ref: &str) -> Option<String> {
    match store {
        StoreId::Steam if is_number(product_ref) => Some(format!("steam://store/{product_ref}")),
        StoreId::Epic if is_slug(product_ref) => {
            Some(format!("com.epicgames.launcher://store/p/{product_ref}"))
        }
        StoreId::Gog if is_number(product_ref) => {
            Some(format!("goggalaxy://openGameView/gog_{product_ref}"))
        }
        _ => None,
    }
}

fn is_number(s: &str) -> bool {
    (1..=19).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) && !s.starts_with('0')
}

fn is_slug(s: &str) -> bool {
    (1..=200).contains(&s.len())
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_store_has_one_address() {
        for (store, reference, expected) in [
            (StoreId::Steam, "440", "steam://store/440"),
            (
                StoreId::Epic,
                "bunnyhop-a179fb",
                "com.epicgames.launcher://store/p/bunnyhop-a179fb",
            ),
            (
                StoreId::Gog,
                "1207659803",
                "goggalaxy://openGameView/gog_1207659803",
            ),
        ] {
            assert_eq!(address(store, reference).as_deref(), Some(expected));
        }
    }

    /// Nothing escapes the template: no other command, parameter or address.
    #[test]
    fn a_doubtful_reference_opens_nothing() {
        let long = "1".repeat(201);
        for reference in [
            "",
            " ",
            "../run/440",
            "440/../../run/440",
            "440?action=launch",
            "440#x",
            "440&silent=true",
            "440 -applaunch 1",
            "440\"",
            "440\0",
            "440\n",
            "%2e%2e",
            "a.b",
            "steam://run/440",
            "https://example.com",
            "game:1",
            "-silent",
            "é",
            "４４０",
            long.as_str(),
        ] {
            for store in StoreId::ALL {
                assert_eq!(address(store, reference), None, "{reference:?}");
            }
        }
        for reference in ["042", "0", "-1", "hades"] {
            assert_eq!(address(StoreId::Steam, reference), None);
            assert_eq!(address(StoreId::Gog, reference), None);
        }
    }

    #[test]
    fn the_program_is_read_from_the_command() {
        for (command, expected) in [
            (
                r#""C:\Program Files (x86)\Steam\steam.exe" -- "%1""#,
                Some(r"C:\Program Files (x86)\Steam\steam.exe"),
            ),
            (
                r#""C:\Program Files (x86)\GOG Galaxy\GalaxyClient.exe" /urlProtocol="%1""#,
                Some(r"C:\Program Files (x86)\GOG Galaxy\GalaxyClient.exe"),
            ),
            (
                r"C:\Program Files\Epic Games\Launcher.EXE %1",
                Some(r"C:\Program Files\Epic Games\Launcher.EXE"),
            ),
            (r#""C:\no end"#, None),
            (r#""steam.exe" "%1""#, None),
            ("", None),
            ("rundll32 x.dll", None),
        ] {
            assert_eq!(program(command), expected.map(PathBuf::from), "{command}");
        }
    }

    #[test]
    fn detection_only_reads() {
        let first = StoreId::ALL.map(installed);
        println!("{first:?}");
        refresh();
        assert_eq!(StoreId::ALL.map(installed), first);
        assert!(!registered("razzia-unknown-protocol"));
    }

    /// Declares a fake protocol: disposable machine only.
    #[test]
    fn a_leftover_key_is_not_an_installation() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return println!("skipped outside CI: writes to the registry");
        }
        let scheme = format!("razzia-test-{}", std::process::id());
        let key = format!(r"Software\Classes\{scheme}");
        let command = format!(r"{key}\shell\open\command");
        let exe = std::env::current_exe().unwrap();
        let line = format!(r#""{}" "%1""#, exe.display());

        registry::set_string(&command, "", &line).unwrap();
        let without_protocol = registered(&scheme);
        registry::set_string(&key, "URL Protocol", "").unwrap();
        let complete = registered(&scheme);
        registry::set_string(&command, "", r#""C:\absent\client.exe" "%1""#).unwrap();
        let leftover = registered(&scheme);
        registry::delete_tree(&key).unwrap();

        assert_eq!((without_protocol, complete, leftover), (false, true, false));
        assert!(!registered(&scheme));
    }
}
