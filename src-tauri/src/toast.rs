//! Windows notifications: texts, display, and page opened by a click.

use crate::{
    autostart, events,
    i18n::{self, Lang},
    paths,
    window::Page,
};
use razzia_contracts::{
    api::Notice,
    offer::{ActionReason, OfferKind, StoreId},
};
use std::{collections::VecDeque, sync::Mutex};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
    core::{HSTRING, IInspectable, Ref, Result, h},
};

/// Windows only shows notifications from an application it knows. The installer declares ours; a
/// development build borrows PowerShell's.
fn app_id() -> HSTRING {
    if autostart::is_installed() {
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
    /// Good news does not need a sound.
    silent: bool,
}

fn store_name(store: StoreId) -> &'static str {
    match store {
        StoreId::Epic => "Epic Games",
        StoreId::Gog => "GOG",
        StoreId::Steam => "Steam",
    }
}

fn describe(lang: Lang, notice: &Notice) -> Text {
    let t = lang.texts();
    match notice {
        Notice::Acquired { items } => Text {
            title: lang.line(lang.title(&t.added, &kinds(items.iter().map(|(kind, _)| kind)))),
            body: lang.list(&items.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>()),
            page: Page::History,
            silent: true,
        },
        Notice::Available { offers } => Text {
            title: lang.line({
                let title = lang.title(&t.free, &kinds(offers.iter().map(|(_, kind, _)| kind)));
                match offers.as_slice() {
                    [(store, ..)] => title.replace("{store}", store_name(*store)),
                    _ => title,
                }
            }),
            body: lang.list(&offers.iter().map(|(.., t)| t.as_str()).collect::<Vec<_>>()),
            page: Page::Home,
            silent: true,
        },
        Notice::Update { version } => Text {
            title: lang.line(t.update[0].replace("{version}", version)),
            body: lang.line(t.update[1].into()),
            page: Page::Settings,
            silent: true,
        },
        Notice::Updated { version } => Text {
            title: lang.line(t.updated.replace("{version}", version)),
            // Nothing to do: the title says it all.
            body: String::new(),
            page: Page::Settings,
            silent: true,
        },
        Notice::Action {
            store,
            item,
            reason,
        } => {
            // The sentence fits a game as well as a DLC: the kind changes nothing.
            let title = item.as_ref().map(|(_, title)| title.as_str());
            describe_action(lang, store_name(*store), title, *reason)
        }
    }
}

fn kinds<'a>(kinds: impl Iterator<Item = &'a OfferKind>) -> Vec<OfferKind> {
    kinds.copied().collect()
}

fn describe_action(lang: Lang, store: &str, title: Option<&str>, reason: ActionReason) -> Text {
    let t = lang.texts();
    let ([what, sentence], page) = match reason {
        ActionReason::SessionExpired => (t.session_expired, Page::Accounts),
        ActionReason::Captcha => (t.captcha, Page::Home),
        ActionReason::TwoFactor => (t.two_factor, Page::Accounts),
        ActionReason::AcceptTerms => (t.accept_terms, Page::Home),
        ActionReason::CheckPossession => (t.check_possession, Page::Home),
        ActionReason::StoreRefused => (t.store_refused, Page::Home),
        ActionReason::MarketingOptOut => (t.marketing, Page::Home),
    };
    let sentence = lang.line(sentence.into());
    Text {
        title: lang.label(store, what),
        // The game on its own line: inside the sentence, many languages would have to decline it.
        body: match title {
            Some(game) => format!("{}\n{sentence}", lang.line(lang.quoted(game))),
            None => sentence,
        },
        page,
        silent: false,
    }
}

/// A notification dropped too early no longer reports its click.
static SHOWN: Mutex<VecDeque<ToastNotification>> = Mutex::new(VecDeque::new());
const MAX_SHOWN: usize = 20;

