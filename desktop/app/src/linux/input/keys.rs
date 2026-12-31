// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The kernel keeps only so many events for a desktop that's busy and drops
/// the rest: long text goes a few keys at a time.
const KEYS_AT_ONCE: usize = 16;
const BETWEEN_KEYS: std::time::Duration = std::time::Duration::from_millis(8);

/// Types arbitrary Unicode text (filtering carriage returns `\r`) without
/// exposing the text on any subprocess command line (`ps` / `/proc/<pid>/cmdline`).
pub fn type_text(text: &str) {
    let cleaned: String = text.chars().filter(|&c| c != '\r').collect();
    if cleaned.is_empty() {
        return;
    }

    // 1. `/dev/uinput`, pressing the keys that type each character on the
    //    user's layout. Without a known layout, skip it: a guessed layout
    //    types the wrong characters.
    let presses: Option<Vec<super::keymap::KeyPress>> =
        super::keymap::current().and_then(|km| cleaned.chars().map(|ch| km.press_for(ch)).collect());
    if let Some(ref presses) = presses
        && with_uinput(|u| {
            presses.chunks(KEYS_AT_ONCE).enumerate().all(|(i, some)| {
                if i > 0 {
                    std::thread::sleep(BETWEEN_KEYS);
                }
                some.iter().all(|p| u.key_combo(p.code, &press_mods(p)))
            })
        })
    {
        return;
    }

    // 2. On Wayland, try `org.freedesktop.portal.RemoteDesktop.NotifyKeyboardKeysym`.
    if with_wayland_portal(|p| {
        cleaned.chars().all(|ch| {
            let ks = char_to_x11_keysym(ch) as i32;
            p.keysym(ks, true) && p.keysym(ks, false)
        })
    }) {
        return;
    }

    // 3. On X11, try in-process XTest key injection when all characters map to keycodes.
    let mut xtest_typed = false;
    let _ = with_xtest(|api, dpy| unsafe {
        let shift_ks = (api.string_to_keysym)(c"Shift_L".as_ptr());
        let shift_kc = c_uint::from((api.keysym_to_keycode)(dpy, shift_ks));
        let mut steps: Vec<(c_uint, bool)> = Vec::with_capacity(cleaned.len());
        for ch in cleaned.chars() {
            let ks = c_ulong::from(char_to_x11_keysym(ch));
            let kc = (api.keysym_to_keycode)(dpy, ks);
            if kc == 0 {
                return;
            }
            let needs_shift = if let Some(kc_to_ks) = api.keycode_to_keysym {
                let unshifted = kc_to_ks(dpy, kc, 0);
                let shifted = kc_to_ks(dpy, kc, 1);
                unshifted != ks && shifted == ks
            } else {
                ch.is_ascii_uppercase()
                    || matches!(
                        ch,
                        '!' | '@'
                            | '#'
                            | '$'
                            | '%'
                            | '^'
                            | '&'
                            | '*'
                            | '('
                            | ')'
                            | '_'
                            | '+'
                            | '{'
                            | '}'
                            | '|'
                            | ':'
                            | '"'
                            | '<'
                            | '>'
                            | '?'
                            | '~'
                    )
            };
            steps.push((c_uint::from(kc), needs_shift));
        }
        for (kc, shift) in steps {
            let shift = shift && !is_held(KEY_LEFTSHIFT);
            if shift && shift_kc != 0 {
                let _ = (api.fake_key)(dpy, shift_kc, 1, 0);
            }
            let _ = (api.fake_key)(dpy, kc, 1, 0);
            let _ = (api.fake_key)(dpy, kc, 0, 0);
            if shift && shift_kc != 0 {
                let _ = (api.fake_key)(dpy, shift_kc, 0, 0);
            }
        }
        xtest_typed = true;
    });
    if xtest_typed {
        return;
    }

    // 4. Pipe text over stdin (`wtype -` or `xdotool type --file -`) so it is never on argv.
    if has_wayland_display() && run_with_stdin("wtype", &["-"], cleaned.as_bytes()) {
        return;
    }
    if !run_with_stdin(
        "xdotool",
        &["type", "--clearmodifiers", "--delay", "0", "--file", "-"],
        cleaned.as_bytes(),
    ) {
        let _ = run_with_stdin("wtype", &["-"], cleaned.as_bytes());
    }
}

