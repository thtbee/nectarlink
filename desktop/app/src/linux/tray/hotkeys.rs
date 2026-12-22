// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// Parses a hotkey string such as `"Ctrl+Alt+C"`, `"Ctrl+Alt+Space"`, `"Ctrl+Shift+F9"` or
/// ``"Ctrl+`"`` into `(HOT_KEY_MODIFIERS bits including MOD_NOREPEAT, virtual_key_code)`.
/// Punctuation keys come back as their US `VK_OEM_*` code ([`crate::hotkey_keys`]).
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
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" | "meta" => mods |= MOD_WIN,
            _ => {
                if key_vk.is_some() {
                    return None;
                }
                // `, -, =, [, ], \, ;, ', comma, period and / (#1281).
                if let Some(vk) = crate::hotkey_keys::vk(part) {
                    key_vk = Some(vk);
                    continue;
                }
                let vk = match lower.as_str() {
                    "space" | "spacebar" => 0x20,
                    "tab" => 0x09,
                    "enter" | "return" => 0x0D,
                    "esc" | "escape" => 0x1B,
                    "insert" | "ins" => 0x2D,
                    "delete" | "del" => 0x2E,
                    "home" => 0x24,
                    "end" => 0x23,
                    "pageup" | "pgup" => 0x21,
                    "pagedown" | "pgdn" => 0x22,
                    "left" => 0x25,
                    "up" => 0x26,
                    "right" => 0x27,
                    "down" => 0x28,
                    _ if part.len() == 1 => {
                        let b = part.as_bytes()[0];
                        if b.is_ascii_alphabetic() {
                            u32::from(b.to_ascii_uppercase())
                        } else if b.is_ascii_digit() {
                            u32::from(b)
                        } else {
                            return None;
                        }
                    }
                    _ => {
                        let num_str = lower.strip_prefix('f')?;
                        let n: u32 = num_str.parse().ok()?;
                        if (1..=12).contains(&n) {
                            0x70 + (n - 1)
                        } else {
                            return None;
                        }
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
    Some((mods | MOD_NOREPEAT, vk))
}

/// Updates the Continuity Camera, Command Palette, and Shelf global hotkeys
/// (`photo_spec`, `scan_spec`, `palette_spec`, and `shelf_spec`).
pub fn update_hotkeys(photo_spec: &str, scan_spec: &str, palette_spec: &str, shelf_spec: &str) {
    let mut specs = HOTKEY_SPECS.lock().unwrap_or_else(|e| e.into_inner());
    *specs = (
        photo_spec.trim().to_owned(),
        scan_spec.trim().to_owned(),
        palette_spec.trim().to_owned(),
        shelf_spec.trim().to_owned(),
    );
    drop(specs);
    HOTKEY_GENERATION.fetch_add(1, Ordering::Release);
}

pub(super) const X11_SHIFT_MASK: u32 = 1 << 0;
const X11_LOCK_MASK: u32 = 1 << 1;
pub(super) const X11_CONTROL_MASK: u32 = 1 << 2;
pub(super) const X11_MOD1_MASK: u32 = 1 << 3;
const X11_MOD2_MASK: u32 = 1 << 4;
pub(super) const X11_MOD4_MASK: u32 = 1 << 6;
const X11_CLEAN_MOD_MASK: u32 = X11_SHIFT_MASK | X11_CONTROL_MASK | X11_MOD1_MASK | X11_MOD4_MASK;

/// Converts `MOD_*` flags from [`parse_hotkey`] into an X11 modifier state mask.
pub(crate) fn mods_to_x11_mask(mods: u32) -> u32 {
    let mut mask = 0u32;
    if (mods & MOD_SHIFT) != 0 {
        mask |= X11_SHIFT_MASK;
    }
    if (mods & MOD_CONTROL) != 0 {
        mask |= X11_CONTROL_MASK;
    }
    if (mods & MOD_ALT) != 0 {
        mask |= X11_MOD1_MASK;
    }
    if (mods & MOD_WIN) != 0 {
        mask |= X11_MOD4_MASK;
    }
    mask
}

/// Converts a virtual key code from [`parse_hotkey`] into an X11 `KeySym` (`<X11/keysymdef.h>`).
pub(crate) fn vk_to_x11_keysym(vk: u32) -> Option<libc::c_ulong> {
    let keysym: u64 = match vk {
        0x20 => 0x0020,                               // XK_space
        0x09 => 0xFF09,                               // XK_Tab
        0x0D => 0xFF0D,                               // XK_Return
        0x1B => 0xFF1B,                               // XK_Escape
        0x2D => 0xFF63,                               // XK_Insert
        0x2E => 0xFFFF,                               // XK_Delete
        0x24 => 0xFF50,                               // XK_Home
        0x23 => 0xFF57,                               // XK_End
        0x21 => 0xFF55,                               // XK_Prior (PageUp)
        0x22 => 0xFF56,                               // XK_Next (PageDown)
        0x25 => 0xFF51,                               // XK_Left
        0x26 => 0xFF52,                               // XK_Up
        0x27 => 0xFF53,                               // XK_Right
        0x28 => 0xFF54,                               // XK_Down
        0x30..=0x39 => u64::from(vk),                 // XK_0..=XK_9
        0x41..=0x5A => u64::from(vk + 32),            // XK_a..=XK_z
        0x70..=0x7B => 0xFFBE + u64::from(vk - 0x70), // XK_F1..=XK_F12
        // XK_grave, XK_minus, XK_equal, XK_bracketleft and the rest (#1281).
        _ => u64::from(crate::hotkey_keys::keysym(vk)?),
    };
    Some(keysym as libc::c_ulong)
}

fn run_x11_hotkey_loop(stop: &AtomicBool, handler: &SharedHandler) {
    if !has_x11_display() {
        return;
    }
    // SAFETY: Dynamically loads libX11.so.6 and resolves standard Xlib symbols.
    unsafe {
        let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if lib.is_null() {
            tracing::debug!("libX11.so.6 not available for global hotkeys");
            return;
        }

        type FnXOpenDisplay = unsafe extern "C" fn(*const libc::c_char) -> *mut libc::c_void;
        type FnXCloseDisplay = unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int;
        type FnXDefaultRootWindow = unsafe extern "C" fn(*mut libc::c_void) -> libc::c_ulong;
        type FnXKeysymToKeycode = unsafe extern "C" fn(*mut libc::c_void, libc::c_ulong) -> libc::c_uchar;
        type FnXGrabKey = unsafe extern "C" fn(
            *mut libc::c_void,
            libc::c_int,
            libc::c_uint,
            libc::c_ulong,
            libc::c_int,
            libc::c_int,
            libc::c_int,
        ) -> libc::c_int;
        type FnXUngrabKey =
            unsafe extern "C" fn(*mut libc::c_void, libc::c_int, libc::c_uint, libc::c_ulong) -> libc::c_int;
        type FnXPending = unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int;
        type FnXNextEvent = unsafe extern "C" fn(*mut libc::c_void, *mut XEvent) -> libc::c_int;
        type FnXSync = unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> libc::c_int;
        type FnXConnectionNumber = unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int;
        type FnXSetErrorHandler = unsafe extern "C" fn(XErrorHandler) -> XErrorHandler;

        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let ptr = libc::dlsym(lib, $name.as_ptr());
                if ptr.is_null() {
                    return;
                }
                std::mem::transmute::<*mut libc::c_void, $ty>(ptr)
            }};
        }

        let x_open_display = sym!(c"XOpenDisplay", FnXOpenDisplay);
        let x_close_display = sym!(c"XCloseDisplay", FnXCloseDisplay);
        let x_default_root_window = sym!(c"XDefaultRootWindow", FnXDefaultRootWindow);
        let x_keysym_to_keycode = sym!(c"XKeysymToKeycode", FnXKeysymToKeycode);
        let x_grab_key = sym!(c"XGrabKey", FnXGrabKey);
        let x_ungrab_key = sym!(c"XUngrabKey", FnXUngrabKey);
        let x_pending = sym!(c"XPending", FnXPending);
        let x_next_event = sym!(c"XNextEvent", FnXNextEvent);
        let x_sync = sym!(c"XSync", FnXSync);
        let x_connection_number = sym!(c"XConnectionNumber", FnXConnectionNumber);
        let x_set_error_handler = sym!(c"XSetErrorHandler", FnXSetErrorHandler);

        let dpy = x_open_display(std::ptr::null());
        if dpy.is_null() {
            tracing::debug!("XOpenDisplay failed for global hotkeys");
            return;
        }
        let root = x_default_root_window(dpy);
        let fd = x_connection_number(dpy);

        const KEY_PRESS: libc::c_int = 2;
        const GRAB_MODE_ASYNC: libc::c_int = 1;
        const LOCK_COMBOS: [u32; 4] = [0, X11_LOCK_MASK, X11_MOD2_MASK, X11_LOCK_MASK | X11_MOD2_MASK];

        let mut applied_gen: u64 = 0;
        // (x11_clean_mods, keycode, TrayEvent)
        let mut grabbed: Vec<(u32, u32, TrayEvent)> = Vec::new();
        let mut last_fired: Option<(TrayEvent, Instant)> = None;

        while !stop.load(Ordering::Acquire) {
            let current_gen = HOTKEY_GENERATION.load(Ordering::Acquire);
            if current_gen != applied_gen {
                let (photo, scan, palette, shelf) =
                    HOTKEY_SPECS.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let targets = [
                    (photo.as_str(), TrayEvent::TakePhoto),
                    (scan.as_str(), TrayEvent::ScanDocument),
                    (palette.as_str(), TrayEvent::CommandPalette),
                    (shelf.as_str(), TrayEvent::Shelf),
                ];

                let _ = with_x11_error_guard(x_set_error_handler, x_sync, dpy, || {
                    for &(mods, keycode, _) in &grabbed {
                        for extra in LOCK_COMBOS {
                            let _ = x_ungrab_key(dpy, keycode as libc::c_int, mods | extra, root);
                        }
                    }
                    grabbed.clear();

                    for (spec, ev) in targets {
                        let Some((mods, vk)) = parse_hotkey(spec) else { continue };
                        let Some(keysym) = vk_to_x11_keysym(vk) else { continue };
                        let keycode = u32::from(x_keysym_to_keycode(dpy, keysym));
                        if keycode == 0 {
                            continue;
                        }
                        let x11_mods = mods_to_x11_mask(mods);
                        if x11_mods == 0 {
                            continue;
                        }
                        for extra in LOCK_COMBOS {
                            let _ = x_grab_key(
                                dpy,
                                keycode as libc::c_int,
                                x11_mods | extra,
                                root,
                                1, // owner_events = True
                                GRAB_MODE_ASYNC,
                                GRAB_MODE_ASYNC,
                            );
                        }
                        grabbed.push((x11_mods, keycode, ev));
                    }
                });
                applied_gen = current_gen;
            }

            while x_pending(dpy) > 0 {
                let mut event: XEvent = std::mem::zeroed();
                let _ = x_next_event(dpy, &mut event);
                if event.event_type == KEY_PRESS {
                    let clean_mods = event.xkey.state & X11_CLEAN_MOD_MASK;
                    let keycode = event.xkey.keycode;
                    if let Some(&(_, _, tray_ev)) =
                        grabbed.iter().find(|&&(m, kc, _)| m == clean_mods && kc == keycode)
                    {
                        let now = Instant::now();
                        let debounced = last_fired.is_some_and(|(prev_ev, prev_t)| {
                            prev_ev == tray_ev
                                && now.saturating_duration_since(prev_t) < Duration::from_millis(220)
                        });
                        if !debounced {
                            last_fired = Some((tray_ev, now));
                            record_foreground_window();
                            handler.emit(tray_ev);
                        }
                    }
                }
            }

            let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            let _ = libc::poll(&mut pfd, 1, 150);
        }

        let _ = with_x11_error_guard(x_set_error_handler, x_sync, dpy, || {
            for &(mods, keycode, _) in &grabbed {
                for extra in LOCK_COMBOS {
                    let _ = x_ungrab_key(dpy, keycode as libc::c_int, mods | extra, root);
                }
            }
        });
        let _ = x_close_display(dpy);
    }
}

