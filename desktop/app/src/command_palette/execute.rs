// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Executes a Command Palette item by `id`, closing the palette and returning
/// an optional [`PaletteUiAction`] if the main window needs to navigate or show
/// a sheet.
pub fn execute(id: &str) -> Option<PaletteUiAction> {
    let id = id.trim().to_owned();
    close();
    if id.is_empty() {
        return None;
    }

    if let Some(page) = id.strip_prefix("nav:") {
        return Some(PaletteUiAction::NavigatePage { page: page.to_owned(), device_index: None });
    }
    if id.starts_with(SETTING_PREFIX) {
        return Some(PaletteUiAction::OpenSetting { link: id });
    }
    if let Some(idx_str) = id.strip_prefix("nav_device:")
        && let Ok(idx) = idx_str.parse::<usize>()
    {
        return Some(PaletteUiAction::NavigatePage { page: "home".to_owned(), device_index: Some(idx) });
    }

    if id == "action:toggle_shelf" {
        crate::bridge::clipboard_overlays::toggle_shelf_from_anywhere();
        return None;
    }
    if id == "action:continuity_photo" {
        crate::continuity_camera::start("photo");
        return None;
    }
    if id == "action:continuity_scan" {
        crate::continuity_camera::start("scan");
        return None;
    }
    if id == "action:quit" {
        crate::bridge::app::ask_to_quit();
        return None;
    }
    if id == "action:pause_notifications" {
        crate::bridge::app::toggle_notifications_pause();
        return None;
    }
    if id == "action:own_popups" {
        crate::own_popups::ask_for_keys();
        return None;
    }
    if id == "action:show_island" {
        crate::bridge::app::request_show_island();
        return None;
    }
    if id == "action:open_link" {
        crate::links::open_copied_link_on_phone();
        return None;
    }
    if id == "action:sync_now" {
        if let Some(node) = core_host::node() {
            show_message(tr!("CommandPalette", "Syncing devices…"));
            core_host::spawn(async move { node.refresh().await });
        }
        return None;
    }
    if id == "action:doctor" {
        return Some(PaletteUiAction::OpenDoctor);
    }
    if id == "action:web_share" {
        return Some(PaletteUiAction::OpenWebShare);
    }
    if id == "action:pair" {
        return Some(PaletteUiAction::OpenPairing);
    }
    if id == "action:setup_walkthrough" {
        let _ = Settings::update(&core_host::host().data_dir, |s| {
            s.walkthrough_completed = false;
            s.walkthrough_step = 0;
        });
        core_host::host().hub.changed(Changes::PREFS);
        return Some(PaletteUiAction::OpenWalkthrough);
    }
    if id == "action:customize_home" {
        return Some(PaletteUiAction::CustomizeHome);
    }
    if id == "action:features_guide" {
        return Some(PaletteUiAction::NavigatePage { page: "guide".to_owned(), device_index: None });
    }
    if id == "action:wake_pc" {
        core_host::spawn(core_host::refresh_wake());
        let msg = core_host::host().hub.read(|s| match s.wake.primary() {
            Some(adapter) if s.wake.state_str() == "enabled" => {
                tr!("CommandPalette", "Phones can wake this PC through %1.", adapter.label)
            }
            Some(adapter) if s.wake.state_str() == "disabled" => {
                tr!("CommandPalette", "Wake-on-LAN is off on %1. Check Settings.", adapter.label)
            }
            Some(adapter) => {
                tr!(
                    "CommandPalette",
                    "Can't tell whether Wake-on-LAN is on for %1. Check Settings.",
                    adapter.label
                )
            }
            None => tr!("CommandPalette", "No physical network adapter found for Wake-on-LAN."),
        });
        show_message(msg);
        return Some(PaletteUiAction::NavigatePage { page: "settings".to_owned(), device_index: None });
    }

    if let Some(dev_str) = id.strip_prefix("action:send_clipboard:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        crate::clipboard::send_now(dev);
        return None;
    }
    if let Some(dev_str) = id.strip_prefix("action:ring:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        ring_device_from_palette(dev);
        return None;
    }
    if let Some(dev_str) = id.strip_prefix("action:open_last_photo:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        crate::photos::open_latest_photo(dev);
        return None;
    }
    if let Some(dev_str) = id.strip_prefix("action:record_voice:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        open_voice_recordings(dev);
        return None;
    }
    if let Some(dev_str) = id.strip_prefix("action:wifi_share:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        crate::wifi_share::open(dev);
        return None;
    }
    if let Some(dev_str) = id.strip_prefix("action:mirror_screen:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        crate::mirror::show(dev);
        return None;
    }
    if let Some(dev_str) = id.strip_prefix("action:type_on_phone:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        crate::mirror::toggle_remote_keyboard(dev);
        let idx = device_index_of(dev);
        return Some(PaletteUiAction::NavigatePage { page: "home".to_owned(), device_index: idx });
    }
    if let Some(dev_str) = id.strip_prefix("action:webcam:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        match crate::webcam::phase() {
            crate::webcam::Phase::Asking { .. } | crate::webcam::Phase::Streaming { .. } => {
                crate::webcam::stop();
                show_message(tr!("CommandPalette", "Stopped phone webcam."));
            }
            _ => {
                crate::webcam::start(Some(dev));
                show_message(tr!("CommandPalette", "Starting phone webcam…"));
            }
        }
        return None;
    }
    if let Some(dev_str) = id.strip_prefix("action:phone_storage:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        crate::transfers::while_opening_on_linux(move || {
            if let Err(e) = crate::storage::open_in_explorer(dev) {
                show_message(e);
            }
        });
        return None;
    }
    if let Some(dev_str) = id.strip_prefix("action:handoff_file:")
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        let idx = core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == dev));
        return Some(PaletteUiAction::OpenHandoffFilePicker { device_index: idx });
    }

    if let Some(rest) = id.strip_prefix("toggle:") {
        execute_phone_toggle(rest);
        return None;
    }

    if let Some(rest) = id.strip_prefix("text_thread:")
        && let Some((dev_str, thread_id)) = rest.split_once(':')
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        let idx = device_index_of(dev);
        crate::messages::open_thread_from_palette(dev, thread_id);
        return Some(PaletteUiAction::NavigatePage { page: "messages".to_owned(), device_index: idx });
    }

    if let Some(rest) = id.strip_prefix("text_contact:")
        && let Some((dev_str, payload)) = rest.split_once(':')
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        let (number, name) = payload.split_once('\t').unwrap_or((payload, payload));
        return Some(PaletteUiAction::StartChat {
            device_id: dev.to_string(),
            number: number.to_owned(),
            name: name.to_owned(),
        });
    }

    if let Some(rest) = id.strip_prefix("call_contact:")
        && let Some((dev_str, number)) = rest.split_once(':')
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        if crate::calls::can_dial(dev) {
            crate::calls::dial_from_palette(dev, number);
            let name = core_host::host().hub.read(|s| s.name_of(&dev)).unwrap_or_else(|| "phone".into());
            show_message(tr!("CommandPalette", "Calling %1 on %2…", number, name));
            return None;
        }
        return Some(PaletteUiAction::OpenDialer { device_id: dev.to_string(), number: number.to_owned() });
    }

    if let Some(rest) = id.strip_prefix("mirror_app:")
        && let Some((dev_str, payload)) = rest.split_once(':')
        && let Ok(dev) = dev_str.parse::<DeviceId>()
    {
        let (pkg, label) = payload.split_once('\t').unwrap_or((payload, payload));
        crate::mirror::start_app(dev, pkg.to_owned(), label.to_owned());
        return None;
    }

    if let Some(clip_id) = id.strip_prefix("clip_copy:") {
        crate::clipboard::copy_history_item(clip_id);
        return None;
    }

    if let Some(path_str) = id.strip_prefix("timeline_open:") {
        crate::transfers::open_or(PathBuf::from(path_str), || {
            show_message(tr!("CommandPalette", "That file isn't there any more."));
        });
        return None;
    }

    None
}

