//! Lecture et écriture dans `HKEY_CURRENT_USER`. Les protocoles déclarés sont seulement lus.

use windows::{
    Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::Registry::{
            HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
        },
    },
    core::{HSTRING, Result},
};

pub fn dword(key: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` et `size` vivent pendant l'appel, et `size` est la taille exacte de `value`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(value)
}

pub fn string(key: &str, name: &str) -> Option<String> {
    read_string(HKEY_CURRENT_USER, key, name)
}

/// Déclaration d'un protocole ou d'un type de fichier, pour l'utilisateur ou pour la machine.
pub fn class(key: &str, name: &str) -> Option<String> {
    read_string(HKEY_CLASSES_ROOT, key, name)
}

fn read_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    // SAFETY: Windows écrit au plus `size` octets, et le tampon en contient au moins autant.
    let read = |buffer: Option<*mut u16>, size: &mut u32| unsafe {
        RegGetValueW(
            root,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            buffer.map(|b| b.cast()),
            Some(size),
        )
    };
    let mut size = 0;
    read(None, &mut size).ok().ok()?;
    let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
    read(Some(buffer.as_mut_ptr()), &mut size).ok().ok()?;
    let end = buffer.iter().position(|c| *c == 0)?;
    String::from_utf16(&buffer[..end]).ok()
}

pub fn set_string(key: &str, name: &str, value: &str) -> Result<()> {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: `wide` vit pendant l'appel, se termine par un zéro, et sa taille exacte est donnée.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(wide.as_ptr().cast()),
            size_of_val(wide.as_slice()) as u32,
        )
    }
    .ok()
}

/// Déjà absente : c'est un succès.
pub fn delete(key: &str, name: &str) -> Result<()> {
    // SAFETY: les deux chaînes vivent jusqu'à la fin de l'instruction.
    let status =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    status.ok()
}

#[cfg(test)]
pub fn delete_tree(key: &str) -> Result<()> {
    use windows::Win32::System::Registry::RegDeleteTreeW;
    // SAFETY: la chaîne vit jusqu'à la fin de l'instruction.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) }.ok()
}