pub(super) fn spawn_x11_hotkey_thread(
    stop: Arc<AtomicBool>,
    handler: Arc<SharedHandler>,
) -> Option<JoinHandle<()>> {
    if !has_x11_display() {
        return None;
    }
    std::thread::Builder::new()
        .name("tray-x11-hotkeys".into())
        .spawn(move || run_x11_hotkey_loop(&stop, &handler))
        .ok()
}

/// Maps an `org.freedesktop.portal.GlobalShortcuts` shortcut identifier to [`TrayEvent`].
pub(crate) fn parse_portal_shortcut_id(id: &str) -> Option<TrayEvent> {
    match id.trim() {
        "take-photo" => Some(TrayEvent::TakePhoto),
        "scan-document" => Some(TrayEvent::ScanDocument),
        "command-palette" => Some(TrayEvent::CommandPalette),
        "shelf" => Some(TrayEvent::Shelf),
        _ => None,
    }
}

/// Converts a NectarLink hotkey spec (e.g. `"Ctrl+Alt+C"`) into an XDG GlobalShortcuts
/// `preferred_trigger` string (e.g. `"CTRL+ALT+c"`).
pub(crate) fn hotkey_to_portal_trigger(spec: &str) -> Option<String> {
    let (mods, vk) = parse_hotkey(spec)?;
    let mut parts: Vec<String> = Vec::new();
    if (mods & MOD_CONTROL) != 0 {
        parts.push("CTRL".into());
    }
    if (mods & MOD_ALT) != 0 {
        parts.push("ALT".into());
    }
    if (mods & MOD_SHIFT) != 0 {
        parts.push("SHIFT".into());
    }
    if (mods & MOD_WIN) != 0 {
        parts.push("LOGO".into());
    }
    let key_name: String = match vk {
        0x20 => "space".into(),
        0x09 => "Tab".into(),
        0x0D => "Return".into(),
        0x1B => "Escape".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "Page_Up".into(),
        0x22 => "Page_Down".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x30..=0x39 => char::from(vk as u8).to_string(),
        0x41..=0x5A => char::from((vk as u8).to_ascii_lowercase()).to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        // "grave", "equal", "bracketleft" and the rest (#1281).
        _ => crate::hotkey_keys::keysym_name(vk)?.into(),
    };
    parts.push(key_name);
    Some(parts.join("+"))
}

