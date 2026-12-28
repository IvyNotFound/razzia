//! Client HTTP : lecture seule, sans cookie, sans redirection suivie, réponse bornée.
//! Aucune nouvelle tentative ici : c'est le planificateur de `core` qui décide.

use async_trait::async_trait;
use razzia_contracts::{offer::FailureReason, store::StoreError};
use serde::de::DeserializeOwned;
use std::time::Duration;
use url::Url;

const USER_AGENT: &str = concat!("razzia/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(15);
/// La plus grosse réponse observée fait 36 Ko.
const MAX_BODY: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FetchError {
    /// Connexion impossible, coupée, ou délai dépassé.
    Network,
    /// 401, 403 ou 429. On s'arrête là : rien n'est contourné.
    Refused,
    /// 5xx.
    Down,
    /// 404 ou 410.
    Missing,
    /// Réponse trop grosse ou illisible, champ attendu absent.
    Changed(&'static str),
}

impl From<FetchError> for FailureReason {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Network => FailureReason::Network,
            FetchError::Refused | FetchError::Down => FailureReason::Unavailable,
            FetchError::Missing | FetchError::Changed(_) => FailureReason::StoreChanged,
        }
    }
}

impl From<FetchError> for StoreError {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Network | FetchError::Down => StoreError::Network,
            FetchError::Refused => StoreError::StoreChanged {
                what: "accès refusé par la boutique",
            },
            FetchError::Missing => StoreError::StoreChanged {
                what: "adresse introuvable",
            },
            FetchError::Changed(what) => StoreError::StoreChanged { what },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reply {
    Body(Vec<u8>),
    /// Cible brute d'une redirection, non suivie.
    Redirect(String),
}

/// Séparé du client réel pour que les tests n'aient jamais besoin du réseau.
#[async_trait]
pub(crate) trait Fetch: Send + Sync {
    async fn get(&self, url: &str) -> Result<Reply, FetchError>;
}

pub(crate) async fn get_json<T: DeserializeOwned>(
    http: &dyn Fetch,
    url: &str,
) -> Result<T, FetchError> {
    match http.get(url).await? {
        Reply::Body(body) => {
            serde_json::from_slice(&body).map_err(|_| FetchError::Changed("réponse JSON"))
        }
        Reply::Redirect(_) => Err(FetchError::Changed("redirection inattendue")),
    }
}

pub(crate) struct Client {
    inner: reqwest::Client,
    max_body: usize,
}

impl Client {
    pub(crate) fn new() -> Result<Self, FetchError> {
        Self::build(true, TIMEOUT, MAX_BODY)
    }

    fn build(https_only: bool, timeout: Duration, max_body: usize) -> Result<Self, FetchError> {
        let inner = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .https_only(https_only)
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .timeout(timeout)
            .build()
            .map_err(|_| FetchError::Network)?;
        Ok(Self { inner, max_body })
    }
}

#[async_trait]
impl Fetch for Client {
    async fn get(&self, url: &str) -> Result<Reply, FetchError> {
        let url = Url::parse(url).map_err(|_| FetchError::Changed("adresse"))?;
        let network = |_| FetchError::Network;
        let mut response = self.inner.get(url).send().await.map_err(network)?;
        match response.status().as_u16() {
            // 201 : GamerPower, quand sa liste est vide.
            200 | 201 => {}
            301 | 302 | 303 | 307 | 308 => {
                return response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .map(|v| Reply::Redirect(v.to_owned()))
                    .ok_or(FetchError::Changed("redirection sans cible"));
            }
            401 | 403 | 429 => return Err(FetchError::Refused),
            404 | 410 => return Err(FetchError::Missing),
            500..=599 => return Err(FetchError::Down),
            _ => return Err(FetchError::Changed("statut HTTP")),
        }
        // Lecture par morceaux : `Content-Length` peut manquer ou mentir, et la limite
        // porte sur la taille décompressée.
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(network)? {
            if body.len() + chunk.len() > self.max_body {
                return Err(FetchError::Changed("réponse trop volumineuse"));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Reply::Body(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        thread,
    };

    /// Sert une seule réponse sur la boucle locale, et rend la requête reçue.
    fn serve(response: Option<&str>) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let response = response.map(str::to_owned);
        let (sent, received) = mpsc::channel();
        thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let n = socket.read(&mut buffer).unwrap();
            let _ = sent.send(String::from_utf8_lossy(&buffer[..n]).into_owned());
            match response {
                Some(r) => drop(socket.write_all(r.as_bytes())),
                // Muet : garde la connexion ouverte jusqu'à ce que le client abandonne.
                None => drop(socket.read(&mut buffer)),
            }
        });
        (url, received)
    }

    fn client() -> Client {
        Client::build(false, Duration::from_millis(500), 64).unwrap()
    }

    async fn status(line: &str, headers: &str) -> Result<Reply, FetchError> {
        let (url, _received) = serve(Some(&format!(
            "HTTP/1.1 {line}\r\n{headers}content-length: 0\r\nconnection: close\r\n\r\n"
        )));
        client().get(&url).await
    }

    #[tokio::test]
    async fn http_errors_are_classified() {
        assert_eq!(status("403 Forbidden", "").await, Err(FetchError::Refused));
        assert_eq!(status("401 X", "").await, Err(FetchError::Refused));
        assert_eq!(status("429 X", "").await, Err(FetchError::Refused));
        assert_eq!(status("404 Not Found", "").await, Err(FetchError::Missing));
        assert_eq!(status("503 X", "").await, Err(FetchError::Down));
    }

    #[tokio::test]
    async fn redirects_are_reported_not_followed() {
        assert_eq!(
            status("301 Moved", "location: https://ailleurs.test/x\r\n").await,
            Ok(Reply::Redirect("https://ailleurs.test/x".into()))
        );
        assert!(matches!(
            status("302 Found", "").await,
            Err(FetchError::Changed(_))
        ));
    }

    #[tokio::test]
    async fn a_silent_server_times_out() {
        let (url, _received) = serve(None);
        assert_eq!(client().get(&url).await, Err(FetchError::Network));
    }

    #[tokio::test]
    async fn an_unreachable_server_is_a_network_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        drop(listener);
        assert_eq!(client().get(&url).await, Err(FetchError::Network));
    }

    #[tokio::test]
    async fn an_oversized_body_is_refused() {
        let body = "x".repeat(65);
        let (url, _received) = serve(Some(&format!(
            "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{body}"
        )));
        assert_eq!(
            client().get(&url).await,
            Err(FetchError::Changed("réponse trop volumineuse"))
        );
    }

    #[tokio::test]
    async fn requests_carry_a_generic_name_and_no_cookie() {
        let (url, received) = serve(Some(
            "HTTP/1.1 200 OK\r\nset-cookie: a=b\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}",
        ));
        assert_eq!(client().get(&url).await, Ok(Reply::Body(b"{}".to_vec())));
        let request = received.recv().unwrap().to_ascii_lowercase();
        assert!(request.contains(&format!("user-agent: {USER_AGENT}\r\n")));
        assert!(!request.contains("cookie"));
        assert!(!request.contains("referer"));
    }

    #[tokio::test]
    async fn plain_http_is_refused_in_production() {
        let (url, _received) = serve(Some("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n"));
        assert!(Client::new().unwrap().get(&url).await.is_err());
    }
}
