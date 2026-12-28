//! Mise à jour depuis les releases GitHub, par le module officiel de Tauri. L'adresse et la clé
//! publique sont dans `tauri.conf.json`, donc dans l'exécutable. Rien ici ne décide quand : `core`.
#![expect(dead_code, reason = "branché quand `core` recevra un `Updater`")]

use crate::{autostart, toast, window};
use async_trait::async_trait;
use razzia_contracts::{
    policy::{CLICK_POLICY, ClickPolicy},
    update::{UpdateError, Updater},
};
use std::{
    ffi::OsString,
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use tauri::{AppHandle, Manager, Runtime, plugin::TauriPlugin};
use tauri_plugin_updater::{Config, Error, Update, UpdaterBuilder, UpdaterExt};

/// Un `latest.json` pèse moins d'un kilo-octet.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Silence maximal du serveur : un gros fichier sur une ligne lente n'est pas une coupure.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

pub fn plugin<R: Runtime>() -> TauriPlugin<R, Config> {
    tauri_plugin_updater::Builder::new().build()
}

pub struct GithubUpdater<R: Runtime> {
    app: AppHandle<R>,
    found: Mutex<Option<Update>>,
    /// Vérifiée, prête à installer.
    ready: Mutex<Option<(Update, Vec<u8>)>>,
}

/// `None` : ce programme ne cherche jamais de mise à jour. Un build d'essai, parce qu'elle le
/// remplacerait ; un programme non installé, parce qu'elle s'installerait ailleurs ; un build sans clé
/// publique, parce qu'il ne pourrait rien vérifier.
pub fn updater<R: Runtime>(app: &AppHandle<R>) -> Option<GithubUpdater<R>> {
    let installed = autostart::is_installed();
    let config = app.config().plugins.0.get("updater")?;
    let key = config["pubkey"].as_str().unwrap_or_default();
    wanted(CLICK_POLICY, installed, key).then(|| GithubUpdater::new(app.clone()))
}

fn wanted(policy: ClickPolicy, installed: bool, key: &str) -> bool {
    policy == ClickPolicy::Tous && installed && !key.is_empty()
}

impl<R: Runtime> GithubUpdater<R> {
    fn new(app: AppHandle<R>) -> Self {
        Self {
            app,
            found: Mutex::default(),
            ready: Mutex::default(),
        }
    }

    fn builder(&self) -> UpdaterBuilder {
        self.app
            .updater_builder()
            .timeout(SEARCH_TIMEOUT)
            .configure_client(|client| {
                client
                    .connect_timeout(CONNECT_TIMEOUT)
                    .read_timeout(READ_TIMEOUT)
            })
    }

    fn start(&self) -> Result<(), Error> {
        let Some((update, package)) = lock(&self.ready).take() else {
            return Err(Error::ReleaseNotFound);
        };
        // Regardé au dernier moment : l'utilisateur a pu fermer la fenêtre pendant le téléchargement.
        let visible = self.app.get_webview_window(window::LABEL).is_some();
        let app = self.app.clone();
        let updater = self
            .builder()
            .installer_args(restart_args(visible))
            .on_before_exit(move || {
                tracing::info!("arrêt pour mise à jour");
                toast::clear();
                app.cleanup_before_exit();
            })
            .build()?;
        // Le même paquet, avec ces arguments. La signature est revérifiée par `install`.
        let update = updater
            .restore_update(update.raw_json)?
            .ok_or(Error::ReleaseNotFound)?;
        update.restart_after_install(false).install(package)
    }
}

/// `/R` relance razzia après l'installation. Tauri reprendrait sinon les arguments du lancement
/// actuel, qui ne disent rien de la fenêtre.
fn restart_args(visible: bool) -> Vec<OsString> {
    let args: &[&str] = if visible {
        &["/R"]
    } else {
        &["/R", "/ARGS", autostart::ARG]
    };
    args.iter().map(OsString::from).collect()
}

#[async_trait]
impl<R: Runtime> Updater for GithubUpdater<R> {
    async fn find(&self) -> Result<Option<String>, UpdateError> {
        let found = match self.builder().build() {
            Ok(updater) => updater.check().await,
            Err(e) => Err(e),
        };
        let found = found.map_err(|e| classify("recherche", &e))?;
        let version = found.as_ref().map(|update| update.version.clone());
        tracing::info!(version, "recherche de mise à jour");
        *lock(&self.found) = found;
        Ok(version)
    }

    async fn download(&self) -> Result<(), UpdateError> {
        let Some(update) = lock(&self.found).clone() else {
            return Err(UpdateError::Internal);
        };
        // `download` vérifie la signature et la version signée avant de rendre le paquet.
        let package = update.download(|_, _| (), || ()).await;
        let package = package.map_err(|e| classify("téléchargement", &e))?;
        *lock(&self.ready) = Some((update, package));
        Ok(())
    }

    fn install(&self) -> UpdateError {
        match self.start() {
            // Le module arrête le processus : jamais atteint.
            Ok(()) => UpdateError::Internal,
            Err(e) => classify("installation", &e),
        }
    }
}

fn classify(step: &str, error: &Error) -> UpdateError {
    let kind = match error {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => UpdateError::Refused,
        // Le module répond aussi « introuvable » quand GitHub est en panne : dans le doute, ne pas
        // affirmer que razzia est à jour.
        Error::Reqwest(_) | Error::Network(_) | Error::ReleaseNotFound => UpdateError::Network,
        _ => UpdateError::Internal,
    };
    // Sans le détail de l'erreur : il contient des adresses.
    tracing::warn!(?kind, "mise à jour, {step}");
    kind
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    use tauri::{
        async_runtime::block_on,
        test::{MockRuntime, mock_builder},
    };

    /// Clé jetable : sa partie privée n'a jamais été gardée.
    const KEY: &str = include_str!("../tests/mise-a-jour/cle.pub");
    const PACKAGE: &[u8] = include_bytes!("../tests/mise-a-jour/paquet.bin");
    const SIGNED_9: &str = include_str!("../tests/mise-a-jour/9.9.9.sig");
    const SIGNED_OLD: &str = include_str!("../tests/mise-a-jour/0.0.1.sig");
    const UNVERSIONED: &str = include_str!("../tests/mise-a-jour/sans-version.sig");
    const OTHER_KEY: &str = include_str!("../tests/mise-a-jour/autre-cle.sig");

    /// Réponses brutes, dans l'ordre des requêtes. `{port}` est remplacé dans la première.
    fn serve(answers: Vec<Vec<u8>>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for answer in answers {
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = socket.read(&mut request);
                let _ = socket.write_all(&answer);
            }
        });
        port
    }

    fn http(status: &str, length: usize, body: &[u8]) -> Vec<u8> {
        let head =
            format!("HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n");
        [head.as_bytes(), body].concat()
    }

    fn manifest(version: &str, signature: &str, package_port: u16) -> Vec<u8> {
        let body = json!({ "version": version, "platforms": { "windows-x86_64": {
            "signature": signature,
            "url": format!("http://127.0.0.1:{package_port}/razzia-setup.exe"),
        }}});
        let body = body.to_string();
        http("200 OK", body.len(), body.as_bytes())
    }

    fn context(port: u16) -> tauri::Context<MockRuntime> {
        let mut context = tauri::generate_context!();
        let shipped = context.config_mut().plugins.0.get_mut("updater").unwrap();
        // Seuls changent la clé, l'adresse et le chiffrement : le reste est la configuration livrée.
        shipped["pubkey"] = json!(KEY);
        shipped["endpoints"] = json!([format!("http://127.0.0.1:{port}/latest.json")]);
        shipped["dangerousInsecureTransportProtocol"] = json!(true);
        context
    }

    fn updater_at(port: u16) -> GithubUpdater<MockRuntime> {
        let app = mock_builder()
            .plugin(plugin())
            .build(context(port))
            .unwrap();
        GithubUpdater::new(app.handle().clone())
    }

    fn find(answer: Vec<u8>) -> Result<Option<String>, UpdateError> {
        block_on(updater_at(serve(vec![answer])).find())
    }

    fn download(version: &str, signature: &str, answer: Vec<u8>) -> Result<(), UpdateError> {
        let package = serve(vec![answer]);
        let updater = updater_at(serve(vec![manifest(version, signature, package)]));
        assert_eq!(block_on(updater.find()), Ok(Some(version.into())));
        let result = block_on(updater.download());
        assert_eq!(lock(&updater.ready).is_some(), result.is_ok());
        result
    }

    #[test]
    fn a_signed_update_is_ready_to_install() {
        let answer = http("200 OK", PACKAGE.len(), PACKAGE);
        assert_eq!(download("9.9.9", SIGNED_9, answer), Ok(()));
    }

    #[test]
    fn a_wrong_signature_is_refused() {
        let good = || http("200 OK", PACKAGE.len(), PACKAGE);
        let mut altered = PACKAGE.to_vec();
        altered[3] ^= 1;
        for (name, version, signature, answer) in [
            ("autre clé", "9.9.9", OTHER_KEY, good()),
            ("aucune signature", "9.9.9", "", good()),
            ("signature illisible", "9.9.9", "%%%", good()),
            ("sans version signée", "9.9.9", UNVERSIONED, good()),
            // Un vrai paquet plus ancien, annoncé sous un numéro plus récent.
            ("version maquillée", "9.9.9", SIGNED_OLD, good()),
            (
                "paquet modifié",
                "9.9.9",
                SIGNED_9,
                http("200 OK", altered.len(), &altered),
            ),
            // Servi comme s'il était complet.
            (
                "fichier tronqué",
                "9.9.9",
                SIGNED_9,
                http("200 OK", 20, &PACKAGE[..20]),
            ),
        ] {
            let result = download(version, signature, answer);
            assert_eq!(result, Err(UpdateError::Refused), "{name}");
        }
    }

    #[test]
    fn a_cut_or_a_missing_file_is_a_network_error() {
        for (name, answer) in [
            ("coupure", http("200 OK", PACKAGE.len(), &PACKAGE[..20])),
            ("fichier absent", http("404 Not Found", 0, b"")),
            ("rien", vec![]),
        ] {
            let result = download("9.9.9", SIGNED_9, answer);
            assert_eq!(result, Err(UpdateError::Network), "{name}");
        }
    }

    #[test]
    fn only_a_newer_version_is_an_update() {
        let current = env!("CARGO_PKG_VERSION");
        for version in ["0.0.1", current, &format!("{current}-beta.1")] {
            assert_eq!(
                find(manifest(version, SIGNED_OLD, 1)),
                Ok(None),
                "{version}"
            );
        }
        let newer = find(manifest("9.9.9", SIGNED_9, 1));
        assert_eq!(newer, Ok(Some("9.9.9".into())));
    }

    #[test]
    fn github_down_is_never_up_to_date() {
        for (name, answer) in [
            ("aucune release", http("404 Not Found", 0, b"")),
            ("panne", http("503 Service Unavailable", 0, b"")),
            ("coupure", http("200 OK", 500, b"{\"version\":")),
            ("rien", vec![]),
        ] {
            assert_eq!(find(answer), Err(UpdateError::Network), "{name}");
        }
        let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = nobody.local_addr().unwrap().port();
        drop(nobody);
        assert_eq!(block_on(updater_at(port).find()), Err(UpdateError::Network));
    }

    #[test]
    fn nothing_installs_before_a_verified_download() {
        assert_eq!(updater_at(1).install(), UpdateError::Network);
        assert_eq!(
            block_on(updater_at(1).download()),
            Err(UpdateError::Internal)
        );
    }

    #[test]
    fn some_programs_never_update_themselves() {
        assert!(wanted(ClickPolicy::Tous, true, KEY));
        assert!(!wanted(ClickPolicy::Seulement("steam:1"), true, KEY));
        assert!(!wanted(ClickPolicy::Tous, false, KEY));
        assert!(!wanted(ClickPolicy::Tous, true, ""));
    }

    #[test]
    fn the_window_comes_back_only_if_it_was_open() {
        assert_eq!(restart_args(true), ["/R"]);
        assert_eq!(restart_args(false), ["/R", "/ARGS", "--hidden"]);
    }

    /// Ce qui part dans l'exécutable livré.
    #[test]
    fn the_shipped_settings_are_strict() {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut updater = config["plugins"]["updater"].clone();
        let key = updater["pubkey"].take();
        assert!(key.is_string());
        assert_ne!(key, KEY, "clé des tests");
        assert_eq!(
            updater,
            json!({
                "pubkey": null,
                "endpoints": ["https://github.com/IvyNotFound/razzia/releases/latest/download/latest.json"],
                "requireSignedVersion": true,
                "windows": { "installMode": "passive" },
            })
        );
    }
}
