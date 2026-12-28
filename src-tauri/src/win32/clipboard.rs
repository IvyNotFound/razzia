//! Copie d'un secret, à la demande de l'utilisateur. Hors de l'historique (Win+V) et de la
//! synchronisation, et retirée ensuite si rien d'autre n'a été copié.

use super::signals;
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardOwner, GetClipboardSequenceNumber,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::CF_UNICODETEXT,
        },
    },
    core::{Error, PCWSTR, Result, w},
};

/// Numéro de séquence de notre dernière copie, tant qu'elle peut être encore là. 0 : aucune.
static PENDING: AtomicU32 = AtomicU32::new(0);

/// Formats que Windows lit pour savoir quoi faire d'une copie. Un zéro sur 32 bits veut dire non ;
/// le premier compte par sa seule présence.
const PRIVATE: [PCWSTR; 3] = [
    w!("ExcludeClipboardContentFromMonitorProcessing"),
    w!("CanIncludeInClipboardHistory"),
    w!("CanUploadToCloudClipboard"),
];

/// Copie `secret`, puis le retire après `lifetime`. Faux si la copie a échoué ; rien n'est alors resté.
pub fn copy_secret(secret: &str, lifetime: Duration) -> bool {
    let copied = signals::window().is_some_and(|owner| copy(owner, secret).is_ok());
    if copied {
        let ours = PENDING.load(Ordering::Relaxed);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(lifetime).await;
            // Une copie plus récente a son propre délai.
            if PENDING.load(Ordering::Relaxed) == ours {
                forget();
            }
        });
    }
    copied
}

/// Vide le presse-papiers s'il contient encore notre copie. Aussi appelé à l'arrêt.
pub fn forget() {
    let ours = PENDING.swap(0, Ordering::Relaxed);
    if ours != 0
        && let Some(owner) = signals::window()
    {
        clear(owner, ours);
    }
}

/// Ouvert, puis refermé quoi qu'il arrive. Personne d'autre ne peut y toucher entre-temps.
struct Clipboard;