fn device_index_of(device: DeviceId) -> Option<usize> {
    core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == device))
}

fn ring_device_from_palette(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"));
    show_message(tr!("CommandPalette", "Ringing %1…", name));
    core_host::spawn(async move {
        if let Err(e) = node.ring(device, true).await {
            show_message(describe(&e));
        }
    });
}

fn open_voice_recordings(device: DeviceId) {
    let data_dir = &core_host::host().data_dir;
    let settings = crate::settings::saved(data_dir);
    let folder = crate::recordings::effective_folder(settings.recordings_folder.as_deref());
    let made = folder.clone();
    crate::transfers::while_opening(move || {
        let _ = std::fs::create_dir_all(&made);
    });
    crate::transfers::open(&folder);
    let phone_name =
        core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"));
    show_message(tr!("CommandPalette", "To record, start a voice note in NectarLink on %1.", phone_name));
}

fn execute_phone_toggle(rest: &str) {
    let parts: Vec<&str> = rest.split(':').collect();
    let Some(dev_str) = parts.first().copied() else { return };
    let Ok(device) = dev_str.parse::<DeviceId>() else { return };
    let Some(kind) = parts.get(1).copied() else { return };
    let Some(node) = core_host::node() else { return };

    let current = core_host::host().hub.read(|s| s.toggles.get(&device).cloned());
    let (toggle_id, val, label) = match kind {
        "dnd" => {
            let next = !current.as_ref().is_some_and(|t| t.dnd);
            (
                "dnd".to_owned(),
                PhoneToggleValue::Bool(next),
                if next {
                    tr!("CommandPalette", "Do Not Disturb turned on")
                } else {
                    tr!("CommandPalette", "Do Not Disturb turned off")
                },
            )
        }
        "flashlight" => {
            let next = !current.as_ref().and_then(|t| t.flashlight).unwrap_or(false);
            (
                "flashlight".to_owned(),
                PhoneToggleValue::Bool(next),
                if next {
                    tr!("CommandPalette", "Flashlight turned on")
                } else {
                    tr!("CommandPalette", "Flashlight turned off")
                },
            )
        }
        "wifi" => {
            let next = !current.as_ref().is_some_and(|t| t.wifi);
            (
                "wifi".to_owned(),
                PhoneToggleValue::Bool(next),
                if next {
                    tr!("CommandPalette", "Wi-Fi turned on")
                } else {
                    tr!("CommandPalette", "Wi-Fi turned off")
                },
            )
        }
        "bluetooth" => {
            let next = !current.as_ref().is_some_and(|t| t.bluetooth);
            (
                "bluetooth".to_owned(),
                PhoneToggleValue::Bool(next),
                if next {
                    tr!("CommandPalette", "Bluetooth turned on")
                } else {
                    tr!("CommandPalette", "Bluetooth turned off")
                },
            )
        }
        "ringer" => {
            let mode = parts.get(2).copied().unwrap_or(nectarlink_core::ringer_modes::RING);
            let desc = match mode {
                "silent" => tr!("CommandPalette", "Ringer set to silent"),
                "vibrate" => tr!("CommandPalette", "Ringer set to vibrate"),
                _ => tr!("CommandPalette", "Ringer set to sound"),
            };
            ("ringer".to_owned(), PhoneToggleValue::Mode(mode.to_owned()), desc)
        }
        _ => return,
    };

    core_host::host().hub.update(|s| {
        let Some(mut next) = s.toggles.get(&device).cloned() else { return Changes::NONE };
        match (toggle_id.as_str(), &val) {
            ("dnd", PhoneToggleValue::Bool(on)) => next.dnd = *on,
            ("flashlight", PhoneToggleValue::Bool(on)) => next.flashlight = Some(*on),
            ("wifi", PhoneToggleValue::Bool(on)) => next.wifi = *on,
            ("bluetooth", PhoneToggleValue::Bool(on)) => next.bluetooth = *on,
            ("ringer", PhoneToggleValue::Mode(m)) => next.ringer.clone_from(m),
            _ => {}
        }
        s.set_toggles(device, Some(next))
    });
    show_message(label);
    core_host::spawn(async move {
        if let Err(e) = node.set_phone_toggle(device, toggle_id, val).await {
            let latest = node.phone_toggles(device);
            core_host::host().hub.update(|s| s.set_toggles(device, latest));
            show_message(describe(&e));
        }
    });
}
