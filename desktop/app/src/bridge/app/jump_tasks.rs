// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The Windows taskbar's Jump List tasks (`--task <action>`).

use super::*;

/// Taskbar tasks that came before the window was up, in order.
pub(super) static PENDING_JUMP_TASKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Executes one of the 5 Windows Taskbar Jump List tasks (`--task <action>`).
pub fn handle_jump_task(action: &str) {
    let action = action.trim().to_owned();
    if action.is_empty() {
        return;
    }
    let Some(qt) = controller() else {
        PENDING_JUMP_TASKS.lock().unwrap_or_else(|e| e.into_inner()).push(action);
        return;
    };
    dispatch_jump_task(&qt, action);
}

pub(super) fn dispatch_jump_task(qt: &CxxQtThread<qobject::AppController>, action: String) {
    // A phone app's shortcut (#370): it opens in an app window, nothing else shows.
    if let Some((device, pkg)) = crate::app_shortcuts::parse_task(&action) {
        crate::app_shortcuts::when_connected(device, action, move |device| {
            let data_dir = &core_host::host().data_dir;
            let fallback = nectarlink_core::parse_app_key(&pkg)
                .map_or_else(|| pkg.clone(), |(raw_pkg, _)| raw_pkg.to_owned());
            let label = crate::mirror::saved_label(data_dir, &device, &pkg).unwrap_or(fallback);
            crate::mirror::start_app(device, pkg, label)
        });
        return;
    }
    // A phone's whole screen, from a pin, a shortcut or the taskbar icon's
    // menu (#1829): as from Home, so the phone asks as it always does.
    if let Some(device) = crate::app_shortcuts::parse_screen_task(&action) {
        crate::app_shortcuts::when_connected(device, action, crate::mirror::show);
        return;
    }
    let _ = qt.queue(move |mut object| match action.as_str() {
        "send-files" => {
            object.as_mut().set_current_page(QString::from("home"));
            object.as_mut().activate_requested();
            object.file_picker_requested();
        }
        "send-clipboard" => {
            if let Some(device) = selected_device(object.current_device) {
                crate::clipboard::send_now(device);
            } else {
                object.toast(QString::from(&tr!("App", "No paired phone is connected.")));
            }
        }
        "find-phone" => {
            if let Some(device) = selected_device(object.current_device) {
                ring_device(device, true);
            } else {
                object.toast(QString::from(&tr!("App", "No paired phone is connected.")));
            }
        }
        "take-photo" => {
            crate::continuity_camera::start("photo");
        }
        "open-timeline" => {
            object.as_mut().set_current_page(QString::from("timeline"));
            object.activate_requested();
        }
        "open-guide" => {
            object.as_mut().set_current_page(QString::from("guide"));
            object.activate_requested();
        }
        "open-settings" => {
            object.as_mut().set_current_page(QString::from("settings"));
            object.activate_requested();
        }
        // Test hooks for screenshot automation; debug builds only.
        "open-home" if cfg!(debug_assertions) => {
            let _ = crate::settings::Settings::update(&core_host::host().data_dir, |st| {
                st.walkthrough_completed = true;
            });
            core_host::host().hub.changed(Changes::PREFS);
            object.as_mut().set_current_page(QString::from("home"));
            object.activate_requested();
        }
        s if cfg!(debug_assertions) && s.starts_with("page:") => {
            object.as_mut().set_current_page(QString::from(&s["page:".len()..]));
            object.activate_requested();
        }
        s if cfg!(debug_assertions) && s.starts_with("device:") => {
            let name = &s["device:".len()..];
            let row = core_host::host().hub.read(|st| st.devices.iter().position(|d| d.info.name == name));
            if let Some(row) = row {
                object.as_mut().set_current_device(row as i32);
            }
        }
        // Opens a paired phone's screen in its window, by the phone's name; debug builds only.
        s if cfg!(debug_assertions) && s.starts_with("mirror:") => {
            let name = &s["mirror:".len()..];
            let id = core_host::host()
                .hub
                .read(|st| st.devices.iter().find(|d| d.info.name == name).map(|d| d.id));
            if let Some(id) = id {
                crate::mirror::show(id);
            }
        }
        s if cfg!(debug_assertions) && s.starts_with("walkthrough-step:") => {
            if let Ok(step) = s["walkthrough-step:".len()..].parse::<u8>() {
                let _ = crate::settings::Settings::update(&core_host::host().data_dir, |st| {
                    st.walkthrough_completed = false;
                    st.walkthrough_step = step.min(6);
                });
                core_host::host().hub.changed(Changes::PREFS);
                object.activate_requested();
            }
        }
        s if s.starts_with("learn-more:") => {
            let key = &s["learn-more:".len()..];
            object.as_mut().set_current_page(QString::from("guide"));
            object.as_mut().open_guide_doc(&QString::from(key));
            object.activate_requested();
        }
        s if s.starts_with("show-me:") => {
            let target = &s["show-me:".len()..];
            object.as_mut().set_guide_doc_open(false);
            object.as_mut().trigger_highlight(&QString::from(target));
            object.activate_requested();
        }
        // Test hook for screenshots and theme checks; debug builds only.
        s if cfg!(debug_assertions) && s.starts_with("theme:") => {
            let mode = &s["theme:".len()..];
            // `<theme>` or `<theme>-dark` / `<theme>-light`; plain "graphite" is dark.
            use crate::settings::{ColorMode, Theme};
            let (name, color) = match mode.rsplit_once('-') {
                Some((name, "dark")) => (name, Some(ColorMode::Dark)),
                Some((name, "light")) => (name, Some(ColorMode::Light)),
                _ => (mode, None),
            };
            let _ = crate::settings::Settings::update(&core_host::host().data_dir, |st| {
                st.theme = Theme::parse(name);
                st.color_mode =
                    color.unwrap_or(if name == "graphite" { ColorMode::Dark } else { ColorMode::Light });
            });
            core_host::host().hub.changed(Changes::PREFS);
            object.activate_requested();
        }
        // Test hook for screenshots and theme checks; debug builds only.
        s if cfg!(debug_assertions) && s.starts_with("size:") => {
            let dims = &s["size:".len()..];
            object.as_mut().trigger_highlight(&QString::from(&format!("__size__:{dims}")));
        }
        // Test hook for screenshots and theme checks; debug builds only.
        s if cfg!(debug_assertions) && s.starts_with("grab:") => {
            let path = &s["grab:".len()..];
            object.as_mut().trigger_highlight(&QString::from(&format!("__grab__:{path}")));
        }
        other => {
            tracing::debug!(task = other, "unknown jump list task");
        }
    });
}