pub fn show(notice: &Notice) -> Result<()> {
    let text = describe(i18n::current(), notice);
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

/// Titles come from outside: set as text, never pasted into the XML.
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

/// On exit: clicking an orphan notification would do nothing.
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
        let items = titles.iter().map(|t| (OfferKind::Game, t.to_string()));
        describe(
            Lang::Fr,
            &Notice::Acquired {
                items: items.collect(),
            },
        )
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
    fn texts_follow_the_language() {
        let available = |lang, titles: &[&str]| {
            let offers = titles
                .iter()
                .map(|t| (StoreId::Gog, OfferKind::Game, t.to_string()));
            describe(
                lang,
                &Notice::Available {
                    offers: offers.collect(),
                },
            )
        };
        assert_eq!(available(Lang::En, &["A"]).title, "Free game on GOG");
        assert_eq!(
            available(Lang::Pl, &["A", "B", "C", "D", "E"]).title,
            "5 darmowych gier do odebrania"
        );
        assert_eq!(
            available(Lang::Ja, &["A", "B", "C", "D"]).body,
            "「A」、「B」、ほか 2 件"
        );

        let action =
            |lang, title| describe_action(lang, "GOG", title, ActionReason::CheckPossession);
        assert_eq!(action(Lang::Fr, None).title, "GOG : ajout à vérifier");
        assert_eq!(
            action(Lang::En, Some("Hades")).body,
            "“Hades”\nCould not confirm that it was added to your account."
        );
        // The reading direction is forced, the Latin title isolated.
        let arabic = action(Lang::Ar, Some("Hades"));
        assert!(arabic.title.starts_with("\u{200f}GOG: "));
        assert!(
            arabic
                .body
                .starts_with("\u{200f}«\u{2068}Hades\u{2069}»\n\u{200f}")
        );
    }

    #[test]
    fn a_dlc_is_announced_as_a_dlc() {
        let dlc = |title: &str| (OfferKind::Dlc, title.to_owned());
        let added = |items| describe(Lang::Fr, &Notice::Acquired { items });
        assert_eq!(added(vec![dlc("A")]).title, "DLC ajouté à votre compte");
        let mixed = added(vec![dlc("A"), (OfferKind::Game, "B".into())]);
        assert_eq!(mixed.title, "2 contenus ajoutés à votre compte");
        let free = |count| {
            let offers = vec![(StoreId::Steam, OfferKind::Dlc, "A".to_owned()); count];
            describe(Lang::Fr, &Notice::Available { offers }).title
        };
        assert_eq!(free(1), "DLC gratuit sur Steam");
        assert_eq!(free(2), "2 DLC gratuits à récupérer");
    }

    #[test]
    fn an_installed_update_says_so_without_a_sound() {
        let version = "1.2.3".to_owned();
        let text = describe(Lang::Fr, &Notice::Updated { version });
        assert_eq!(text.title, "Razzia 1.2.3 est installé");
        assert!(text.body.is_empty() && text.silent);
        assert!(document(&text).is_ok());
    }

    /// A title that looks like a placeholder stays as it is.
    #[test]
    fn a_title_is_never_a_template() {
        assert_eq!(
            acquired(&["{n}", "{store}", "C", "D"]).body,
            "« {n} », « {store} » et 2 autres"
        );
    }

    #[test]
    fn a_click_opens_the_page_where_the_user_can_act() {
        let page = |reason| describe_action(Lang::Fr, "GOG", None, reason).page;
        assert_eq!(page(ActionReason::SessionExpired), Page::Accounts);
        assert_eq!(page(ActionReason::TwoFactor), Page::Accounts);
        assert_eq!(page(ActionReason::Captcha), Page::Home);
        assert_eq!(page(ActionReason::CheckPossession), Page::Home);
        assert_eq!(page(ActionReason::StoreRefused), Page::Home);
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

    /// Shows a real notification, under PowerShell's name: never outside CI.
    #[test]
    fn windows_accepts_the_notification() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return println!("skipped outside CI: visible on screen");
        }
        let count = || {
            let history = ToastNotificationManager::History().unwrap();
            history.GetHistoryWithId(&app_id()).unwrap().Size().unwrap()
        };
        let before = count();
        show(&Notice::Acquired {
            items: vec![(OfferKind::Game, "Razzia test".into())],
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
