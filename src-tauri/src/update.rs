//! Update from the GitHub releases, through Tauri's official plugin. The address and the public key
//! are in `tauri.conf.json`, so inside the program. Nothing here decides when: `core` does.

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

/// A `latest.json` weighs less than a kilobyte.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Longest silence from the server: a large file on a slow line is not a cut.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// The installer weighs about 4 MB.
const MAX_PACKAGE: usize = 50 * 1024 * 1024;
const MAX_MANIFEST: usize = 64 * 1024;

pub fn plugin<R: Runtime>() -> TauriPlugin<R, Config> {
    tauri_plugin_updater::Builder::new().build()
}

pub struct GithubUpdater<R: Runtime> {
    app: AppHandle<R>,
    found: Mutex<Option<Update>>,
    /// Verified, ready to install.
    ready: Mutex<Option<(Update, Vec<u8>)>>,
}

/// `None`: this program never looks for an update. A trial build, because the update would replace
/// it; a program that was not installed, because it would be installed elsewhere; a build without a
/// public key, because it could not verify anything.
pub fn updater<R: Runtime>(app: &AppHandle<R>) -> Option<GithubUpdater<R>> {
    let installed = autostart::is_installed();
    let config = app.config().plugins.0.get("updater")?;
    let key = config["pubkey"].as_str().unwrap_or_default();
    wanted(CLICK_POLICY, installed, key).then(|| GithubUpdater::new(app.clone()))
}

fn wanted(policy: ClickPolicy, installed: bool, key: &str) -> bool {
    policy == ClickPolicy::All && installed && !key.is_empty()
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
        // Looked at as late as possible: the user may have closed the window during the download.
        let visible = self.app.get_webview_window(window::LABEL).is_some();
        let app = self.app.clone();
        let updater = self
            .builder()
            .installer_args(restart_args(visible))
            .on_before_exit(move || {
                tracing::info!("stopping for an update");
                toast::clear();
                app.cleanup_before_exit();
            })
            .build()?;
        // The same package, with these arguments. `install` verifies the signature again.
        let update = updater
            .restore_update(update.raw_json)?
            .ok_or(Error::ReleaseNotFound)?;
        update.restart_after_install(false).install(package)
    }
}

/// Without a window, `/S` shows nothing at all: a progress bar would come out of nowhere. It wins over
/// the `/P` of the configuration. `/R` starts Razzia again after the installation. Tauri would otherwise reuse the arguments of the
/// current run, which say nothing about the window.
fn restart_args(visible: bool) -> Vec<OsString> {
    let args: &[&str] = if visible {
        &["/R"]
    } else {
        &["/S", "/R", "/ARGS", autostart::ARG]
    };
    args.iter().map(OsString::from).collect()
}

#[async_trait]
impl<R: Runtime> Updater for GithubUpdater<R> {
    async fn find(&self) -> Result<Option<String>, UpdateError> {
        // Not `updater.check`: it gives the same answer when there is no release and when GitHub is
        // down.
        let endpoint = &self.app.config().plugins.0["updater"]["endpoints"][0];
        let endpoint = endpoint.as_str().ok_or(UpdateError::Internal)?;
        let manifest = tokio::time::timeout(SEARCH_TIMEOUT, fetch(endpoint, MAX_MANIFEST));
        let manifest = match manifest.await.unwrap_or(Err(FetchError::Network)) {
            Ok(manifest) => manifest,
            Err(FetchError::Missing) => {
                tracing::info!("update search: no release");
                *lock(&self.found) = None;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        // Read as the plugin does: target, version comparison, signed version required.
        let found = serde_json::from_slice(&manifest)
            .map_err(Error::from)
            .and_then(|manifest| self.builder().build()?.restore_update(manifest))
            .map_err(|e| classify("recherche", &e))?;
        let version = found.as_ref().map(|update| update.version.clone());
        // Shown in a notification and in the window before any signature is verified.
        if version.as_deref().is_some_and(|v| !is_plain(v)) {
            tracing::warn!("update ignored: unexpected version number");
            return Err(UpdateError::Internal);
        }
        tracing::info!(version, "update search");
        *lock(&self.found) = found;
        Ok(version)
    }

    async fn download(&self) -> Result<(), UpdateError> {
        let Some(update) = lock(&self.found).clone() else {
            return Err(UpdateError::Internal);
        };
        tracing::info!(version = update.version, "downloading the update");
        // Not `update.download`: it would keep everything the server sends in memory.
        let package = fetch(update.download_url.as_str(), MAX_PACKAGE).await?;
        // Signature and signed version.
        let checked = update.verify(&package);
        checked.map_err(|e| classify("verification", &e))?;
        tracing::info!(bytes = package.len(), "update verified");
        *lock(&self.ready) = Some((update, package));
        Ok(())
    }

    fn install(&self) -> UpdateError {
        match self.start() {
            // The plugin ends the process: never reached.
            Ok(()) => UpdateError::Internal,
            Err(e) => classify("installation", &e),
        }
    }
}

/// "1.2.3": three short numbers, nothing else.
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
            // A file that is announced but missing: the release is incomplete.
            FetchError::Network | FetchError::Missing => UpdateError::Network,
            FetchError::TooBig => UpdateError::Refused,
        }
    }
}

