//! Mise à jour depuis les releases GitHub, par le module officiel de Tauri. L'adresse et la clé
//! publique sont dans `tauri.conf.json`, donc dans l'exécutable. Rien ici ne décide quand : `core`.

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
/// L'installateur pèse environ 4 Mo.
const MAX_PACKAGE: usize = 50 * 1024 * 1024;
const MAX_MANIFEST: usize = 64 * 1024;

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
        self.app.updater_builder()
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
        // Pas `updater.check` : il répond pareil quand il n'y a aucune release et quand GitHub est en
        // panne.
        let endpoint = &self.app.config().plugins.0["updater"]["endpoints"][0];
        let endpoint = endpoint.as_str().ok_or(UpdateError::Internal)?;
        let manifest = tokio::time::timeout(SEARCH_TIMEOUT, fetch(endpoint, MAX_MANIFEST));
        let manifest = match manifest.await.unwrap_or(Err(FetchError::Network)) {
            Ok(manifest) => manifest,
            Err(FetchError::Missing) => {
                tracing::info!("recherche de mise à jour : aucune release");
                *lock(&self.found) = None;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        // Même lecture que le module : cible, comparaison des versions, version signée exigée.
        let found = serde_json::from_slice(&manifest)
            .map_err(Error::from)
            .and_then(|manifest| self.builder().build()?.restore_update(manifest))
            .map_err(|e| classify("recherche", &e))?;
        let version = found.as_ref().map(|update| update.version.clone());
        // Affiché dans une notification et dans la fenêtre avant toute vérification de signature.
        if version.as_deref().is_some_and(|v| !is_plain(v)) {
            tracing::warn!("mise à jour ignorée : numéro de version inattendu");
            return Err(UpdateError::Internal);
        }
        tracing::info!(version, "recherche de mise à jour");
        *lock(&self.found) = found;
        Ok(version)
    }

    async fn download(&self) -> Result<(), UpdateError> {
        let Some(update) = lock(&self.found).clone() else {
            return Err(UpdateError::Internal);
        };
        tracing::info!(version = update.version, "téléchargement de la mise à jour");
        // Pas `update.download` : il garderait en mémoire tout ce que le serveur envoie.
        let package = fetch(update.download_url.as_str(), MAX_PACKAGE).await?;
        // Signature et version signée.
        let checked = update.verify(&package);
        checked.map_err(|e| classify("vérification", &e))?;
        tracing::info!(octets = package.len(), "mise à jour vérifiée");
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

/// « 1.2.3 » : trois nombres courts, rien d'autre.
fn is_plain(version: &str) -> bool {
    let number =
        |part: &str| (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    version.split('.').count() == 3 && version.split('.').all(number)
}

#[derive(Debug, PartialEq, Eq)]
enum FetchError {
    Network,
    /// 404.
    Missing,
    TooBig,
}

impl From<FetchError> for UpdateError {
    fn from(e: FetchError) -> Self {
        match e {
            // Un fichier annoncé mais absent : la release est incomplète.
            FetchError::Network | FetchError::Missing => UpdateError::Network,
            FetchError::TooBig => UpdateError::Refused,
        }
    }
}

/// Lit au plus `max` octets : au-delà, abandonne sans attendre la fin. L'en-tête de taille peut
/// mentir, seul le compte de ce qui arrive décide.
async fn fetch(url: &str, max: usize) -> Result<Vec<u8>, FetchError> {
    let failed = |_| {
        tracing::warn!("mise à jour : releases injoignables");
        FetchError::Network
    };
    let client = reqwest::Client::builder()
        .user_agent("razzia")
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()
        .map_err(failed)?;
    let mut answer = client.get(url).send().await.map_err(failed)?;
    let status = answer.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(FetchError::Missing);
    }
    if !status.is_success() {
        tracing::warn!(status = status.as_u16(), "mise à jour : GitHub en erreur");
        return Err(FetchError::Network);
    }
    let mut package = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(failed)? {
        if package.len() + chunk.len() > max {
            tracing::warn!("mise à jour refusée : fichier trop gros");
            return Err(FetchError::TooBig);
        }
        package.extend_from_slice(&chunk);
    }
    Ok(package)
}

fn classify(step: &str, error: &Error) -> UpdateError {
    let kind = match error {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => UpdateError::Refused,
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
    use crate::isolation::{eval, with_app_in};
    use razzia_contracts::api::{AppApi, AppSnapshot, Notice, Shell, StoreMode, StoreModes};
    use razzia_core::{Config as EngineConfig, Db, Engine};
    use razzia_fakes::FakeDiscovery;
    use serde_json::{Value, json};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, OnceLock},
        time::Instant,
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

    fn context<R: Runtime>(mut context: tauri::Context<R>, port: u16) -> tauri::Context<R> {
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
            .build(context(tauri::generate_context!(), port))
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
    fn only_a_plain_version_is_shown() {
        for version in ["99.0.0", "9999.9999.9999"] {
            assert!(is_plain(version), "{version}");
        }
        for version in [
            "",
            "99",
            "99.0",
            "99.0.0.1",
            "99.0.0-beta",
            "99.0.0+gratuit-sur-example.com",
            "99..0",
            "99999.0.0",
            "٩٩.0.0",
        ] {
            assert!(!is_plain(version), "{version}");
        }
        for version in [
            "99.0.0-beta.1",
            "99.0.0+gratuit-sur-example.com",
            "99999.0.0",
        ] {
            let result = find(manifest(version, SIGNED_9, 1));
            assert_eq!(result, Err(UpdateError::Internal), "{version}");
        }
    }

    /// Ni la taille annoncée ni son absence ne trompent la limite.
    #[test]
    fn an_oversized_package_is_dropped() {
        let get = |answer: Vec<u8>, max| {
            block_on(fetch(
                &format!("http://127.0.0.1:{}/", serve(vec![answer])),
                max,
            ))
        };
        let body = [7; 1000];
        let unannounced = [b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n", &body[..]].concat();
        assert_eq!(get(unannounced.clone(), 1000), Ok(body.to_vec()));
        for answer in [
            unannounced,
            http("200 OK", 1000, &body),
            // Annonce énorme, jamais envoyée en entier : la limite tombe avant la coupure.
            http("200 OK", 1 << 40, &body),
        ] {
            assert_eq!(get(answer, 999), Err(FetchError::TooBig));
        }
    }

    #[test]
    fn no_release_means_up_to_date() {
        assert_eq!(find(http("404 Not Found", 9, b"Not Found")), Ok(None));
    }

    #[test]
    fn github_down_is_never_up_to_date() {
        for (name, answer) in [
            ("panne", http("503 Service Unavailable", 0, b"")),
            ("refus", http("403 Forbidden", 0, b"")),
            ("trop de demandes", http("429 Too Many Requests", 0, b"")),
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
        assert_eq!(updater_at(1).install(), UpdateError::Internal);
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

    struct Silent;

    impl Shell for Silent {
        fn snapshot_changed(&self, _: &AppSnapshot) {}
        fn notify(&self, _: Notice) {}
        fn set_autostart(&self, _: bool) {}
    }

    /// Le vrai module, sauf l'installation. L'application existe après le moteur : il est posé ensuite.
    #[derive(Default)]
    struct NeverInstalls {
        real: OnceLock<GithubUpdater<tauri::Wry>>,
        installed: Mutex<Option<Vec<u8>>>,
    }

    #[async_trait]
    impl Updater for NeverInstalls {
        async fn find(&self) -> Result<Option<String>, UpdateError> {
            self.real.get().unwrap().find().await
        }
        async fn download(&self) -> Result<(), UpdateError> {
            self.real.get().unwrap().download().await
        }
        fn install(&self) -> UpdateError {
            let ready = lock(&self.real.get().unwrap().ready).take();
            *lock(&self.installed) = ready.map(|(_, package)| package);
            UpdateError::Internal
        }
    }

    /// De bout en bout, fenêtre cachée : vrai bouton, vrai moteur, vrai téléchargement.
    #[test]
    fn the_button_downloads_and_installs_in_webview2() {
        let package = serve(vec![http("200 OK", PACKAGE.len(), PACKAGE)]);
        let port = serve(vec![manifest("9.9.9", SIGNED_9, package)]);
        let data = std::env::temp_dir().join(format!("razzia-test-maj-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let db = Db::open(&data.join("razzia.db")).unwrap();
        let updater = Arc::new(NeverInstalls::default());
        let mut config = EngineConfig::new("1.0.0");
        config.updater = Some(updater.clone());
        let discovery = Arc::new(FakeDiscovery::default());
        let engine = Engine::new(db, discovery, vec![], Arc::new(Silent), config).unwrap();
        let api: Arc<dyn AppApi> = Arc::new(engine);
        let mut settings = block_on(api.get_snapshot()).unwrap().settings;
        settings.onboarding_done = true;
        settings.language = Some("en".into());
        let off = StoreMode::Off;
        settings.modes = StoreModes {
            epic: off,
            gog: off,
            steam: off,
        };
        block_on(api.save_settings(settings)).unwrap();

        let context = context(tauri::generate_context!(), port);
        with_app_in(context, api.clone(), move |app, profile| {
            let _ = updater.real.set(GithubUpdater::new(app.clone()));
            assert_eq!(block_on(api.search_update()), Ok(Some("9.9.9".into())));
            let window = window::local(app, "index.html".into())
                .visible(false)
                .focused(false)
                .data_directory(profile.to_owned())
                .build()
                .unwrap();
            let end = Instant::now() + Duration::from_secs(30);
            let click = "(b => { b?.click(); return !!b })([...document.querySelectorAll('button')]
                .find(b => b.textContent.trim() === 'Update'))";
            while eval(&window, click) != json!(true) {
                assert!(Instant::now() < end, "bouton « Update » absent");
                std::thread::sleep(Duration::from_millis(50));
            }
            while lock(&updater.installed).is_none() {
                assert!(Instant::now() < end, "rien n'a été installé");
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(lock(&updater.installed).as_deref(), Some(PACKAGE));
        });
        let _ = std::fs::remove_dir_all(data);
    }
}
