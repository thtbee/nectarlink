// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn a_name_in_the_menu_keeps_its_underscore() {
    assert_eq!(menu_text("Pixel_9_Pro · 85%", true), "Pixel__9__Pro · 85%");
    // The old tray's menu is Qt's own, which shows it as it is.
    assert_eq!(menu_text("Pixel_9_Pro · 85%", false), "Pixel_9_Pro · 85%");
}

#[test]
fn parse_hotkey_recognizes_modifiers_and_keys() {
    let (mods, vk) = parse_hotkey("Ctrl+Alt+C").expect("Ctrl+Alt+C");
    assert_eq!(mods, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT);
    assert_eq!(vk, u32::from(b'C'));

    let (mods, vk) = parse_hotkey("Ctrl+Alt+Space").expect("Ctrl+Alt+Space");
    assert_eq!(mods, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT);
    assert_eq!(vk, 0x20);

    let (mods, vk) = parse_hotkey(" ctrl + shift + f10 ").expect("ctrl+shift+f10");
    assert_eq!(mods, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT);
    assert_eq!(vk, 0x79);

    let (mods, vk) = parse_hotkey("Super+Shift+F12").expect("Super+Shift+F12");
    assert_eq!(mods, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT);
    assert_eq!(vk, 0x70 + 11);

    let (mods, vk) = parse_hotkey("Alt+Tab").expect("Alt+Tab");
    assert_eq!(mods, MOD_ALT | MOD_NOREPEAT);
    assert_eq!(vk, 0x09);

    let (_, vk) = parse_hotkey("Ctrl+Enter").expect("Ctrl+Enter");
    assert_eq!(vk, 0x0D);
    let (_, vk) = parse_hotkey("Ctrl+Esc").expect("Ctrl+Esc");
    assert_eq!(vk, 0x1B);
    let (_, vk) = parse_hotkey("Ctrl+Ins").expect("Ctrl+Ins");
    assert_eq!(vk, 0x2D);
    let (_, vk) = parse_hotkey("Ctrl+Del").expect("Ctrl+Del");
    assert_eq!(vk, 0x2E);
    let (_, vk) = parse_hotkey("Ctrl+Home").expect("Ctrl+Home");
    assert_eq!(vk, 0x24);
    let (_, vk) = parse_hotkey("Ctrl+End").expect("Ctrl+End");
    assert_eq!(vk, 0x23);
    let (_, vk) = parse_hotkey("Ctrl+PgUp").expect("Ctrl+PgUp");
    assert_eq!(vk, 0x21);
    let (_, vk) = parse_hotkey("Ctrl+PgDn").expect("Ctrl+PgDn");
    assert_eq!(vk, 0x22);
    let (_, vk) = parse_hotkey("Ctrl+Left").expect("Ctrl+Left");
    assert_eq!(vk, 0x25);
    let (_, vk) = parse_hotkey("Ctrl+Up").expect("Ctrl+Up");
    assert_eq!(vk, 0x26);
    let (_, vk) = parse_hotkey("Ctrl+Right").expect("Ctrl+Right");
    assert_eq!(vk, 0x27);
    let (_, vk) = parse_hotkey("Ctrl+Down").expect("Ctrl+Down");
    assert_eq!(vk, 0x28);
    let (_, vk) = parse_hotkey("Ctrl+Plus").expect("Ctrl+Plus");
    assert_eq!(vk, 0xBB);
    let (_, vk) = parse_hotkey("Ctrl+Minus").expect("Ctrl+Minus");
    assert_eq!(vk, 0xBD);
    let (_, vk) = parse_hotkey("Ctrl+Comma").expect("Ctrl+Comma");
    assert_eq!(vk, 0xBC);
    let (_, vk) = parse_hotkey("Ctrl+Period").expect("Ctrl+Period");
    assert_eq!(vk, 0xBE);
}

#[test]
fn parse_hotkey_rejects_missing_modifier_or_key() {
    assert!(parse_hotkey("").is_none());
    assert!(parse_hotkey("none").is_none());
    assert!(parse_hotkey("NONE").is_none());
    assert!(parse_hotkey("C").is_none());
    assert!(parse_hotkey("F5").is_none());
    assert!(parse_hotkey("Ctrl+Alt").is_none());
    assert!(parse_hotkey("Ctrl+Alt+C+D").is_none());
    assert!(parse_hotkey("Ctrl+F13").is_none());
    assert!(parse_hotkey("Ctrl+UnknownKey").is_none());
    assert!(parse_hotkey("`").is_none(), "punctuation needs a modifier too");
    assert!(parse_hotkey("Ctrl+`+C").is_none());
    assert!(parse_hotkey("Ctrl+C").is_none(), "copying stays with the apps");
    assert!(parse_hotkey("Shift+H").is_none());
}