/// The hotkeys as [`update_hotkeys`] last set them.
fn hotkey_specs() -> (String, String, String, String) {
    HOTKEY_SPECS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The portal shortcut IDs NectarLink binds for `specs` (those with a key).
pub(super) fn portal_shortcut_ids(specs: &(String, String, String, String)) -> Vec<&'static str> {
    let (photo, scan, palette, shelf) = specs;
    [("take-photo", photo), ("scan-document", scan), ("command-palette", palette), ("shelf", shelf)]
        .into_iter()
        .filter(|(_, spec)| hotkey_to_portal_trigger(spec).is_some_and(|t| !t.is_empty()))
        .map(|(id, _)| id)
        .collect()
}

/// Whether the portal already holds every shortcut in `wanted`, from a
/// `ListShortcuts` answer's IDs. Binding again would make KDE open its
/// shortcut dialog at every start.
pub(super) fn portal_has_shortcuts(listed: &[String], wanted: &[&str]) -> bool {
    wanted.iter().all(|id| listed.iter().any(|l| l == id))
}

/// The IDs in a `ListShortcuts` answer's `shortcuts` (`a(sa{sv})`).
pub(super) fn listed_shortcut_ids(value: &zbus::zvariant::Value<'_>) -> Vec<String> {
    use zbus::zvariant::Value;
    let Value::Array(list) = value else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| match item {
            Value::Value(inner) => match &**inner {
                Value::Structure(entry) => entry.fields().first().cloned(),
                _ => None,
            }
            .and_then(|id| if let Value::Str(id) = id { Some(id.to_string()) } else { None }),
            Value::Structure(entry) => match entry.fields().first() {
                Some(Value::Str(id)) => Some(id.to_string()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn bind_portal_global_shortcuts(
    conn: &zbus::blocking::Connection,
    session_path: zbus::zvariant::ObjectPath<'_>,
    bind_seq: &mut u64,
    specs: &(String, String, String, String),
) -> bool {
    use zbus::zvariant::Value;

    let (photo, scan, palette, shelf) = specs;
    // The desktop lists these in its shortcut settings, in the app's language.
    let specs = [
        ("take-photo", crate::i18n::tr!("Shortcuts", "Take photo with phone"), photo.as_str()),
        ("scan-document", crate::i18n::tr!("Shortcuts", "Scan document with phone"), scan.as_str()),
        ("command-palette", crate::i18n::tr!("Shortcuts", "Open Command Palette"), palette.as_str()),
        ("shelf", crate::i18n::tr!("Shortcuts", "Open File Shelf"), shelf.as_str()),
    ];

    let mut shortcuts: Vec<(&str, HashMap<&str, Value<'_>>)> = Vec::new();
    let mut triggers: Vec<String> = Vec::new();
    for (_, _, spec) in &specs {
        triggers.push(hotkey_to_portal_trigger(spec).unwrap_or_default());
    }
    for ((id, desc, _), trigger) in specs.iter().zip(triggers.iter()) {
        if trigger.is_empty() {
            continue;
        }
        let mut meta: HashMap<&str, Value<'_>> = HashMap::new();
        meta.insert("description", Value::from(desc.as_str()));
        meta.insert("preferred_trigger", Value::from(trigger.as_str()));
        shortcuts.push((*id, meta));
    }
    if shortcuts.is_empty() {
        return true;
    }

    *bind_seq += 1;
    let token = format!("nectarlink_gs_bind_{}", *bind_seq);
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));

    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.GlobalShortcuts"),
        "BindShortcuts",
        &(&session_path, shortcuts, "", options),
    )
    .is_ok()
}

fn try_run_wayland_portal_shortcuts(stop: &AtomicBool, handler: &SharedHandler) -> bool {
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    let Ok(conn) = zbus::blocking::Connection::session() else {
        return false;
    };
    if !super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
        return false;
    }
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&conn) else {
        return false;
    };
    let Ok(activated_rule) = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.portal.Desktop")
        .and_then(|b| b.interface("org.freedesktop.portal.GlobalShortcuts"))
        .and_then(|b| b.member("Activated"))
        .and_then(|b| b.path("/org/freedesktop/portal/desktop"))
        .map(|b| b.build())
    else {
        return false;
    };
    if dbus.add_match_rule(activated_rule).is_err() {
        return false;
    }
    if let Ok(resp_rule) = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.portal.Desktop")
        .and_then(|b| b.interface("org.freedesktop.portal.Request"))
        .and_then(|b| b.member("Response"))
        .map(|b| b.build())
    {
        let _ = dbus.add_match_rule(resp_rule);
    }

    let pid = std::process::id();
    let req_token = format!("nectarlink_gs_req_{pid}");
    let session_token = format!("nectarlink_gs_sess_{pid}");
    let mut create_opts: HashMap<&str, Value<'_>> = HashMap::new();
    create_opts.insert("handle_token", Value::from(req_token.as_str()));
    create_opts.insert("session_handle_token", Value::from(session_token.as_str()));

    let Ok(reply) = conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.GlobalShortcuts"),
        "CreateSession",
        &(create_opts,),
    ) else {
        return false;
    };

    let predicted_session_path =
        conn.unique_name().map(|u| u.as_str().trim_start_matches(':').replace('.', "_")).and_then(|sender| {
            ObjectPath::try_from(format!("/org/freedesktop/portal/desktop/session/{sender}/{session_token}"))
                .ok()
                .map(OwnedObjectPath::from)
        });

    let mut session_path: Option<OwnedObjectPath> = reply
        .body()
        .deserialize::<OwnedObjectPath>()
        .ok()
        .filter(|p| p.as_str().contains("/session/"))
        .or(predicted_session_path);

    let mut bind_seq: u64 = 0;
    // The hotkeys the portal holds for this session; None until its list is in.
    let mut applied: Option<(String, String, String, String)> = None;
    let list_token = format!("nectarlink_gs_list_{pid}");
    let mut listed = false;
    // Asks what the portal already has (KDE keeps an app's shortcuts between
    // runs); without an answer, binds as before.
    let list = |conn: &zbus::blocking::Connection,
                sp: &OwnedObjectPath,
                bind_seq: &mut u64,
                applied: &mut Option<(String, String, String, String)>| {
        let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
        opts.insert("handle_token", Value::from(list_token.as_str()));
        let asked = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.GlobalShortcuts"),
                "ListShortcuts",
                &(sp.as_ref(), opts),
            )
            .is_ok();
        if !asked {
            let specs = hotkey_specs();
            let _ = bind_portal_global_shortcuts(conn, sp.as_ref(), bind_seq, &specs);
            *applied = Some(specs);
        }
    };

    if let Some(ref sp) = session_path {
        list(&conn, sp, &mut bind_seq, &mut applied);
        listed = true;
    }

    let mut portal = super::DbusNameOwner::new("org.freedesktop.portal.Desktop");
    for msg in zbus::blocking::MessageIterator::from(&conn) {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let Ok(msg) = msg else {
            break;
        };
        let hdr = msg.header();
        let iface = hdr.interface().map(|i| i.as_str());
        let member = hdr.member().map(|m| m.as_str());
        let from_portal = matches!(
            iface,
            Some("org.freedesktop.portal.Request" | "org.freedesktop.portal.GlobalShortcuts")
        ) && portal.sent(&conn, &msg);

        if from_portal
            && iface == Some("org.freedesktop.portal.Request")
            && member == Some("Response")
            && let Ok((code, results)) = msg.body().deserialize::<(u32, HashMap<String, OwnedValue>)>()
        {
            let is_list = hdr.path().is_some_and(|p| p.as_str().ends_with(&format!("/{list_token}")));
            if is_list {
                if applied.is_none()
                    && let Some(ref sp) = session_path
                {
                    let ids = results.get("shortcuts").map(|v| listed_shortcut_ids(v)).unwrap_or_default();
                    let specs = hotkey_specs();
                    if code != 0 || !portal_has_shortcuts(&ids, &portal_shortcut_ids(&specs)) {
                        let _ = bind_portal_global_shortcuts(&conn, sp.as_ref(), &mut bind_seq, &specs);
                    }
                    applied = Some(specs);
                }
            } else {
                if code != 0 && session_path.is_none() {
                    return false;
                }
                if session_path.is_none()
                    && let Some(val) = results.get("session_handle")
                {
                    if let Ok(s) = <&str>::try_from(val)
                        && let Ok(op) = ObjectPath::try_from(s)
                    {
                        session_path = Some(OwnedObjectPath::from(op));
                    } else if let Ok(op) = <ObjectPath<'_>>::try_from(&**val) {
                        session_path = Some(OwnedObjectPath::from(op));
                    }
                }
            }
        }

        if !listed && let Some(ref sp) = session_path {
            list(&conn, sp, &mut bind_seq, &mut applied);
            listed = true;
        }

        // The user changed a hotkey: bind the new set (KDE then asks to confirm it).
        if let (Some(have), Some(sp)) = (&applied, &session_path) {
            let specs = hotkey_specs();
            if *have != specs {
                let _ = bind_portal_global_shortcuts(&conn, sp.as_ref(), &mut bind_seq, &specs);
                applied = Some(specs);
            }
        }

        if from_portal
            && iface == Some("org.freedesktop.portal.GlobalShortcuts")
            && member == Some("Activated")
            && let Ok((_sess, shortcut_id, _ts, _opts)) =
                msg.body().deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>()
            && let Some(ev) = parse_portal_shortcut_id(&shortcut_id)
        {
            record_foreground_window();
            handler.emit(ev);
        }
    }
    true
}

pub(super) fn spawn_wayland_global_shortcuts_listener(stop: Arc<AtomicBool>, handler: Arc<SharedHandler>) {
    let _ = std::thread::Builder::new().name("tray-wayland-shortcuts".into()).spawn(move || {
        if !try_run_wayland_portal_shortcuts(&stop, &handler) && !stop.load(Ordering::Acquire) {
            run_x11_hotkey_loop(&stop, &handler);
        }
    });
}
