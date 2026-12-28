//! Reads and writes in `HKEY_CURRENT_USER`. Declared protocols are only read.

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
    // SAFETY: `value` and `size` live during the call, and `size` is the exact size of `value`.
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

/// Declaration of a protocol or a file type, for the user or for the machine.
pub fn class(key: &str, name: &str) -> Option<String> {
    read_string(HKEY_CLASSES_ROOT, key, name)
}

fn read_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    // SAFETY: Windows writes at most `size` bytes, and the buffer holds at least as many.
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
    // SAFETY: `wide` lives during the call, ends with a zero, and its exact size is given.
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

/// Already absent: that is a success.
pub fn delete(key: &str, name: &str) -> Result<()> {
    // SAFETY: both strings live until the end of the statement.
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
    // SAFETY: the string lives until the end of the statement.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) }.ok()
}