#[test]
fn punctuation_keys_become_x11_keysyms_and_portal_triggers() {
    // Left Ctrl+` for the Shelf (#1281).
    assert_eq!(parse_hotkey("Ctrl+`"), Some((MOD_CONTROL | MOD_NOREPEAT, 0xC0)));
    assert_eq!(vk_to_x11_keysym(0xC0), Some(0x60), "XK_grave");
    assert_eq!(hotkey_to_portal_trigger("Ctrl+`").as_deref(), Some("CTRL+grave"));
    assert_eq!(hotkey_to_portal_trigger("Ctrl+Shift+/").as_deref(), Some("CTRL+SHIFT+slash"));
    assert_eq!(hotkey_to_portal_trigger("Super+[").as_deref(), Some("LOGO+bracketleft"));
    assert_eq!(hotkey_to_portal_trigger("Ctrl+Plus").as_deref(), Some("CTRL+equal"));
    for (name, keysym) in [
        ("-", 0x2D),
        ("=", 0x3D),
        ("[", 0x5B),
        ("]", 0x5D),
        ("\\", 0x5C),
        (";", 0x3B),
        ("'", 0x27),
        (",", 0x2C),
        (".", 0x2E),
        ("/", 0x2F),
    ] {
        let (_, vk) = parse_hotkey(&format!("Ctrl+{name}")).expect(name);
        assert_eq!(vk_to_x11_keysym(vk), Some(keysym), "{name}");
    }
}

#[test]
fn own_windows_are_told_by_their_process() {
    let (us, other) = (std::process::id(), std::process::id() + 1);
    assert!(is_own_window("NectarLink", Some(us)));
    assert!(is_own_window("Pixel 9", Some(us)), "a mirrored phone's window");
    assert!(!is_own_window("NectarLink releases - Browser", Some(other)));
    assert!(is_own_window("NectarLink", None), "a desktop that doesn't tell");
    assert!(!is_own_window("Editor", None));
    assert!(is_own_window(" ", Some(other)), "no title, no target");
}

#[test]
fn only_window_ids_that_arent_numbers_are_kept() {
    assert_eq!(parse_window_handle("0x3a00007"), Some(0x3a0_0007));
    assert_eq!(raw_window_id(0x3a0_0007), 0x3a0_0007.to_string());
    let uuid = "{0f7a1a3e-7a52-4a7c-9d0c-aa3b2f0f3b11}";
    let handle = parse_window_handle(uuid).unwrap();
    assert_eq!(raw_window_id(handle), uuid);
    assert!(!is_numeric_window_id(handle));
    for n in 0..2 * MAX_WINDOW_IDS {
        parse_window_handle(&format!("{{window-{n}}}"));
    }
    assert!(window_id_map().lock().unwrap().len() <= MAX_WINDOW_IDS);
}

#[test]
fn tray_lifecycle_and_window_tracking_work() {
    assert!(!is_window_alive_and_visible(0));
    assert!(!focus_window(0));
    // Non-existent window handle must honestly report false rather than faking focus.
    {
        let mut guard = LAST_EXTERNAL_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((0x7FFF_4242, "Nonexistent Window".into()));
    }
    assert!(!is_window_alive_and_visible(0x7FFF_4242));
    assert!(!focus_window(0x7FFF_4242));

    let labels = MenuLabels {
        open: "Open".into(),
        now_playing: "Now playing".into(),
        command_palette: "Command Palette".into(),
        shelf: "Shelf".into(),
        take_photo: "Take photo".into(),
        scan_document: "Scan document".into(),
        find_phone: "Find phone".into(),
        open_link: "Open link".into(),
        pause_notifications: "Pause".into(),
        resume_notifications: "Resume".into(),
        clear_notifications: "Clear".into(),
        show_island: "Show Nectar Island".into(),
        quit: "Quit".into(),
    };
    let tray = Tray::create("NectarLink", labels, |_| {}).expect("create tray");
    tray.set_tooltip("NectarLink · Pixel 9");
    tray.set_find_phone_enabled(true);
    assert!(tray.icon_path.as_deref().is_some_and(std::path::Path::exists));
    drop(tray);
}