impl Clipboard {
    fn open(owner: HWND) -> Result<Self> {
        let mut tries = 0;
        loop {
            // SAFETY: aucun pointeur ; un `hwnd` périmé rend une erreur.
            match unsafe { OpenClipboard(Some(owner)) } {
                Ok(()) => return Ok(Self),
                // Tenu un instant par un autre programme.
                Err(_) if tries < 10 => tries += 1,
                Err(error) => return Err(error),
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: ouvert par ce fil, dans `open`.
        let _ = unsafe { CloseClipboard() };
    }
}

fn copy(owner: HWND, secret: &str) -> Result<()> {
    let clipboard = Clipboard::open(owner)?;
    // SAFETY: le presse-papiers est ouvert par ce fil.
    unsafe { EmptyClipboard()? };
    let filled = fill(secret);
    if filled.is_err() {
        // SAFETY: comme ci-dessus.
        let _ = unsafe { EmptyClipboard() };
    }
    drop(clipboard);
    filled?;
    // SAFETY: deux lectures sans pointeur. Dans cet ordre, le numéro est bien celui de notre copie si
    // elle nous appartient encore après.
    let (sequence, still) = unsafe { (GetClipboardSequenceNumber(), GetClipboardOwner()) };
    if still.is_ok_and(|current| current == owner) {
        PENDING.store(sequence, Ordering::Relaxed);
    }
    Ok(())
}

/// Les interdictions d'abord : jamais de texte sans elles.
fn fill(secret: &str) -> Result<()> {
    for format in PRIVATE {
        // SAFETY: le nom est une constante terminée par un zéro.
        let format = unsafe { RegisterClipboardFormatW(format) };
        if format == 0 {
            return Err(Error::from_thread());
        }
        put(format, &[0, 0])?;
    }
    // Sans copie intermédiaire du secret, à part ce tampon, effacé juste après.
    let mut wide = Vec::with_capacity(secret.len() + 1);
    wide.extend(secret.encode_utf16().chain([0]));
    let done = put(CF_UNICODETEXT.0.into(), &wide);
    wide.fill(0);
    std::hint::black_box(&wide);
    done
}

fn put(format: u32, data: &[u16]) -> Result<()> {
    // SAFETY: le bloc a la taille de `data`, et l'écriture s'arrête à cette taille. Une fois accepté,
    // il appartient à Windows ; refusé, il est libéré ici.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, size_of_val(data))?;
        let filled = write(block, data)
            .and_then(|()| SetClipboardData(format, Some(HANDLE(block.0))).map(drop));
        if filled.is_err() {
            let _ = GlobalFree(Some(block));
        }
        filled
    }
}

/// # Safety
/// `block` est un bloc valide d'au moins la taille de `data`.
unsafe fn write(block: HGLOBAL, data: &[u16]) -> Result<()> {
    // SAFETY: garanti par l'appelant ; un bloc fraîchement alloué ne recouvre pas `data`.
    unsafe {
        let target = GlobalLock(block);
        if target.is_null() {
            return Err(Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), target.cast(), data.len());
        let _ = GlobalUnlock(block);
    }
    Ok(())
}

/// Vérifié une fois ouvert : la copie d'un autre programme n'est jamais effacée.
fn clear(owner: HWND, ours: u32) {
    let Ok(_clipboard) = Clipboard::open(owner) else {
        // Sans contenu ni valeur.
        return tracing::warn!("presse-papiers occupé, copie non retirée");
    };
    // SAFETY: le presse-papiers est ouvert par ce fil, aucun pointeur.
    unsafe {
        if GetClipboardSequenceNumber() == ours {
            let _ = EmptyClipboard();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        System::{DataExchange::GetClipboardData, Memory::GlobalSize},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
        },
    };

    const KEY: &str = "AAAAA-BBBBB-CCCCC";

    fn window() -> HWND {
        // SAFETY: classe système, aucun pointeur gardé. Fenêtre « message seulement », jamais affichée.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .unwrap()
    }

    fn read(owner: HWND, format: u32) -> Option<Vec<u16>> {
        let _clipboard = Clipboard::open(owner).unwrap();
        // SAFETY: le bloc reste valide tant que le presse-papiers est ouvert, et on lit sa taille.
        unsafe {
            let block = HGLOBAL(GetClipboardData(format).ok()?.0);
            let source = GlobalLock(block).cast::<u16>();
            let data = std::slice::from_raw_parts(source, GlobalSize(block) / 2).to_vec();
            let _ = GlobalUnlock(block);
            Some(data)
        }
    }

    fn text(owner: HWND) -> Option<String> {
        let data = read(owner, CF_UNICODETEXT.0.into())?;
        let end = data.iter().position(|c| *c == 0).unwrap();
        Some(String::from_utf16(&data[..end]).unwrap())
    }

    /// Touche au vrai presse-papiers : machine jetable seulement.
    #[test]
    fn a_secret_is_private_and_removed_unless_something_else_was_copied() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return println!("ignoré hors CI : touche au presse-papiers");
        }
        let (razzia, other) = (window(), window());
        copy(razzia, KEY).unwrap();
        assert_eq!(text(razzia).as_deref(), Some(KEY));
        for format in PRIVATE {
            // SAFETY: nom constant.
            let format = unsafe { RegisterClipboardFormatW(format) };
            assert_eq!(read(razzia, format).unwrap()[..2], [0, 0]);
        }

        // La lire, comme le fait un collage, ne change pas le numéro.
        let ours = PENDING.swap(0, Ordering::Relaxed);
        assert_ne!(ours, 0);
        clear(razzia, ours);
        assert_eq!(text(razzia), None, "notre copie doit partir");

        copy(razzia, KEY).unwrap();
        let ours = PENDING.swap(0, Ordering::Relaxed);
        copy(other, "autre chose").unwrap();
        clear(razzia, ours);
        assert_eq!(text(razzia).as_deref(), Some("autre chose"));

        // Même contenu, recopié par quelqu'un d'autre : ce n'est plus notre copie.
        copy(razzia, KEY).unwrap();
        let ours = PENDING.swap(0, Ordering::Relaxed);
        copy(other, KEY).unwrap();
        clear(razzia, ours);
        assert_eq!(text(razzia).as_deref(), Some(KEY));
        let last = PENDING.swap(0, Ordering::Relaxed);
        clear(other, last);
        assert_eq!(text(razzia), None);
        for hwnd in [razzia, other] {
            // SAFETY: créées par ce fil.
            unsafe { DestroyWindow(hwnd).unwrap() };
        }
    }
}
