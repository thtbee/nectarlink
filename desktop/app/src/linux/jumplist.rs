// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Linux equivalent of Jump List tasks via freedesktop.org `.desktop` Desktop Actions
// (`~/.local/share/applications/nectarlink.desktop` + hicolor app icon).
//
// Desktop environments (GNOME Dash, KDE Plasma Task Manager, Cinnamon, XFCE) expose
// `[Desktop Action <id>]` entries in the launcher right-click menu, providing full
// parity with Windows taskbar Jump List tasks.

use std::path::{Path, PathBuf};

use nectarlink_core::DeviceId;

use crate::i18n::tr;

/// The command-line flag Jump List tasks pass back to NectarLink.
pub const ARG: &str = "--task";

/// Jump-list tasks exposed on the launcher / dock right-click menu, in the
/// app's language when the launcher file is written (at start).
/// Kept in parity with the Windows Jump List (`win/jumplist.rs`) and
/// `bridge::app::NectarLinkApp::dispatch_jump_task`.
pub fn tasks() -> [(&'static str, String, String); 5] {
    [
        (
            "send-files",
            tr!("JumpList", "Send files to phone"),
            tr!("JumpList", "Open the file picker to send files to your phone"),
        ),
        (
            "send-clipboard",
            tr!("JumpList", "Send clipboard to phone"),
            tr!("JumpList", "Send what's currently copied on this PC to your phone"),
        ),
        ("find-phone", tr!("JumpList", "Find phone"), tr!("JumpList", "Make your paired phone ring")),
        (
            "take-photo",
            tr!("JumpList", "Take photo with phone"),
            tr!("JumpList", "Capture a photo with your phone camera and paste it here"),
        ),
        (
            "open-timeline",
            tr!("JumpList", "Open Timeline"),
            tr!("JumpList", "Open the chronological activity feed in NectarLink"),
        ),
    ]
}

fn applications_dir() -> Option<PathBuf> {
    let base = dirs::data_local_dir().filter(|p| p.is_absolute())?;
    Some(base.join("applications"))
}

fn hicolor_icon_path() -> Option<PathBuf> {
    let base = dirs::data_local_dir().filter(|p| p.is_absolute())?;
    Some(base.join("icons/hicolor/256x256/apps/nectarlink.png"))
}

/// Where a package puts the icon for everyone, in every size.
const PACKAGED_ICONS: [&str; 2] = [
    "/usr/share/icons/hicolor/scalable/apps/nectarlink.svg",
    "/usr/local/share/icons/hicolor/scalable/apps/nectarlink.svg",
];

/// What the entry names as its icon: the package's, by name, so the desktop
/// picks the right size; otherwise a picture of the app's own, kept up to date.
fn desktop_icon() -> PathBuf {
    let named = PathBuf::from("nectarlink");
    let Some(own) = hicolor_icon_path() else { return named };
    if PACKAGED_ICONS.iter().any(|icon| Path::new(icon).is_file()) {
        // An earlier version's picture would go before the package's.
        let _ = std::fs::remove_file(&own);
        return named;
    }
    // The tarball in the home folder brings the sharper ones itself.
    let scalable = own.ancestors().nth(3).map(|theme| theme.join("scalable/apps/nectarlink.svg"));
    if scalable.is_some_and(|icon| icon.is_file()) {
        return named;
    }
    if let Err(e) = super::icon::write_png(&own, 256) {
        tracing::debug!(error = %e, "couldn't write the app menu's icon");
    }
    own
}

/// Register the application `.desktop` entry and 256x256 PNG icon in the user's XDG data dir.
///
/// Only installs into the user's real `~/.local/share/applications` when running as the
/// primary profile (`custom_data_dir.is_none()`), matching Windows Jump List registration.
/// `screens`: the phones whose screens it offers, with their names.
pub fn register(custom_data_dir: Option<&Path>, screens: &[(DeviceId, String)]) {
    if custom_data_dir.is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // An AppImage puts itself in the app menu this way, by its own path.
    let exe = super::autostart::launcher(&exe);
    let Some(apps_dir) = applications_dir() else {
        return;
    };
    let icon_path = desktop_icon();
    if let Err(e) = write_desktop_file_to(&apps_dir, &exe, &icon_path, custom_data_dir, screens) {
        tracing::debug!(error = %e, "couldn't update the desktop launcher actions");
    }
}

/// Render the `.desktop` entry content pointing at `exe` and `icon_path`.
pub fn build_desktop_file(
    exe: &Path,
    icon_path: &Path,
    custom_data_dir: Option<&Path>,
    screens: &[(DeviceId, String)],
) -> String {
    let exe_str = super::autostart::escape_desktop_exec_arg(&exe.to_string_lossy());
    let icon_str: String =
        icon_path.to_string_lossy().chars().filter(|&c| c != '\n' && c != '\r' && !c.is_control()).collect();

    let program = super::autostart::try_exec(exe);
    // One line of a key file each, in the app's language.
    let line = |text: String| text.chars().filter(|c| !c.is_control()).collect::<String>();
    let kind = line(tr!("JumpList", "Connect your phone and PC"));
    let about = line(tr!("JumpList", "Connect your Android phone and Linux PC"));

    // An action's name takes letters, digits and `-` only; what it runs says
    // which phone in full.
    let screens = screens.iter().map(|(device, name)| {
        let id: String = device.to_string().chars().take(8).collect();
        let task = crate::app_shortcuts::task(device, crate::mirror::SCREEN_GEOMETRY);
        (format!("screen-{id}"), task, name.clone())
    });
    let tasks = tasks().into_iter().map(|(id, title, _)| (id.to_owned(), id.to_owned(), title));
    let tasks: Vec<_> = tasks.chain(screens).collect();
    let actions_list: Vec<&str> = tasks.iter().map(|(id, _, _)| id.as_str()).collect();
    let mut content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.1\n\
         Name=NectarLink\n\
         GenericName={kind}\n\
         Comment={about}\n\
         Exec=\"{exe_str}\" %U\n\
         TryExec={program}\n\
         Icon={icon_str}\n\
         Terminal=false\n\
         Categories=Network;FileTransfer;Telephony;\n\
         Keywords=android;phone;sync;clipboard;notifications;files;mirror;sms;calls;\n\
         StartupNotify=true\n\
         MimeType=x-scheme-handler/nectarlink;x-scheme-handler/tel;x-scheme-handler/sms;x-scheme-handler/smsto;x-scheme-handler/geo;\n\
         StartupWMClass=nectarlink\n\
         Actions={};\n",
        actions_list.join(";")
    );

    for (id, action, title) in &tasks {
        // A title is one line of a key file.
        let title: String = title.chars().filter(|c| !c.is_control()).collect();
        let args = build_task_arguments(action, custom_data_dir);
        content.push_str(&format!(
            "\n[Desktop Action {id}]\n\
             Name={title}\n\
             Exec=\"{exe_str}\" {args}\n"
        ));
    }
    content
}