#[test]
fn tmp_cache_dir_requires_private_owned_directory() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    // SAFETY: `geteuid` takes no arguments and cannot fail.
    let euid = unsafe { libc::geteuid() };

    // Fresh directory is created with mode 0o700 and accepted.
    let fresh = tempfile::tempdir().expect("tempdir");
    let created = verified_tmp_cache_dir(fresh.path(), euid).expect("fresh cache dir");
    let meta = std::fs::symlink_metadata(&created).expect("metadata");
    assert!(meta.is_dir());
    assert!(!meta.file_type().is_symlink());
    assert_eq!(meta.uid(), euid);
    assert_eq!(meta.mode() & 0o077, 0);

    // Group- or world-accessible permissions are rejected.
    std::fs::set_permissions(&created, std::fs::Permissions::from_mode(0o755)).expect("chmod 755");
    assert!(verified_tmp_cache_dir(fresh.path(), euid).is_none());

    // A symlink at the target path is rejected.
    let link_base = tempfile::tempdir().expect("link tempdir");
    let target_dir = link_base.path().join("other");
    std::fs::create_dir(&target_dir).expect("target dir");
    symlink(&target_dir, link_base.path().join(format!("nectarlink-{euid}"))).expect("symlink");
    assert!(verified_tmp_cache_dir(link_base.path(), euid).is_none());

    // A regular file at the target path is rejected.
    let file_base = tempfile::tempdir().expect("file tempdir");
    std::fs::write(file_base.path().join(format!("nectarlink-{euid}")), b"").expect("regular file");
    assert!(verified_tmp_cache_dir(file_base.path(), euid).is_none());

    // A directory owned by a different uid than expected is rejected.
    let uid_base = tempfile::tempdir().expect("uid tempdir");
    assert!(verified_tmp_cache_dir(uid_base.path(), euid.wrapping_add(1)).is_none());
}

#[test]
fn parse_tray_helper_action_maps_all_menu_items() {
    assert_eq!(parse_tray_helper_action("OPEN\n"), Some(TrayEvent::Open));
    assert_eq!(parse_tray_helper_action("LEFT_CLICK"), None);
    assert_eq!(parse_tray_click("LEFT_CLICK"), Some(Click::Left));
    assert_eq!(parse_tray_click("DOUBLE_CLICK\n"), Some(Click::Double));
    assert_eq!(parse_tray_click("MIDDLE_CLICK"), Some(Click::Middle));
    assert_eq!(parse_tray_click("OPEN"), None);
    assert_eq!(parse_tray_helper_action("NOW_PLAYING"), Some(TrayEvent::NowPlaying));
    assert_eq!(parse_tray_helper_action("COMMAND_PALETTE"), Some(TrayEvent::CommandPalette));
    assert_eq!(parse_tray_helper_action("SHELF"), Some(TrayEvent::Shelf));
    assert_eq!(parse_tray_helper_action("TAKE_PHOTO"), Some(TrayEvent::TakePhoto));
    assert_eq!(parse_tray_helper_action("SCAN_DOCUMENT"), Some(TrayEvent::ScanDocument));
    assert_eq!(parse_tray_helper_action("FIND_PHONE"), Some(TrayEvent::FindPhone));
    assert_eq!(parse_tray_helper_action("STOP_SHARING"), Some(TrayEvent::StopSharing));
    assert_eq!(parse_tray_helper_action("OPEN_LINK"), Some(TrayEvent::OpenLinkOnPhone));
    assert_eq!(parse_tray_helper_action("CLEAR_NOTIFICATIONS"), Some(TrayEvent::ClearNotifications));
    assert_eq!(parse_tray_helper_action("SHOW_ISLAND"), Some(TrayEvent::ShowIsland));
    assert_eq!(parse_tray_helper_action("QUIT"), Some(TrayEvent::Quit));
    assert_eq!(parse_tray_helper_action("UNKNOWN"), None);
}

#[test]
fn portal_shortcut_mapping_and_triggers_work() {
    assert_eq!(parse_portal_shortcut_id("take-photo"), Some(TrayEvent::TakePhoto));
    assert_eq!(parse_portal_shortcut_id("scan-document"), Some(TrayEvent::ScanDocument));
    assert_eq!(parse_portal_shortcut_id("command-palette"), Some(TrayEvent::CommandPalette));
    assert_eq!(parse_portal_shortcut_id("shelf"), Some(TrayEvent::Shelf));
    assert_eq!(
        parse_portal_shortcut_id("lock-phone"),
        Some(TrayEvent::Beside(crate::beside_shortcuts::Action::Lock))
    );
    assert_eq!(parse_portal_shortcut_id("unknown"), None);
    let adb = crate::adb_commands::id_of(7);
    assert_eq!(parse_portal_shortcut_id(&adb), Some(TrayEvent::AdbCommand(7)));

    assert_eq!(hotkey_to_portal_trigger("Ctrl+Alt+C").as_deref(), Some("CTRL+ALT+c"));
    assert_eq!(hotkey_to_portal_trigger("Ctrl+Alt+Space").as_deref(), Some("CTRL+ALT+space"));
    assert_eq!(hotkey_to_portal_trigger("Super+Shift+F9").as_deref(), Some("SHIFT+LOGO+F9"));
    assert!(hotkey_to_portal_trigger("none").is_none());
}

