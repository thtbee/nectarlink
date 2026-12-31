// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Parses a hotkey string such as `"Ctrl+Alt+C"`, `"Ctrl+Alt+Space"`, `"Ctrl+Shift+F9"` or
/// ``"Ctrl+`"`` into `(HOT_KEY_MODIFIERS bits including MOD_NOREPEAT, virtual_key_code)`.
/// Punctuation keys come back as their US `VK_OEM_*` code ([`crate::hotkey_keys`]);
/// [`layout_vk`] finds the key on the PC's own layout when registering.
pub fn parse_hotkey(spec: &str) -> Option<(u32, u32)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let mut mods: u32 = 0;
    let mut key_vk: Option<u32> = None;
    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            return None;
        }
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "alt" => mods |= MOD_ALT.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" | "super" | "meta" => mods |= MOD_WIN.0,
            "space" | "spacebar" => {
                if key_vk.is_some() {
                    return None;
                }
                key_vk = Some(0x20);
            }
            _ => {
                if key_vk.is_some() {
                    return None;
                }
                let vk = if let Some(vk) = crate::hotkey_keys::vk(part) {
                    vk
                } else if part.len() == 1 {
                    let b = part.as_bytes()[0];
                    if b.is_ascii_alphabetic() {
                        u32::from(b.to_ascii_uppercase())
                    } else if b.is_ascii_digit() {
                        u32::from(b)
                    } else {
                        return None;
                    }
                } else {
                    let num_str = lower.strip_prefix('f')?;
                    let n: u32 = num_str.parse().ok()?;
                    if (1..=12).contains(&n) {
                        0x70 + (n - 1)
                    } else {
                        return None;
                    }
                };
                key_vk = Some(vk);
            }
        }
    }
    let vk = key_vk?;
    if mods == 0 || crate::hotkey_keys::needed_for_typing(mods, vk) {
        return None;
    }
    Some((mods | MOD_NOREPEAT.0, vk))
}

/// The key that types the same punctuation as the US key `vk` on the keyboard layout
/// in use, so ``Ctrl+` `` is the backtick key on a UK keyboard too (VK_OEM_8 there,
/// VK_OEM_3 in the US). Letters, digits and the rest stay as they are, as does a
/// punctuation key the layout has no plain key for (#1281).
fn layout_vk(vk: u32) -> u32 {
    let Some(ch) = crate::hotkey_keys::us_char(vk) else { return vk };
    // SAFETY: a plain query about the calling thread's keyboard layout; `ch` is ASCII.
    let found = unsafe { VkKeyScanW(ch as u16) };
    vk_from_scan(vk, found)
}

/// [`layout_vk`]'s choice from what `VkKeyScanW` said for the character: its key when
/// typed with no modifier, otherwise the US key.
pub(super) fn vk_from_scan(us_vk: u32, found: i16) -> u32 {
    if found == -1 {
        return us_vk;
    }
    let [vk, shift_state] = (found as u16).to_le_bytes();
    if shift_state != 0 || vk == 0 {
        return us_vk;
    }
    u32::from(vk)
}

/// Updates the Continuity Camera, Command Palette, and Shelf global hotkeys (`photo_spec`, `scan_spec`, `palette_spec`, and `shelf_spec`).
pub fn update_hotkeys(photo_spec: &str, scan_spec: &str, palette_spec: &str, shelf_spec: &str) {
    {
        let mut specs = HOTKEY_SPECS.lock().unwrap_or_else(|e| e.into_inner());
        *specs = (
            photo_spec.trim().to_owned(),
            scan_spec.trim().to_owned(),
            palette_spec.trim().to_owned(),
            shelf_spec.trim().to_owned(),
        );
    }
    apply_soon();
}

/// Wakes the tray's thread to register the shortcuts as they are now.
fn apply_soon() {
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: Posting WM_UPDATE_HOTKEYS to the tray window wakes the tray thread to apply hotkeys.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_UPDATE_HOTKEYS, WPARAM(0), LPARAM(0));
        }
    }
}

/// Sets the keys of the shortcuts for the phone beside the PC.
pub fn set_beside_hotkeys(keys: crate::beside_shortcuts::Keys) {
    *BESIDE_HOTKEYS.lock().unwrap_or_else(|e| e.into_inner()) = Some(keys);
    apply_soon();
}