/// Resolves a protocol key or shortcut name into `(keysym, extra_mods)`.
pub(crate) fn resolve_key(key: &str) -> Option<(String, &'static [KeyMod])> {
    const CTRL: &[KeyMod] = &[KeyMod::Ctrl];
    const WIN: &[KeyMod] = &[KeyMod::Win];
    const NONE: &[KeyMod] = &[];

    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (sym, mods): (&str, &'static [KeyMod]) = match lower.as_str() {
        "win" | "meta" => ("Super_L", NONE),
        "copy" => ("c", CTRL),
        "paste" => ("v", CTRL),
        "cut" => ("x", CTRL),
        "undo" => ("z", CTRL),
        "redo" => ("y", CTRL),
        "select_all" => ("a", CTRL),
        "task_view" => ("Tab", WIN),
        "enter" | "return" => ("Return", NONE),
        "backspace" => ("BackSpace", NONE),
        "tab" => ("Tab", NONE),
        "escape" | "esc" => ("Escape", NONE),
        "space" => ("space", NONE),
        "delete" | "del" => ("Delete", NONE),
        "insert" | "ins" => ("Insert", NONE),
        "up" => ("Up", NONE),
        "down" => ("Down", NONE),
        "left" => ("Left", NONE),
        "right" => ("Right", NONE),
        "home" => ("Home", NONE),
        "end" => ("End", NONE),
        "page_up" | "pageup" | "pgup" | "prior" => ("Prior", NONE),
        "page_down" | "pagedown" | "pgdn" | "next" => ("Next", NONE),
        "print" | "print_screen" | "printscreen" | "sysrq" => ("Print", NONE),
        "f1" => ("F1", NONE),
        "f2" => ("F2", NONE),
        "f3" => ("F3", NONE),
        "f4" => ("F4", NONE),
        "f5" => ("F5", NONE),
        "f6" => ("F6", NONE),
        "f7" => ("F7", NONE),
        "f8" => ("F8", NONE),
        "f9" => ("F9", NONE),
        "f10" => ("F10", NONE),
        "f11" => ("F11", NONE),
        "f12" => ("F12", NONE),
        "volume_up" | "xf86audioraisevolume" => ("XF86AudioRaiseVolume", NONE),
        "volume_down" | "xf86audiolowervolume" => ("XF86AudioLowerVolume", NONE),
        "volume_mute" | "xf86audiomute" => ("XF86AudioMute", NONE),
        "play_pause" | "media_play_pause" | "xf86audioplay" => ("XF86AudioPlay", NONE),
        "next_track" | "media_next" | "xf86audionext" => ("XF86AudioNext", NONE),
        "prev_track" | "media_previous" | "xf86audioprev" => ("XF86AudioPrev", NONE),
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_lowercase() || b.is_ascii_digit() {
                return Some((s.to_owned(), NONE));
            }
            return None;
        }
        _ => return None,
    };
    Some((sym.to_owned(), mods))
}

fn mod_name(m: KeyMod) -> &'static str {
    match m {
        KeyMod::Ctrl => "ctrl",
        KeyMod::Alt => "alt",
        KeyMod::Shift => "shift",
        KeyMod::Win => "super",
    }
}

/// Formats an `xdotool key` combo string (e.g. `"ctrl+shift+k"` or `"super+Tab"`)
/// for a protocol key and modifier list.
pub(crate) fn format_xdotool_combo(key: &str, mods: &[KeyMod]) -> Option<String> {
    let (sym, preset_mods) = resolve_key(key)?;
    let mut all_mods: Vec<KeyMod> = Vec::with_capacity(4);
    for &m in preset_mods.iter().chain(mods.iter()) {
        if !all_mods.contains(&m) {
            all_mods.push(m);
        }
    }
    if all_mods.is_empty() {
        return Some(sym);
    }
    let mut parts: Vec<&str> = all_mods.iter().map(|&m| mod_name(m)).collect();
    parts.push(&sym);
    Some(parts.join("+"))
}

fn mod_x11_keysym_name(m: KeyMod) -> &'static CStr {
    match m {
        KeyMod::Ctrl => c"Control_L",
        KeyMod::Alt => c"Alt_L",
        KeyMod::Shift => c"Shift_L",
        KeyMod::Win => c"Super_L",
    }
}

