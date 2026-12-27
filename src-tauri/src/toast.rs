//! Notifications Windows : textes, affichage, et page ouverte au clic.

use crate::{events, paths, window::Page};
use razzia_contracts::{
    api::Notice,
    offer::{ActionReason, StoreId},
};
use std::{collections::VecDeque, sync::Mutex};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
    core::{HSTRING, IInspectable, Ref, Result, h},
};

/// Windows n'affiche que les notifications d'une application qu'il connaît. L'installateur
/// déclare la nôtre ; un build de développement emprunte celle de PowerShell.
fn app_id() -> HSTRING {
    let installed =
        std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").exists());
    if installed {
        paths::IDENTIFIER.into()
    } else {
        r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe".into()
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Text {
    title: String,
    body: String,
    page: Page,
    /// Une bonne nouvelle n'a pas besoin de sonner.
    silent: bool,
}

fn store_name(store: StoreId) -> &'static str {
    match store {
        StoreId::Epic => "Epic Games",
        StoreId::Gog => "GOG",
        StoreId::Steam => "Steam",
    }
}

/// « A », « A et B », « A, B et C », « A, B et 4 autres ».
fn list(titles: &[impl AsRef<str>]) -> String {
    let quoted = |t: &[_]| {
        let t: Vec<String> = t.iter().map(|t: &&str| format!("« {t} »")).collect();
        t.join(", ")
    };
    let titles: Vec<&str> = titles.iter().map(AsRef::as_ref).collect();
    match titles.as_slice() {
        [] => String::new(),
        [one] => quoted(&[*one]),
        [start @ .., last] if titles.len() <= 3 => format!("{} et « {last} »", quoted(start)),
        [a, b, rest @ ..] => format!("{} et {} autres", quoted(&[*a, *b]), rest.len()),
    }
}

fn describe(notice: &Notice) -> Text {
    match notice {
        Notice::Acquired { titles } => Text {
            title: match titles.len() {
                1 => "Jeu ajouté à votre compte".into(),
                n => format!("{n} jeux ajoutés à votre compte"),
            },
            body: list(titles),
            page: Page::History,
            silent: true,
        },
        Notice::Available { offers } => Text {
            title: match offers.as_slice() {
                [(store, _)] => format!("Jeu gratuit sur {}", store_name(*store)),
                offers => format!("{} jeux gratuits à récupérer", offers.len()),
            },
            body: list(&offers.iter().map(|(_, title)| title).collect::<Vec<_>>()),
            page: Page::Home,
            silent: true,
        },
        Notice::Action {
            store,
            title,
            reason,
        } => describe_action(store_name(*store), title.as_deref(), *reason),
    }
}

fn describe_action(store: &str, title: Option<&str>, reason: ActionReason) -> Text {
    let game = title.map_or_else(|| "le jeu".into(), |t| format!("« {t} »"));
    let (what, body, page) = match reason {
        ActionReason::SessionExpired => (
            "reconnexion nécessaire",
            "Votre session a expiré. Reconnectez-vous pour continuer.".into(),
            Page::Accounts,
        ),
        ActionReason::Captcha => (
            "vérification demandée",
            format!("Ouvrez la page de la boutique pour ajouter {game}."),
            Page::Home,
        ),
        ActionReason::TwoFactor => (
            "code de sécurité demandé",
            "Reconnectez-vous et saisissez le code sur la page de la boutique.".into(),
            Page::Accounts,
        ),
        ActionReason::AcceptTerms => (
            "conditions à lire",
            format!("La boutique demande votre accord avant d'ajouter {game}."),
            Page::Home,
        ),
        ActionReason::CheckPossession => (
            "ajout à vérifier",
            format!("Impossible de confirmer que {game} est sur votre compte."),
            Page::Home,
        ),
        ActionReason::MarketingOptOut => (
            "abonnement à retirer",
            format!("Un abonnement publicitaire est resté actif après l'ajout de {game}."),
            Page::Home,
        ),
    };
    Text {
        title: format!("{store} : {what}"),
        body,
        page,
        silent: false,
    }
}

/// Une notification lâchée trop tôt ne signale plus son clic.
static SHOWN: Mutex<VecDeque<ToastNotification>> = Mutex::new(VecDeque::new());
const MAX_SHOWN: usize = 20;

pub fn show(notice: &Notice) -> Result<()> {
    let text = describe(notice);
    let xml = document(&text)?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    let page = text.page;
    toast.Activated(&TypedEventHandler::new(
        move |_: Ref<ToastNotification>, _: Ref<IInspectable>| {
            events::open(Some(page));
            Ok(())
        },
    ))?;
    ToastNotificationManager::CreateToastNotifierWithId(&app_id())?.Show(&toast)?;

    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    shown.push_back(toast);
    if shown.len() > MAX_SHOWN {
        shown.pop_front();
    }
    Ok(())
}

/// Les titres viennent de l'extérieur : posés comme texte, jamais collés dans le XML.
fn document(text: &Text) -> Result<XmlDocument> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        r#"<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual><audio silent="{}"/></toast>"#,
        text.silent
    )))?;
    let lines = xml.GetElementsByTagName(h!("text"))?;
    for (i, line) in [&text.title, &text.body].into_iter().enumerate() {
        lines
            .Item(i as u32)?
            .AppendChild(&xml.CreateTextNode(&HSTRING::from(line))?)?;
    }
    Ok(xml)
}