/// Sets the shortcuts of saved adb commands.
pub fn set_adb_hotkeys(shortcuts: Vec<crate::adb_commands::Shortcut>) {
    let mut now = ADB_HOTKEYS.lock().unwrap_or_else(|e| e.into_inner());
    if *now != shortcuts {
        *now = shortcuts;
        drop(now);
        apply_soon();
    }
}

/// The number of the saved adb command the shortcut `id` was registered for.
pub(super) fn adb_command_of(id: i32) -> Option<u64> {
    let at = usize::try_from(id.checked_sub(HOTKEY_ADB_ID)?).ok()?;
    ADB_REGISTERED.lock().unwrap_or_else(|e| e.into_inner()).get(at).copied()
}

/// The shortcut with this ID was pressed where Windows doesn't see its keys
/// (`pointer_hooks`): it does what Windows' own message for it does.
pub fn shortcut_pressed(id: i32) {
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: a posted message without pointers, for this app's own window.
        let _ = unsafe { PostMessageW(Some(HWND(raw as *mut _)), WM_HOTKEY, WPARAM(id as usize), LPARAM(0)) };
    }
}

/// Sets the keys that type the newest one-time code (`""` turns it off).
pub fn set_type_otp_hotkey(spec: &str) {
    *OTP_HOTKEY.lock().unwrap_or_else(|e| e.into_inner()) = spec.trim().to_owned();
    apply_soon();
}

pub(super) unsafe fn apply_hotkeys_on_window(hwnd: HWND) {
    let (photo_spec, scan_spec, palette_spec, shelf_spec) =
        HOTKEY_SPECS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let otp_spec = OTP_HOTKEY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let beside = BESIDE_HOTKEYS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    // SAFETY: Unregistering and registering hotkeys on the thread that owns `hwnd`.
    unsafe {
        for id in hotkey_ids() {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
    }
    let mut adb = ADB_HOTKEYS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    adb.truncate(crate::adb_commands::MAX_SAVED);
    *ADB_REGISTERED.lock().unwrap_or_else(|e| e.into_inner()) = adb.iter().map(|a| a.number).collect();
    let mut taken = Vec::new();
    // Those the keyboard hook looks for while the mouse is on the phone.
    let mut on_phone = Vec::new();
    for (id, name, spec) in [
        (HOTKEY_PHOTO_ID, "take photo", photo_spec),
        (HOTKEY_SCAN_ID, "scan document", scan_spec),
        (HOTKEY_PALETTE_ID, "command palette", palette_spec),
        (HOTKEY_SHELF_ID, "shelf", shelf_spec),
        (HOTKEY_OTP_ID, "type code", otp_spec),
        (HOTKEY_SWITCH_ID, "mouse to the phone", beside.switch),
        (HOTKEY_LOCK_PHONE_ID, "lock phone", beside.lock),
        (HOTKEY_BESIDE_LEFT_ID, "beside on the left", beside.left),
        (HOTKEY_BESIDE_RIGHT_ID, "beside on the right", beside.right),
        (HOTKEY_BESIDE_TOP_ID, "beside at the top", beside.top),
        (HOTKEY_STAY_ID, "mouse stays here", beside.stay),
    ]
    .into_iter()
    .chain((HOTKEY_ADB_ID..).zip(adb).map(|(id, shortcut)| (id, "adb command", shortcut.keys)))
    {
        let Some((mods, vk)) = parse_hotkey(&spec) else { continue };
        let vk = layout_vk(vk);
        // SAFETY: on the thread that owns `hwnd`, as above.
        let registered = unsafe { RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(mods), vk) };
        if let Err(e) = registered {
            tracing::debug!(hotkey = %spec, action = name, error = %e, "could not register a global shortcut");
            taken.push(spec);
        } else if id >= HOTKEY_SWITCH_ID {
            let mods = mods & !MOD_NOREPEAT.0;
            on_phone.push(crate::pointer_flow::Shortcut { mods, code: vk, id });
        }
    }
    crate::platform::pointer_hooks::set_shortcuts(on_phone);
    // Settings says so beside the shortcut.
    if crate::hotkey_keys::set_taken(taken)
        && let Some(host) = crate::core_host::try_host()
    {
        host.hub.changed(crate::state::Changes::PREFS);
    }
}
