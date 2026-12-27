//! Icône et menu de la zone de notification.
#![allow(unsafe_code)]

use crate::{
    events::{self, Event},
    registry,
};
use razzia_contracts::{
    api::{AccountState, AppSnapshot, Phase, StoreMode},
    offer::OfferState,
};
use std::sync::Mutex;
use tauri::{
    AppHandle, Manager, Wry,
    image::Image,
    include_image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
};
use windows::{
    Win32::UI::{
        HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
        WindowsAndMessaging::{FindWindowW, SM_CXSMICON},
    },
    core::w,
};

struct Tray {
    icon: TrayIcon,
    check: MenuItem<Wry>,
    pause: MenuItem<Wry>,
    view: Mutex<View>,
    drawn: Mutex<Option<Look>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct View {
    paused: bool,
    can_check: bool,
    alert: bool,
    tooltip: String,
}

impl View {
    fn new(s: &AppSnapshot) -> Self {
        let actions = s
            .current
            .iter()
            .filter(|o| o.state == OfferState::ActionRequired)
            .count();
        let expired = s.accounts.iter().any(|a| {
            a.state == AccountState::Expired && s.settings.modes.get(a.store) != StoreMode::Off
        });
        let status = match s.phase {
            _ if actions > 1 => format!("{actions} actions requises"),
            _ if actions == 1 => "une action requise".into(),
            _ if expired => "reconnexion nécessaire".into(),
            Phase::Idle => "à jour".into(),
            Phase::Checking => "vérification en cours".into(),
            Phase::Claiming => "ajout en cours".into(),
            Phase::Paused => "en pause".into(),
            Phase::Offline => "hors ligne".into(),
        };
        Self {
            paused: s.phase == Phase::Paused,
            can_check: s.phase == Phase::Idle,
            alert: actions > 0 || expired,
            tooltip: format!("razzia : {status}"),
        }
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let item = |id, text, enabled| MenuItem::with_id(app, id, text, enabled, None::<&str>);
    let open = item("open", "Ouvrir razzia", true)?;
    let check = item("check", "Vérifier maintenant", false)?;
    let pause = item("pause", "Mettre en pause", true)?;
    let quit = item("quit", "Quitter", true)?;
    let line = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &line, &check, &pause, &line, &quit])?;

    let look = Look::current(false);
    let icon = TrayIconBuilder::new()
        .icon(look.image())
        .tooltip("razzia")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|_, event| match event.id().as_ref() {
            "open" => events::open(None),
            "check" => events::send(Event::CheckNow),
            "pause" => events::send(Event::TogglePause),
            _ => events::send(Event::Quit),
        })
        .on_tray_icon_event(|_, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                events::open(None);
            }
        })
        .build(app)?;
    app.manage(Tray {
        icon,
        check,
        pause,
        view: Mutex::default(),
        drawn: Mutex::new(Some(look)),
    });
    Ok(())
}

pub fn update(app: &AppHandle, snapshot: &AppSnapshot) {
    let view = View::new(snapshot);
    let tray = app.state::<Tray>();
    {
        let mut current = tray.view.lock().unwrap_or_else(|e| e.into_inner());
        if *current == view {
            return;
        }
        *current = view;
    }
    redraw(app);
}

/// Sans attendre : `core` ne doit jamais dépendre du fil principal.
pub fn redraw(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(error) = draw(&handle.state::<Tray>()) {
            tracing::warn!(%error, "zone de notification");
        }
    });
}