#[test]
fn only_shortcuts_with_a_key_go_to_the_portal() {
    let mut specs = (
        "Ctrl+Alt+C".to_owned(),
        String::new(),
        "Ctrl+Alt+Space".to_owned(),
        "Ctrl+Alt+S".to_owned(),
        String::new(),
        Vec::new(),
    );
    assert_eq!(portal_shortcut_ids(&specs), ["take-photo", "command-palette", "shelf"]);
    // Off until the user turns it on, so a desktop doesn't ask about it on its own.
    specs.4 = "Ctrl+Alt+P".to_owned();
    assert_eq!(portal_shortcut_ids(&specs), ["take-photo", "command-palette", "shelf", "lock-phone"]);
    let adb = |number, keys: &str| crate::adb_commands::Shortcut {
        number,
        name: "Restart".into(),
        keys: keys.into(),
    };
    specs.5 = vec![adb(1, "Ctrl+Alt+1"), adb(2, "none")];
    assert_eq!(portal_shortcut_ids(&specs)[4..], [crate::adb_commands::id_of(1)]);
}

#[test]
fn x11_hotkey_mapping_covers_modifiers_and_virtual_keys() {
    let (mods, vk) = parse_hotkey("Ctrl+Alt+Space").expect("Ctrl+Alt+Space");
    assert_eq!(mods_to_x11_mask(mods), X11_CONTROL_MASK | X11_MOD1_MASK);
    assert_eq!(vk_to_x11_keysym(vk), Some(0x0020));

    let (mods, vk) = parse_hotkey("Super+Shift+C").expect("Super+Shift+C");
    assert_eq!(mods_to_x11_mask(mods), X11_MOD4_MASK | X11_SHIFT_MASK);
    assert_eq!(vk_to_x11_keysym(vk), Some(u64::from(b'c')));

    let (_, vk_f1) = parse_hotkey("Ctrl+F1").expect("Ctrl+F1");
    assert_eq!(vk_to_x11_keysym(vk_f1), Some(0xFFBE));
    let (_, vk_f12) = parse_hotkey("Ctrl+F12").expect("Ctrl+F12");
    assert_eq!(vk_to_x11_keysym(vk_f12), Some(0xFFBE + 11));
    assert_eq!(vk_to_x11_keysym(0x0D), Some(0xFF0D));
    assert_eq!(vk_to_x11_keysym(0x1B), Some(0xFF1B));
    assert_eq!(vk_to_x11_keysym(0xFFFF), None);

    let before = HOTKEY_GENERATION.load(Ordering::Acquire);
    update_hotkeys("Ctrl+Alt+C", "Ctrl+Alt+D", "Ctrl+Alt+Space", "Ctrl+Alt+S");
    assert!(HOTKEY_GENERATION.load(Ordering::Acquire) > before);
}

#[test]
fn hide_tray_icon_toggles_state_while_keeping_tray_alive() {
    let _guard = HIDDEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let labels = MenuLabels {
        open: "Open".into(),
        now_playing: "Now playing".into(),
        command_palette: "Command Palette".into(),
        shelf: "Shelf".into(),
        take_photo: "Take photo".into(),
        scan_document: "Scan document".into(),
        find_phone: "Find phone".into(),
        open_link: "Open link".into(),
        pause_notifications: "Pause".into(),
        resume_notifications: "Resume".into(),
        clear_notifications: "Clear".into(),
        show_island: "Show Nectar Island".into(),
        quit: "Quit".into(),
    };
    set_hidden(true);
    assert!(is_hidden());
    let tray = Tray::create("NectarLink", labels, |_| {}).expect("create hidden tray");
    tray.set_tooltip("NectarLink · hidden");
    tray.set_find_phone_enabled(true);
    set_hidden(false);
    assert!(!is_hidden());
    drop(tray);
}

#[test]
fn animation_settings_refresh_the_appearance() {
    assert!(is_portal_appearance_setting("org.freedesktop.appearance", "color-scheme"));
    assert!(is_portal_appearance_setting("org.freedesktop.appearance", "reduced-motion"));
    assert!(is_portal_appearance_setting("org.gnome.desktop.interface", "enable-animations"));
    assert!(is_portal_appearance_setting("org.kde.kdeglobals.KDE", "AnimationDurationFactor"));
    assert!(!is_portal_appearance_setting("org.kde.kdeglobals.KDE", "SingleClick"));
    assert!(!is_portal_appearance_setting("org.gnome.desktop.interface", "gtk-theme"));
}
