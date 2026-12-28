//! « À propos » : version, et pages GitHub de razzia ouvertes dans le navigateur. L'interface choisit
//! laquelle, jamais l'adresse. Le moteur n'a rien à savoir de ces commandes.

use crate::win32;
use razzia_contracts::api::ApiError;
use serde::Deserialize;
use tauri::Url;

/// Celle de l'écran et celle du signalement.
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROJECT: &str = "https://github.com/IvyNotFound/razzia";

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Project,
    /// Formulaire de signalement, versions déjà remplies.
    Bug,
}

#[tauri::command]
pub fn get_version() -> &'static str {
    VERSION
}

#[tauri::command]
pub async fn open_link(link: Link) -> Result<(), ApiError> {
    let address = address(link, &win32::version());
    if win32::open_url(address.as_str()) {
        return Ok(());
    }
    tracing::warn!("navigateur non ouvert");
    Err(ApiError::Internal)
}

fn address(link: Link, windows: &str) -> Url {
    let parse = |text: &str| Url::parse(text).expect("adresse fixe");
    match link {
        Link::Project => parse(PROJECT),
        Link::Bug => {
            let mut url = parse(&format!("{PROJECT}/issues/new"));
            url.query_pairs_mut()
                .append_pair("template", "bug.yml")
                .append_pair("version", VERSION)
                .append_pair("windows", windows);
            url
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn addresses_are_fixed() {
        assert_eq!(address(Link::Project, "x").as_str(), PROJECT);
        assert_eq!(
            address(Link::Bug, "10.0.26300").as_str(),
            format!(
                "{PROJECT}/issues/new?template=bug.yml&version={}&windows=10.0.26300",
                get_version()
            )
        );
        // Encodé : rien ne peut ajouter un champ.
        let odd = address(Link::Bug, "10&title=x#y");
        assert!(odd.as_str().ends_with("&windows=10%26title%3Dx%23y"));
    }

    #[test]
    fn only_two_links_exist() {
        assert!(matches!(from_value(json!("project")), Ok(Link::Project)));
        assert!(matches!(from_value(json!("bug")), Ok(Link::Bug)));
        for other in ["", "Bug", "https://example.com", "../autre"] {
            assert!(from_value::<Link>(json!(other)).is_err(), "{other}");
        }
    }

    /// Le modèle existe, avec les champs que l'adresse remplit.
    #[test]
    fn the_form_has_these_fields() {
        let form = include_str!("../../.github/ISSUE_TEMPLATE/bug.yml");
        for field in ["id: version", "id: windows"] {
            assert!(form.contains(field), "{field}");
        }
    }

    #[test]
    fn windows_gives_its_version() {
        let version = win32::version();
        println!("{version}");
        let parts: Vec<u32> = version.split('.').map(|p| p.parse().unwrap()).collect();
        assert!(
            parts.len() == 3 && parts[0] >= 10 && parts[2] >= 10_000,
            "{version}"
        );
    }
}
