// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Windows Taskbar Jump List: quick user tasks when right-clicking the
//! NectarLink icon on the taskbar or Start menu (`ICustomDestinationList`).

#![allow(unsafe_code)]

use std::path::Path;

use nectarlink_core::DeviceId;

use windows::{
    Win32::{
        Storage::EnhancedStorage::PKEY_Title,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, StructuredStorage::PROPVARIANT},
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::IPropertyStore,
            ShellLink,
        },
    },
    core::{HSTRING, Interface},
};

use super::with_com;
use crate::i18n::tr;

/// The command-line flag Jump List tasks pass back to NectarLink.
pub const ARG: &str = "--task";

/// The 5 user tasks shown in the Windows Taskbar Jump List: `(action,
/// title, description)`, in the app's language when the list is made (at
/// start, so a new language shows from the next one).
pub fn tasks() -> [(&'static str, String, String); 5] {
    [
        ("send-files", tr!("JumpList", "Send files"), tr!("JumpList", "Choose files to send to your phone")),
        (
            "send-clipboard",
            tr!("JumpList", "Send clipboard"),
            tr!("JumpList", "Send what's copied on this PC to your phone"),
        ),
        (
            "find-phone",
            tr!("JumpList", "Find phone"),
            tr!("JumpList", "Make your phone ring, even on silent"),
        ),
        (
            "take-photo",
            tr!("JumpList", "Take photo with phone"),
            tr!("JumpList", "Take a photo with your phone's camera and paste it here"),
        ),
        (
            "open-timeline",
            tr!("JumpList", "Open Timeline"),
            tr!("JumpList", "Open your cross-device Timeline"),
        ),
    ]
}

/// Builds the command-line arguments for a Jump List task, preserving
/// `--data-dir` when running with a custom data directory.
pub fn build_task_arguments(action: &str, custom_data_dir: Option<&Path>) -> String {
    if let Some(dir) = custom_data_dir {
        // A backslash before the closing quote would make it part of the path.
        let dir = dir.display().to_string();
        let dir = if dir.ends_with('\\') { format!("{dir}\\") } else { dir };
        format!("--data-dir \"{dir}\" {ARG} {action}")
    } else {
        format!("{ARG} {action}")
    }
}

/// Registers the 5 user tasks, and the phones' `screens` with their names, in
/// the Windows Taskbar Jump List for [`crate::win::toast::AUMID`].
/// Only for the primary profile, as on Linux: there's one list for all of them, and another
/// profile's would send the installed app's tasks to that one.
pub fn register(custom_data_dir: Option<&Path>, screens: &[(DeviceId, String)]) {
    if custom_data_dir.is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    if let Err(e) = try_register(&exe, custom_data_dir, screens) {
        tracing::debug!(error = %e, "couldn't update the taskbar Jump List");
    }
}

fn try_register(
    exe: &Path,
    custom_data_dir: Option<&Path>,
    screens: &[(DeviceId, String)],
) -> windows::core::Result<()> {
    // A phone's screen has an icon of its own; the tasks have the app's.
    let screen_icon = crate::core_host::try_data_dir().and_then(crate::app_shortcuts::screen_ico);
    let screens = screens.iter().map(|(device, name)| {
        (crate::app_shortcuts::task(device, crate::mirror::SCREEN_GEOMETRY), name.clone(), name.clone())
    });
    let screens: Vec<_> = screens.map(|entry| (entry, screen_icon.as_deref().unwrap_or(exe))).collect();
    let tasks = tasks().into_iter().map(|(action, title, tip)| ((action.to_owned(), title, tip), exe));
    with_com(|| {
        // SAFETY: Standard Win32 Shell COM calls (`ICustomDestinationList`, `IObjectCollection`,
        // `IShellLinkW`, `IPropertyStore`) on an apartment-initialized thread.
        unsafe {
            let dest_list: ICustomDestinationList =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
            dest_list.SetAppID(&HSTRING::from(crate::platform::toast::AUMID))?;
            let mut min_slots = 0u32;
            let _removed: IObjectArray = dest_list.BeginList(&mut min_slots)?;

            let collection: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            let exe_h = HSTRING::from(exe.as_os_str());

            for ((action, title, description), icon) in tasks.chain(screens) {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                link.SetPath(&exe_h)?;
                let args = build_task_arguments(&action, custom_data_dir);
                link.SetArguments(&HSTRING::from(args.as_str()))?;
                link.SetDescription(&HSTRING::from(description.as_str()))?;
                link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;

                let store: IPropertyStore = link.cast()?;
                store.SetValue(&PKEY_Title, &PROPVARIANT::from(title.as_str()))?;
                store.Commit()?;

                collection.AddObject(&link)?;
            }

            let tasks_array: IObjectArray = collection.cast()?;
            dest_list.AddUserTasks(&tasks_array)?;
            dest_list.CommitList()
        }
    })
}

/// Removes the app's Jump List when uninstalling.
pub fn unregister() {
    with_com(|| {
        // SAFETY: Standard Win32 Shell COM call on `ICustomDestinationList`.
        unsafe {
            if let Ok(dest_list) =
                CoCreateInstance::<_, ICustomDestinationList>(&DestinationList, None, CLSCTX_INPROC_SERVER)
            {
                let _ = dest_list.DeleteList(&HSTRING::from(crate::platform::toast::AUMID));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_arguments_preserve_custom_data_dir() {
        let root = build_task_arguments("send-files", Some(Path::new(r"D:\")));
        assert_eq!(root, r#"--data-dir "D:\\" --task send-files"#);
        assert_eq!(build_task_arguments("send-files", None), "--task send-files");
        let custom = Path::new(r"C:\Temp\nectarlink-test");
        assert_eq!(
            build_task_arguments("find-phone", Some(custom)),
            r#"--data-dir "C:\Temp\nectarlink-test" --task find-phone"#
        );
        let ids: Vec<&str> = tasks().iter().map(|(id, _, _)| *id).collect();
        assert_eq!(ids, ["send-files", "send-clipboard", "find-phone", "take-photo", "open-timeline"]);
    }
}