/// À l'arrêt : un clic sur une notification orpheline ne ferait rien.
pub fn clear() {
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if !shown.is_empty() {
        let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&app_id()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acquired(titles: &[&str]) -> Text {
        describe(&Notice::Acquired {
            titles: titles.iter().map(|t| t.to_string()).collect(),
        })
    }

    #[test]
    fn acquired_games_are_grouped() {
        assert_eq!(acquired(&["A"]).title, "Jeu ajouté à votre compte");
        assert_eq!(acquired(&["A"]).body, "« A »");
        assert_eq!(acquired(&["A", "B"]).body, "« A » et « B »");
        assert_eq!(acquired(&["A", "B", "C"]).body, "« A », « B » et « C »");
        let many = acquired(&["A", "B", "C", "D", "E"]);
        assert_eq!(many.title, "5 jeux ajoutés à votre compte");
        assert_eq!(many.body, "« A », « B » et 3 autres");
        assert_eq!(many.page, Page::History);
    }

    #[test]
    fn a_click_opens_the_page_where_the_user_can_act() {
        let page = |reason| describe_action("GOG", None, reason).page;
        assert_eq!(page(ActionReason::SessionExpired), Page::Accounts);
        assert_eq!(page(ActionReason::TwoFactor), Page::Accounts);
        assert_eq!(page(ActionReason::Captcha), Page::Home);
        assert_eq!(page(ActionReason::CheckPossession), Page::Home);
        assert_eq!(page(ActionReason::MarketingOptOut), Page::Home);
    }

    #[test]
    fn a_hostile_title_stays_text() {
        let text = acquired(&[r#"</text><action content="x" arguments="y"/> & <b>"#]);
        let xml = document(&text).unwrap();
        assert_eq!(
            xml.GetElementsByTagName(h!("action")).unwrap().Length(),
            Ok(0)
        );
        let body = xml
            .GetElementsByTagName(h!("text"))
            .unwrap()
            .Item(1)
            .unwrap();
        assert_eq!(body.InnerText().unwrap().to_string(), text.body);
        assert!(
            xml.GetXml()
                .unwrap()
                .to_string()
                .contains(r#"silent="true""#)
        );
    }

    /// Affiche une vraie notification, sous le nom de PowerShell : jamais ailleurs qu'en CI.
    #[test]
    fn windows_accepts_the_notification() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return println!("ignoré hors CI : visible à l'écran");
        }
        let count = || {
            let history = ToastNotificationManager::History().unwrap();
            history.GetHistoryWithId(&app_id()).unwrap().Size().unwrap()
        };
        let before = count();
        show(&Notice::Acquired {
            titles: vec!["Essai de razzia".into()],
        })
        .unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        assert_eq!(count(), before + 1);
        SHOWN.lock().unwrap().drain(..).for_each(|t| {
            let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app_id());
            notifier.unwrap().Hide(&t).unwrap();
        });
    }
}
