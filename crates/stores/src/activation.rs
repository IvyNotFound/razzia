//! Page d'activation d'une clé. razzia remplit le champ, l'utilisateur accepte et valide.

use crate::{
    keys,
    shop::Desk,
    tab::{Site, Tab},
};
use razzia_contracts::{
    humble::{Filled, HeldKey, KeyPlatform, Known, Revealed},
    offer::AccountId,
    store::StoreError,
};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;
use url::Url;

pub(crate) const FILL_JS: &str = include_str!("activation.js");
pub(crate) const PAYMENT_JS: &str = include_str!("paiement.js");
const LOOK: Duration = Duration::from_millis(500);

/// Ce que razzia a le droit de faire sur la page d'une plateforme.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Manner {
    pub platform: KeyPlatform,
    /// Faux : la page s'ouvre, l'utilisateur colle lui-même.
    pub fill: bool,
    /// Hôtes de validation où un montant fait fermer la fenêtre.
    pub checked: &'static [&'static str],
}

/// Page nue, ou lien complet donné par Humble.
fn start(site: &Site, manner: &Manner, key: &HeldKey) -> Option<Url> {
    let page = keys::page(manner.platform)?;
    let link = key.read(|k| match k {
        // Revérifié ici : un lien ne vaut que pour sa plateforme.
        Revealed::Link(link) if manner.fill => {
            let link = [link.expose().to_owned()];
            keys::link(manner.platform, &link)?;
            Url::parse(&link[0]).ok()
        }
        _ => None,
    });
    if let Some(Some(link)) = link {
        return Some(link);
    }
    let mut url = Url::parse("https://example.test/").ok()?;
    url.set_host(Some(site.host)).ok()?;
    url.set_path(page.path);
    Some(url)
}

/// Rend la main à la fermeture de la fenêtre.
pub(crate) async fn activate(
    desk: &Desk,
    site: &'static Site,
    account: &AccountId,
    manner: &Manner,
    key: &HeldKey,
) -> Result<Filled, StoreError> {
    let (Some(url), Some(page)) = (start(site, manner, key), keys::page(manner.platform)) else {
        return Err(StoreError::Internal("plateforme sans page d'activation"));
    };
    let by_link = url.path().trim_end_matches('/') != page.path || url.query().is_some();
    let tab = desk.shown(site, account, url).await?;
    let mut filled = by_link;
    let work = async {
        // Un seul remplissage : ce que l'utilisateur efface ensuite reste effacé.
        let mut pending = manner.fill && !by_link;
        loop {
            sleep(LOOK).await;
            if pending {
                match fill(&tab, &page, key).await {
                    Some(true) => (pending, filled) = (false, true),
                    Some(false) => pending = false,
                    None => {}
                }
            }
            if manner.checked.is_empty() {
                continue;
            }
            let shown: Option<bool> = tab.peek_on(manner.checked, &Value::Null, PAYMENT_JS).await;
            if shown == Some(true) {
                break;
            }
        }
    };
    let paid = tokio::select! {
        biased;
        () = tab.closed() => false,
        () = work => true,
    };
    tab.close().await;
    if paid {
        tracing::warn!("montant affiché à l'activation, fenêtre fermée");
        return Err(StoreError::StoreChanged {
            what: "paiement affiché à l'activation",
        });
    }
    Ok(if filled { Filled::Yes } else { Filled::No })
}

/// `None` : pas encore. La clé n'est lue qu'au moment de partir, car elle a pu être effacée.
async fn fill(tab: &Tab, page: &keys::Page, key: &HeldKey) -> Option<bool> {
    let args = key.read(|k| match k {
        Revealed::Code(code) => {
            Some(json!({ "path": page.path, "field": page.field, "code": code.expose() }))
        }
        Revealed::Link(_) => None,
    });
    let Some(Some(args)) = args else {
        return Some(false);
    };
    match tab.peek::<String>(&args, FILL_JS).await?.as_str() {
        "rempli" => Some(true),
        "ailleurs" => None,
        _ => Some(false),
    }
}

/// Un seul jeu du catalogue porte exactement ce titre : lui, et rien d'approchant.
pub(crate) fn only_match<'a>(title: &str, catalogue: &'a [(String, String)]) -> Option<&'a str> {
    let plain = |s: &str| {
        let kept = s.to_lowercase().replace(['™', '®'], "");
        let words = kept.split(|c: char| !c.is_alphanumeric());
        words
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let wanted = plain(title);
    let mut same = catalogue
        .iter()
        .filter(|(_, name)| !wanted.is_empty() && plain(name) == wanted);
    match (same.next(), same.next()) {
        (Some((id, _)), None) => Some(id),
        _ => None,
    }
}

pub(crate) fn known(owned: bool) -> Known {
    if owned { Known::Yes } else { Known::No }
}