/// Presses a named key or shortcut with optional modifiers.
pub fn press_key(key: &str, mods: &[KeyMod]) {
    if key.eq_ignore_ascii_case("lock") {
        let _ = crate::links::power(PowerAction::Lock);
        return;
    }
    if key.eq_ignore_ascii_case("task_view") && mods.is_empty() && own_task_view() {
        return;
    }
    let is_sign = nectarlink_core::remote_keys::SIGNS.contains(&key);
    if is_sign || (key.len() == 1 && mods.is_empty()) {
        // Where this layout has it, with the Shift or AltGr a sign takes.
        if let Some((code, mut with)) = key_and_mods(key) {
            with.extend(mods.iter().map(|&m| evdev_key_for_mod(m)));
            with.sort_unstable();
            with.dedup();
            return press_code(code, &with);
        }
        if is_sign {
            return;
        }
    }
    let Some((sym, preset_mods)) = resolve_key(key) else {
        return;
    };
    let mut all_mods: Vec<KeyMod> = Vec::with_capacity(4);
    for &m in preset_mods.iter().chain(mods.iter()) {
        if !all_mods.contains(&m) {
            all_mods.push(m);
        }
    }
    // Those a phone has down do for this too, and stay down.
    all_mods.retain(|&m| !is_held(evdev_key_for_mod(m)));

    if let Some(evdev_code) = key_code_for_sym(&sym) {
        if is_held(evdev_code) {
            return;
        }
        let mod_codes: Vec<u16> = all_mods.iter().map(|&m| evdev_key_for_mod(m)).collect();
        if with_uinput(|u| u.key_combo(evdev_code, &mod_codes)) {
            return;
        }
        if with_wayland_portal(|p| {
            let mut ok = true;
            for &mc in &mod_codes {
                ok &= p.keycode(i32::from(mc), true);
            }
            ok &= p.keycode(i32::from(evdev_code), true);
            ok &= p.keycode(i32::from(evdev_code), false);
            for &mc in mod_codes.iter().rev() {
                ok &= p.keycode(i32::from(mc), false);
            }
            ok
        }) {
            return;
        }
    }

    if has_wayland_display() {
        let mut wtype_args: Vec<String> = Vec::new();
        for &m in &all_mods {
            let wm = match m {
                KeyMod::Ctrl => "ctrl",
                KeyMod::Alt => "alt",
                KeyMod::Shift => "shift",
                KeyMod::Win => "logo",
            };
            wtype_args.push("-M".into());
            wtype_args.push(wm.into());
        }
        wtype_args.push("-k".into());
        wtype_args.push(sym.clone());
        let refs: Vec<&str> = wtype_args.iter().map(String::as_str).collect();
        if run_quiet("wtype", &refs) {
            return;
        }
    }
    if let Ok(c_sym) = CString::new(sym.as_str()) {
        let mut injected = false;
        let _ = with_xtest(|api, dpy| unsafe {
            let ks = (api.string_to_keysym)(c_sym.as_ptr());
            if ks == 0 {
                return;
            }
            let kc = (api.keysym_to_keycode)(dpy, ks);
            if kc == 0 {
                return;
            }
            let mut mod_kcs: Vec<c_uint> = Vec::with_capacity(all_mods.len());
            for &m in &all_mods {
                let mks = (api.string_to_keysym)(mod_x11_keysym_name(m).as_ptr());
                let mkc = (api.keysym_to_keycode)(dpy, mks);
                if mkc != 0 {
                    mod_kcs.push(c_uint::from(mkc));
                }
            }
            for &mkc in &mod_kcs {
                let _ = (api.fake_key)(dpy, mkc, 1, 0);
            }
            let _ = (api.fake_key)(dpy, c_uint::from(kc), 1, 0);
            let _ = (api.fake_key)(dpy, c_uint::from(kc), 0, 0);
            for &mkc in mod_kcs.iter().rev() {
                let _ = (api.fake_key)(dpy, mkc, 0, 0);
            }
            injected = true;
        });
        if injected {
            return;
        }
    }
    if let Some(combo) = format_xdotool_combo(key, mods) {
        let _ = run_quiet("xdotool", &["key", "--clearmodifiers", &combo]);
    }
}

/// Executes a presentation slide action.
pub fn slide(action: SlideAction) {
    let key = match action {
        SlideAction::Next => "page_down",
        SlideAction::Previous => "page_up",
        SlideAction::Start => "f5",
        SlideAction::Stop => "escape",
        SlideAction::Black => "b",
    };
    press_key(key, &[]);
}