/// Reads at most `max` bytes: beyond that, gives up without waiting for the end. The size header can
/// lie, only the count of what arrives decides.
async fn fetch(url: &str, max: usize) -> Result<Vec<u8>, FetchError> {
    let failed = |_| {
        tracing::warn!("update: releases unreachable");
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
        tracing::warn!(status = status.as_u16(), "update: GitHub error");
        return Err(FetchError::Network);
    }
    let mut package = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(failed)? {
        if package.len() + chunk.len() > max {
            tracing::warn!("update refused: file too large");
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
    // Without the details of the error: they contain addresses.
    tracing::warn!(?kind, "update, {step}");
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

    /// Disposable key: its private half was never kept.
    const KEY: &str = include_str!("../tests/update/key.pub");
    const PACKAGE: &[u8] = include_bytes!("../tests/update/package.bin");
    const SIGNED_9: &str = include_str!("../tests/update/9.9.9.sig");
    const SIGNED_OLD: &str = include_str!("../tests/update/0.0.1.sig");
    const UNVERSIONED: &str = include_str!("../tests/update/no-version.sig");
    const OTHER_KEY: &str = include_str!("../tests/update/other-key.sig");

    /// Raw answers, in the order of the requests.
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
        // Only the key, the address and the encryption change: the rest is the shipped configuration.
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
            ("other key", "9.9.9", OTHER_KEY, good()),
            ("no signature", "9.9.9", "", good()),
            ("signature illisible", "9.9.9", "%%%", good()),
            ("no signed version", "9.9.9", UNVERSIONED, good()),
            // A genuine older package, announced under a newer number.
            ("disguised version", "9.9.9", SIGNED_OLD, good()),
            (
                "modified package",
                "9.9.9",
                SIGNED_9,
                http("200 OK", altered.len(), &altered),
            ),
            // Served as if it were complete.
            (
                "truncated file",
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
            ("cut", http("200 OK", PACKAGE.len(), &PACKAGE[..20])),
            ("missing file", http("404 Not Found", 0, b"")),
            ("nothing", vec![]),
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
            "99.0.0+free-on-example.com",
            "99..0",
            "99999.0.0",
            "٩٩.0.0",
        ] {
            assert!(!is_plain(version), "{version}");
        }
        for version in ["99.0.0-beta.1", "99.0.0+free-on-example.com", "99999.0.0"] {
            let result = find(manifest(version, SIGNED_9, 1));
            assert_eq!(result, Err(UpdateError::Internal), "{version}");
        }
    }

    /// Neither the announced size nor its absence fools the limit.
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
            // Huge announcement, never fully sent: the limit applies before the cut.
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
            ("outage", http("503 Service Unavailable", 0, b"")),
            ("refusal", http("403 Forbidden", 0, b"")),
            ("too many requests", http("429 Too Many Requests", 0, b"")),
            ("cut", http("200 OK", 500, b"{\"version\":")),
            ("nothing", vec![]),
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
        assert!(wanted(ClickPolicy::All, true, KEY));
        assert!(!wanted(ClickPolicy::Only("steam:1"), true, KEY));
        assert!(!wanted(ClickPolicy::All, false, KEY));
        assert!(!wanted(ClickPolicy::All, true, ""));
    }

    #[test]
    fn the_window_comes_back_only_if_it_was_open() {
        assert_eq!(restart_args(true), ["/R"]);
        assert_eq!(restart_args(false), ["/S", "/R", "/ARGS", "--hidden"]);
    }

    /// What goes into the shipped program.
    #[test]
    fn the_shipped_settings_are_strict() {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut updater = config["plugins"]["updater"].clone();
        let key = updater["pubkey"].take();
        assert!(key.is_string());
        assert_ne!(key, KEY, "test key");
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

    /// The real plugin, except the installation. The application exists after the engine: it is set later.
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

    /// End to end, hidden window: real button, real engine, real download.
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
                assert!(Instant::now() < end, "no \"Update\" button");
                std::thread::sleep(Duration::from_millis(50));
            }
            while lock(&updater.installed).is_none() {
                assert!(Instant::now() < end, "nothing was installed");
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(lock(&updater.installed).as_deref(), Some(PACKAGE));
        });
        let _ = std::fs::remove_dir_all(data);
    }
}