fn draw(tray: &Tray) -> tauri::Result<()> {
    let view = tray.view.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let look = Look::current(view.alert);
    let mut drawn = tray.drawn.lock().unwrap_or_else(|e| e.into_inner());
    if *drawn != Some(look) {
        tray.icon.set_icon(Some(look.image()))?;
        *drawn = Some(look);
    }
    tray.icon.set_tooltip(Some(&view.tooltip))?;
    tray.check.set_enabled(view.can_check)?;
    tray.pause.set_text(if view.paused {
        "Reprendre"
    } else {
        "Mettre en pause"
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    size: i32,
    light: bool,
    alert: bool,
}

impl Look {
    fn current(alert: bool) -> Self {
        let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        let size = unsafe {
            let dpi = FindWindowW(w!("Shell_TrayWnd"), None)
                .map_or_else(|_| GetDpiForSystem(), |bar| GetDpiForWindow(bar));
            GetSystemMetricsForDpi(SM_CXSMICON, dpi)
        };
        Self {
            size,
            light: registry::dword(personalize, "SystemUsesLightTheme") == Some(1),
            alert,
        }
    }

    /// Plus petite image au moins aussi grande que demandé : Windows ne fait que réduire.
    fn image(self) -> Image<'static> {
        let set = match (self.light, self.alert) {
            (false, false) => DARK,
            (false, true) => DARK_ALERT,
            (true, false) => LIGHT,
            (true, true) => LIGHT_ALERT,
        };
        let index = SIZES.iter().position(|s| *s >= self.size);
        set[index.unwrap_or(SIZES.len() - 1)].clone()
    }
}

const SIZES: [i32; 6] = [16, 20, 24, 32, 40, 48];
type Set = [Image<'static>; 6];

/// Le nom est celui du thème de la barre des tâches. Dessinées par `scripts/icones.mjs`.
const DARK: Set = [
    include_image!("icons/tray/dark-16.png"),
    include_image!("icons/tray/dark-20.png"),
    include_image!("icons/tray/dark-24.png"),
    include_image!("icons/tray/dark-32.png"),
    include_image!("icons/tray/dark-40.png"),
    include_image!("icons/tray/dark-48.png"),
];
const DARK_ALERT: Set = [
    include_image!("icons/tray/dark-alert-16.png"),
    include_image!("icons/tray/dark-alert-20.png"),
    include_image!("icons/tray/dark-alert-24.png"),
    include_image!("icons/tray/dark-alert-32.png"),
    include_image!("icons/tray/dark-alert-40.png"),
    include_image!("icons/tray/dark-alert-48.png"),
];
const LIGHT: Set = [
    include_image!("icons/tray/light-16.png"),
    include_image!("icons/tray/light-20.png"),
    include_image!("icons/tray/light-24.png"),
    include_image!("icons/tray/light-32.png"),
    include_image!("icons/tray/light-40.png"),
    include_image!("icons/tray/light-48.png"),
];
const LIGHT_ALERT: Set = [
    include_image!("icons/tray/light-alert-16.png"),
    include_image!("icons/tray/light-alert-20.png"),
    include_image!("icons/tray/light-alert-24.png"),
    include_image!("icons/tray/light-alert-32.png"),
    include_image!("icons/tray/light-alert-40.png"),
    include_image!("icons/tray/light-alert-48.png"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use razzia_contracts::offer::StoreId;
    use razzia_fakes::scenario::Scenario;

    fn view(scenario: Scenario) -> View {
        View::new(&scenario.snapshot(Default::default()))
    }

    #[test]
    fn the_icon_follows_the_snapshot() {
        let idle = view(Scenario::Active);
        assert!(!idle.alert && idle.can_check && !idle.paused);
        assert_eq!(idle.tooltip, "razzia : à jour");
        assert!(view(Scenario::ActionRequired).alert);
        assert!(view(Scenario::Paused).paused);
        assert!(!view(Scenario::Offline).can_check);
        assert!(!view(Scenario::Checking).can_check);
    }

    #[test]
    fn an_expired_account_only_matters_if_the_store_is_used() {
        let mut s = Scenario::Empty.snapshot(Default::default());
        s.accounts[0].state = AccountState::Expired;
        assert_eq!(s.accounts[0].store, StoreId::Epic);
        assert!(View::new(&s).alert);
        s.settings.modes.epic = StoreMode::Off;
        assert!(!View::new(&s).alert);
    }

    #[test]
    fn every_scale_gets_a_sharp_icon() {
        for (size, expected) in [(16, 16), (18, 20), (20, 20), (24, 24), (28, 32), (64, 48)] {
            for (light, alert) in [(false, false), (false, true), (true, false), (true, true)] {
                let look = Look { size, light, alert };
                assert_eq!(look.image().width(), expected);
            }
        }
    }
}
