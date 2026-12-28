//! Sessions, ajout et preuve de possession, un module par boutique.
//!
//! - [`shop`] : le trait `Store`, commun aux boutiques. Seul endroit qui ouvre et ferme une page.
//! - [`tab`] : lecture d'une page, états communs (réseau, captcha, session) et clic final.
//! - [`webview`] : la vraie fenêtre WebView2.
//! - [`filter`] : blocage des requêtes vers le panier et le paiement.
//! - [`keys`] : forme des clés et pages d'activation.
//! - un module par site : ses adresses, ses sélecteurs et leur interprétation.

mod activation;
mod battlenet;
mod epic;
mod filter;
mod gog;
mod humble;
mod keys;
mod shop;
mod steam;
mod tab;
mod webview;

#[cfg(test)]
mod tests;

use razzia_contracts::{
    humble::{Activation, KeyLibrary},
    store::Store,
};
use std::{path::PathBuf, sync::Arc};

/// Boutiques prêtes à l'emploi. `profiles` reçoit un dossier par boutique et par compte.
///
/// L'enveloppe ne doit accorder aucune capacité aux fenêtres `store-*`, ni s'arrêter à la
/// fermeture de la dernière fenêtre.
pub fn all(app: &tauri::AppHandle, profiles: PathBuf) -> Vec<Arc<dyn Store>> {
    let browser: Arc<dyn tab::Browser> = Arc::new(webview::Webviews::new(app.clone(), profiles));
    vec![
        Arc::new(shop::Shop::new(browser.clone(), epic::Epic::new())),
        Arc::new(shop::Shop::new(browser.clone(), gog::Gog)),
        Arc::new(steam::Steam::new(browser)),
    ]
}

/// Clés Humble, avec les mêmes règles de fenêtre. `profiles` est le dossier donné à [`all`].
pub fn humble(app: &tauri::AppHandle, profiles: PathBuf) -> Arc<dyn KeyLibrary> {
    let browser = Arc::new(webview::Webviews::new(app.clone(), profiles));
    Arc::new(humble::Humble::new(browser))
}

/// Pages d'activation. [`site`](razzia_contracts::site::Account::site) dit à quelle plateforme
/// chacune appartient. Battle.net n'existe qu'ici : sa connexion passe par le même objet.
pub fn activations(app: &tauri::AppHandle, profiles: PathBuf) -> Vec<Arc<dyn Activation>> {
    let browser: Arc<dyn tab::Browser> = Arc::new(webview::Webviews::new(app.clone(), profiles));
    vec![
        Arc::new(steam::Steam::new(browser.clone())),
        Arc::new(battlenet::BattleNet::new(browser.clone())),
        Arc::new(shop::Shop::new(browser, gog::Gog)),
    ]
}
