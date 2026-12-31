// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What setup and the updater keep about the installation, under
//! `HKLM\Software\Nectarlink`, which only administrators can change and everyone can read. For an
//! installation that's only one account's, it's under that account's own key ([`scope::MINE_KEY`]).

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_DWORD,
            REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            RRF_SUBKEY_WOW6464KEY, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegFlushKey,
            RegGetValueW, RegSetValueExW,
        },
    },
    core::{HSTRING, PCWSTR},
};

use super::scope;

pub const KEY: &str = r"Software\Nectarlink";
/// Windows' own list of installed programs.
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink";

/// Where `key` is for this installation.
fn place(key: &str) -> (HKEY, &str) {
    match (scope::only_me(), key) {
        (false, _) => (HKEY_LOCAL_MACHINE, key),
        (true, KEY) => (HKEY_CURRENT_USER, scope::MINE_KEY),
        (true, _) => (HKEY_CURRENT_USER, key),
    }
}

/// The version that's installed.
pub fn installed_version() -> Option<String> {
    text(UNINSTALL_KEY, "DisplayVersion")
}

pub fn text(key: &str, name: &str) -> Option<String> {
    let (root, key) = place(key);
    text_in(root, key, name)
}

pub fn text_in(root: HKEY, key: &str, name: &str) -> Option<String> {
    // Long enough for a path.
    let mut buf = [0u16; 2048];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: `buf` and `size` describe a live UTF-16 buffer of the given byte size.
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    (status == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..len]))
}

pub fn number(key: &str, name: &str) -> Option<u32> {
    let (root, key) = place(key);
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a live buffer of the given byte size.
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(value)
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a key this program opened, closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn open(key: &str) -> Result<Key, String> {
    let (root, key) = place(key);
    let mut opened = HKEY::default();
    // SAFETY: a valid out pointer; the key is owned by the result.
    let status = unsafe {
        RegCreateKeyExW(
            root,
            &HSTRING::from(key),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_SET_VALUE | KEY_WOW64_64KEY,
            None,
            &mut opened,
            None,
        )
    };
    if status == ERROR_SUCCESS { Ok(Key(opened)) } else { Err(format!("RegCreateKeyExW: {}", status.0)) }
}

fn set(key: &str, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> Result<(), String> {
    let key = open(key)?;
    // SAFETY: a live key opened for setting values, and a buffer of `kind`.
    let status = unsafe { RegSetValueExW(key.0, &HSTRING::from(name), Some(0), kind, Some(bytes)) };
    if status == ERROR_SUCCESS { Ok(()) } else { Err(format!("RegSetValueExW: {}", status.0)) }
}

pub fn set_text(key: &str, name: &str, value: &str) -> Result<(), String> {
    let bytes: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    set(key, name, REG_SZ, &bytes)
}

pub fn set_number(key: &str, name: &str, value: u32) -> Result<(), String> {
    set(key, name, REG_DWORD, &value.to_le_bytes())
}

pub fn remove(key: &str, name: &str) {
    let (root, key) = place(key);
    // SAFETY: valid strings.
    let _ = unsafe { RegDeleteKeyValueW(root, &HSTRING::from(key), &HSTRING::from(name)) };
}

/// Has Windows write [`KEY`] to the disk now: after a power cut a note about files that were
/// swapped could be missing otherwise.
pub fn flush() {
    if let Ok(key) = open(KEY) {
        // SAFETY: a live key.
        let _ = unsafe { RegFlushKey(key.0) };
    }
}