/// Write `nectarlink.desktop` into `dir` pointing at `exe` and `icon_path`.
/// Extracted so unit tests can verify `.desktop` generation inside a temp directory.
pub fn write_desktop_file_to(
    dir: &Path,
    exe: &Path,
    icon_path: &Path,
    custom_data_dir: Option<&Path>,
    screens: &[(DeviceId, String)],
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let desktop_path = dir.join("nectarlink.desktop");
    let content = build_desktop_file(exe, icon_path, custom_data_dir, screens);

    // Only when it changed: desktops scan their menus again at every write.
    super::autostart::write_if_changed(&desktop_path, &content)?;
    Ok(desktop_path)
}

/// Remove the user-level `.desktop` file and icon installed by [`register`].
pub fn unregister() {
    if let Some(dir) = applications_dir() {
        let _ = std::fs::remove_file(dir.join("nectarlink.desktop"));
        // The phone apps added to the menu.
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("nectarlink-app-") && name.ends_with(".desktop") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    if let Some(icon) = hicolor_icon_path() {
        let _ = std::fs::remove_file(icon);
    }
    super::media_tray::remove_icons();
}

/// Build the command-line argument string for a jump-list task.
/// Kept public so unit tests can verify `--data-dir` propagation without
/// touching the desktop environment.
pub fn build_task_arguments(action: &str, custom_data_dir: Option<&Path>) -> String {
    match custom_data_dir {
        Some(dir) => {
            let clean = super::autostart::escape_desktop_exec_arg(&dir.to_string_lossy());
            format!("--data-dir \"{clean}\" {ARG} {action}")
        }
        None => format!("{ARG} {action}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_omits_data_dir() {
        assert_eq!(build_task_arguments("send-files", None), "--task send-files");
    }

    #[test]
    fn custom_profile_quotes_data_dir() {
        let p = Path::new("/home/Alice Smith/.local/share/NectarLink Dev");
        let args = build_task_arguments("find-phone", Some(p));
        assert_eq!(args, "--data-dir \"/home/Alice Smith/.local/share/NectarLink Dev\" --task find-phone");
    }

    #[test]
    fn all_defined_tasks_have_non_empty_metadata() {
        let tasks = tasks();
        let ids: Vec<&str> = tasks.iter().map(|(id, _, _)| *id).collect();
        assert_eq!(ids, vec!["send-files", "send-clipboard", "find-phone", "take-photo", "open-timeline"]);
        for (action, title, tip) in &tasks {
            assert!(!action.is_empty());
            assert!(!title.is_empty());
            assert!(!tip.is_empty());
        }
    }

    #[test]
    fn write_desktop_file_generates_valid_actions_and_sections() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = Path::new("/usr/bin/nectarlink-desktop");
        let icon = Path::new("/home/user/.local/share/icons/hicolor/256x256/apps/nectarlink.png");

        let desktop_path =
            write_desktop_file_to(tmp.path(), exe, icon, None, &[]).expect("write desktop file");
        assert!(desktop_path.exists());

        let text = std::fs::read_to_string(&desktop_path).expect("read desktop file");
        assert!(text.contains("[Desktop Entry]"));
        // The same links as the packages' entry, which this one hides once written.
        let packaged = include_str!("../../../packaging/linux/nectarlink.desktop");
        // Every key the packaged one has, with its value where it's no text or path.
        let own: Vec<&str> = text.lines().take_while(|l| !l.starts_with("[Desktop Action")).collect();
        for line in packaged.lines().skip(1).take_while(|l| !l.starts_with("[Desktop Action")) {
            let Some((key, _)) = line.split_once('=') else { continue };
            match key {
                "Version" | "GenericName" | "Comment" | "Exec" | "Icon" => {
                    assert!(own.iter().any(|l| l.starts_with(&format!("{key}="))), "{key} is missing");
                }
                _ => assert!(own.contains(&line), "{line} differs from the packaged entry"),
            }
        }
        assert!(own.contains(&"TryExec=/usr/bin/nectarlink-desktop"));
        let mime = packaged.lines().find(|l| l.starts_with("MimeType=")).expect("packaged MimeType");
        assert!(mime.contains("x-scheme-handler/smsto;"));
        assert!(text.lines().any(|l| l == mime), "MimeType differs from the packaged entry's");
        assert!(text.contains("StartupWMClass=nectarlink"));
        assert!(text.contains("Actions=send-files;send-clipboard;find-phone;take-photo;open-timeline;"));
        assert!(text.contains(&format!("Icon={}", icon.display())));

        for (action, title, _) in tasks() {
            assert!(text.contains(&format!("[Desktop Action {action}]")), "missing section for {action}");
            assert!(text.contains(&format!("Name={title}")), "missing title for {action}");
            assert!(
                text.contains(&format!("Exec=\"/usr/bin/nectarlink-desktop\" --task {action}")),
                "missing Exec for {action}"
            );
        }
    }

    #[test]
    fn each_phones_screen_is_an_action_by_its_name() {
        let phone = DeviceId([7; 32]);
        let id: String = phone.to_string().chars().take(8).collect();
        let screens = [(phone, "Pixel\nExec=rm's screen".to_owned())];
        let text = build_desktop_file(Path::new("/usr/bin/nl"), Path::new("nectarlink"), None, &screens);
        assert!(text.contains(&format!("open-timeline;screen-{id};\n")), "{text}");
        let action = format!(
            "\n[Desktop Action screen-{id}]\nName=PixelExec=rm's screen\nExec=\"/usr/bin/nl\" --task open-screen:{phone}\n"
        );
        assert!(text.ends_with(&action), "a name stays on its line: {text}");
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric()));
    }
}
