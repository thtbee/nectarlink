// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone app on this PC's desktop (Windows) or app menu (Linux), #370: a
//! shortcut that starts NectarLink with `--task open-app:<phone>:<package>`,
//! which the running copy (or this one) answers by opening the app in an app
//! window. The shortcut carries the app's own icon, from the icons NectarLink
//! keeps for the Apps page: the phone's sharper one where there is one.
//!
//! The phone's whole screen gets the same (#1829), as `open-screen:<phone>`:
//! it goes by [`SCREEN`] where an app goes by its package, and has an icon of
//! its own (`screen_icon.rs`).

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use nectarlink_core::DeviceId;

use crate::{
    core_host,
    i18n::tr,
    mirror::SCREEN_GEOMETRY as SCREEN,
    state::{AppState, Changes, CoreStatus},
};

/// The task a shortcut passes, before `<phone>:<package>`.
pub const TASK_PREFIX: &str = "open-app:";

/// The task that shows a phone's whole screen, before `<phone>`.
pub const SCREEN_TASK_PREFIX: &str = "open-screen:";

/// The task that opens `pkg` on `device`, or its [`SCREEN`].
pub fn task(device: &DeviceId, pkg: &str) -> String {
    if pkg == SCREEN {
        return format!("{SCREEN_TASK_PREFIX}{device}");
    }
    format!("{TASK_PREFIX}{device}:{pkg}")
}

/// The phone whose screen a task shows, if it's one of these and well formed.
pub fn parse_screen_task(action: &str) -> Option<DeviceId> {
    action.strip_prefix(SCREEN_TASK_PREFIX)?.parse().ok()
}

/// Whether `action` is a task of a pin or shortcut, for an app or a screen.
pub fn is_task(action: &str) -> bool {
    parse_task(action).is_some() || parse_screen_task(action).is_some()
}

/// Whether a shortcut can open `pkg`: an app, or the phone's screen.
fn opens(pkg: &str) -> bool {
    pkg == SCREEN || nectarlink_core::is_app_key(pkg)
}

/// What `pkg`'s menu entry is called: its name, which no app has for the screen
/// (a package has a dot in it).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn file_key(pkg: &str) -> &str {
    if pkg == SCREEN { "phone-screen" } else { pkg }
}

/// What a pin or shortcut of `device`'s screen is called.
pub fn screen_name(s: &AppState, device: &DeviceId) -> String {
    tr!("Mirror", "%1's screen", s.distinct_name(device))
}

/// The taskbar ID of `device`'s screen: its window's, and its shortcut's, so a
/// pin made from the shortcut is the window's button too.
#[cfg(windows)]
pub fn screen_app_id(device: &DeviceId) -> String {
    format!("Nectarlink.Screen.{}", device.to_string().chars().take(8).collect::<String>())
}

/// More phones than this share one entry in the taskbar icon's menu.
const MOST_SCREENS: usize = 3;

/// The phones whose screens the taskbar icon's menu offers, with what each
/// entry says: every one, in the order they were paired, or with more than
/// [`MOST_SCREENS`] the one whose screen was shown last (`last`).
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn menu_screens(s: &AppState, last: Option<DeviceId>) -> Vec<(DeviceId, String)> {
    let mut phones: Vec<_> = s.devices.iter().filter(|d| !d.is_pc()).collect();
    if phones.len() > MOST_SCREENS {
        let one = phones.iter().find(|d| Some(d.id) == last).or(phones.first()).copied();
        phones = one.into_iter().collect();
    }
    phones.sort_by_key(|d| (d.paired_at, d.id.0));
    phones.into_iter().map(|d| (d.id, screen_name(s, &d.id))).collect()
}

/// The phone and package a task names, if it's one of these and well formed.
pub fn parse_task(action: &str) -> Option<(DeviceId, String)> {
    let rest = action.strip_prefix(TASK_PREFIX)?;
    let (device, pkg) = rest.split_once(':')?;
    let device: DeviceId = device.parse().ok()?;
    nectarlink_core::is_app_key(pkg).then(|| (device, pkg.to_owned()))
}

/// Whether the taskbar icon's menu is this copy's to write.
static KEEPS_MENU: AtomicBool = AtomicBool::new(false);

/// Writes the taskbar icon's menu (Windows' Jump List, a Linux launcher's
/// actions) from now on, with the phones as they're paired, named and
/// unpaired. Not for a test copy with a data folder of its own: there's one
/// menu for all of them.
pub fn keep_menu(custom_data_dir: bool) {
    if custom_data_dir || !supported() {
        return;
    }
    KEEPS_MENU.store(true, Ordering::Relaxed);
    sync_menu();
    core_host::host().hub.subscribe(Changes::DEVICES | Changes::STATUS, || {
        sync_menu();
        true
    });
}

/// Writes that menu again if the screens it offers changed.
pub fn sync_menu() {
    /// What the menu should offer, and one writer at a time.
    static WANTED: Mutex<Option<Vec<(DeviceId, String)>>> = Mutex::new(None);
    static WRITING: Mutex<()> = Mutex::new(());
    if !KEEPS_MENU.load(Ordering::Relaxed) {
        return;
    }
    let last = crate::mirror::last_screen();
    // Until the core is up, the phones aren't known: the menu stays as it was.
    let screens = core_host::host()
        .hub
        .read(|s| matches!(s.status, Some(CoreStatus::Ready { .. })).then(|| menu_screens(s, last)));
    let Some(screens) = screens else { return };
    {
        let mut wanted = WANTED.lock().unwrap_or_else(|e| e.into_inner());
        if wanted.as_ref() == Some(&screens) {
            return;
        }
        *wanted = Some(screens);
    }
    // It takes a moment and nothing waits for it.
    nectarlink_core::threads::spawn("jump-list", || {
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let screens = WANTED.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
        crate::platform::jumplist::register(None, &screens);
    });
}

/// How long a shortcut that had to start NectarLink waits for the phone.
const FIRST_CONNECTION: Duration = Duration::from_secs(15);

/// Runs `open`, which asks `device` for a window: at once, or when a pin or
/// shortcut only just started NectarLink, once the phone has connected or
/// [`FIRST_CONNECTION`] is over (the window then says it isn't connected).
/// `open` gets the ID the phone has now: it may have been paired again since
/// the shortcut was made ([`crate::replaced::id_now`]).
/// A second click on the same one (`task`) meanwhile adds nothing.
pub fn when_connected(device: DeviceId, task: String, open: impl FnOnce(DeviceId) + Send + 'static) {
    static WAITING: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let waits = move || {
        core_host::up_for() < FIRST_CONNECTION && {
            let now = crate::replaced::id_now(device);
            core_host::host().hub.read(|s| may_connect_yet(s, &now))
        }
    };
    if !waits() {
        open(crate::replaced::id_now(device));
        return;
    }
    {
        let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        if waiting.contains(&task) {
            return;
        }
        waiting.push(task.clone());
    }
    core_host::spawn(async move {
        while waits() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        WAITING.lock().unwrap_or_else(|e| e.into_inner()).retain(|t| *t != task);
        open(crate::replaced::id_now(device));
    });
}

/// Whether `device` isn't connected but may still be, right after the start.
fn may_connect_yet(s: &AppState, device: &DeviceId) -> bool {
    match s.core_status() {
        CoreStatus::Starting => true,
        CoreStatus::Ready { .. } => s.device(device).is_some_and(|d| !d.is_online()),
        _ => false,
    }
}

/// Whether this system gets such shortcuts.
pub fn supported() -> bool {
    cfg!(any(windows, target_os = "linux"))
}

/// A name a file can take: no path or reserved characters, not empty.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn file_stem(label: &str, pkg: &str) -> String {
    let spaced: String = label
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = joined.trim_end_matches('.').trim();
    if cleaned.is_empty() { pkg.to_owned() } else { cleaned.chars().take(80).collect() }
}

/// How Windows starts an app window, or a phone's screen, again from the
/// taskbar (#465, #1829): the command, and its icon as a resource (`path,0`)
/// when there is one. Without these, pinning it pinned NectarLink itself.
#[cfg(windows)]
pub fn relaunch(data_dir: &Path, device: DeviceId, pkg: &str) -> Option<(String, String)> {
    if !opens(pkg) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let command = format!("\"{}\" {} {}", exe.display(), crate::platform::jumplist::ARG, task(&device, pkg));
    let ico = if pkg == SCREEN {
        screen_ico(data_dir)
    } else {
        crate::mirror::hd_icon(&device, pkg)
            .and_then(|png| current_ico(data_dir, device, pkg, &png))
            .or_else(|| current_ico(data_dir, device, pkg, &crate::icons::existing(data_dir, pkg)?))
    };
    let icon = ico.map(|ico| format!("{},0", ico.display())).unwrap_or_default();
    Some((command, icon))
}

/// The phone's screen as a picture, the same for every phone.
pub fn screen_picture(data_dir: &Path) -> Option<PathBuf> {
    static WRITTEN: Mutex<bool> = Mutex::new(false);
    keep_drawing(shortcut_icons(data_dir).join("phone-screen.png"), &WRITTEN, || screen_png(256))
}

/// The same as an `.ico`, with each size the taskbar draws, sharp. In a file
/// of its own: [`current_ico`] keeps the apps', which hold one picture each.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn screen_ico(data_dir: &Path) -> Option<PathBuf> {
    static WRITTEN: Mutex<bool> = Mutex::new(false);
    keep_drawing(shortcut_icons(data_dir).join("phone-screen.ico"), &WRITTEN, || {
        let pngs: Option<Vec<_>> = [16, 20, 24, 32, 40, 48, 64, 256].into_iter().map(screen_png).collect();
        ico_from_pngs(&pngs?)
    })
}

/// Has what `draw` makes at `path`. Looked at once a run (`written`), so a newer
/// version's drawing takes the place of an older one's, and again when it's gone.
fn keep_drawing(
    path: PathBuf,
    written: &Mutex<bool>,
    draw: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<PathBuf> {
    let mut written = written.lock().unwrap_or_else(|e| e.into_inner());
    if *written && path.is_file() {
        return Some(path);
    }
    let drawing = draw()?;
    if std::fs::read(&path).ok().as_deref() != Some(&drawing) {
        std::fs::create_dir_all(path.parent()?).and_then(|()| std::fs::write(&path, &drawing)).ok()?;
    }
    *written = true;
    Some(path)
}

/// The screen's icon as a PNG, `size`×`size`.
fn screen_png(size: u32) -> Option<Vec<u8>> {
    let rgba = crate::screen_icon::render(size as usize);
    let bgra = rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| [b, g, r, a]).collect();
    crate::platform::image::encode_png(&crate::platform::image::Bitmap { width: size, height: size, bgra })
        .ok()
}

/// The shortcuts NectarLink made for `pkg` on `device` that are still there.
pub fn existing(device: DeviceId, pkg: &str) -> Vec<PathBuf> {
    if !opens(pkg) {
        return Vec::new();
    }
    imp::existing(&task(&device, pkg), pkg)
}

/// Deletes the shortcuts for `pkg` on `device` (#370: Linux app menus have no
/// way to remove an entry); how many there were.
pub fn remove(device: DeviceId, pkg: &str) -> Result<usize, String> {
    let found = existing(device, pkg);
    for path in &found {
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    if let Some(data_dir) = crate::core_host::try_data_dir()
        && let Some(path) = menu_icon(data_dir, device, pkg)
    {
        let _ = std::fs::remove_file(path);
    }
    Ok(found.len())
}

/// Whether `text` (a shortcut's arguments or command line) runs exactly
/// `task`, not one that merely starts with it.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn runs_task(text: &str, task: &str) -> bool {
    text.split_whitespace().any(|word| word.trim_matches('"') == task)
}

/// Where a shortcut called `stem` can go in `dir`: that name, else the one with
/// the phone's name too, else that one numbered. Never over a file that isn't
/// this shortcut (`own`), such as the PC's own app of the same name.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn free_path(dir: &Path, stem: &str, phone: &str, own: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let with_phone = format!("{stem} ({phone})");
    let numbered = (2..100).map(|n| format!("{with_phone} {n}"));
    [stem.to_owned(), with_phone.clone()]
        .into_iter()
        .chain(numbered)
        .map(|name| dir.join(format!("{name}.lnk")))
        .find(|path| std::fs::symlink_metadata(path).is_err() || own(path))
}

/// Adds the shortcut for `pkg` (shown as `label`) on `device`, which the user
/// knows as `phone`; where it went.
pub fn add(
    data_dir: &Path,
    device: DeviceId,
    phone: &str,
    pkg: &str,
    label: &str,
) -> Result<PathBuf, String> {
    if !opens(pkg) {
        return Err("not an app".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let sharp = crate::mirror::hd_icon(&device, pkg).filter(|png| png.is_file());
    // An app menu entry names its icon's file, and a sharper one goes with
    // the app's next revision: the entry gets a copy that stays.
    #[cfg(target_os = "linux")]
    let sharp = sharp.and_then(|png| keep_png(data_dir, device, pkg, &png));
    let icon = if pkg == SCREEN {
        screen_picture(data_dir)
    } else {
        sharp.or_else(|| crate::icons::existing(data_dir, pkg))
    };
    let phone = file_stem(phone, "phone");
    imp::add(data_dir, &exe, &task(&device, pkg), &phone, pkg, label, icon.as_deref())
}

#[cfg(windows)]
mod imp {
    use std::path::{Path, PathBuf};

    use crate::platform::shortcut::{self, Shortcut};

    pub fn add(
        data_dir: &Path,
        exe: &Path,
        task: &str,
        phone: &str,
        pkg: &str,
        label: &str,
        icon: Option<&Path>,
    ) -> Result<PathBuf, String> {
        let desktop = shortcut::desktop_dir().ok_or("no desktop folder")?;
        let own = |path: &Path| runs(path, task);
        let path = super::free_path(&desktop, &super::file_stem(label, pkg), phone, own)
            .ok_or("no free name for the shortcut")?;
        let ico = if pkg == super::SCREEN {
            super::screen_ico(data_dir)
        } else {
            super::parse_task(task)
                .zip(icon)
                .and_then(|((device, _), png)| super::current_ico(data_dir, device, pkg, png))
        };
        let link = Shortcut {
            target: exe.to_path_buf(),
            arguments: format!("{} {task}", crate::platform::jumplist::ARG),
            description: label.to_owned(),
        };
        let app_id = super::parse_screen_task(task).map(|device| super::screen_app_id(&device));
        shortcut::write_with_icon(&path, &link, ico.as_deref(), app_id.as_deref())
            .map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Desktop shortcuts that run `task`, whatever they were renamed to.
    pub fn existing(task: &str, _pkg: &str) -> Vec<PathBuf> {
        shortcut::desktop_dir().map(|desktop| existing_in(&desktop, task)).unwrap_or_default()
    }

    /// The shortcuts in `dir` that run `task`.
    pub fn existing_in(dir: &Path, task: &str) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
            .filter(|p| runs(p, task))
            .collect()
    }

    /// Whether the shortcut at `path` runs `task`.
    pub fn runs(path: &Path, task: &str) -> bool {
        shortcut::arguments(path).is_some_and(|args| super::runs_task(&args, task))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::path::{Path, PathBuf};

    pub fn add(
        _data_dir: &Path,
        exe: &Path,
        task: &str,
        phone: &str,
        pkg: &str,
        label: &str,
        icon: Option<&Path>,
    ) -> Result<PathBuf, String> {
        let apps = dirs::data_dir().ok_or("no XDG data directory")?.join("applications");
        std::fs::create_dir_all(&apps).map_err(|e| e.to_string())?;
        let (path, only) = place(&apps, task, pkg);
        // Two phones with the same app: the menu says whose is whose. A
        // screen's name has the phone's in it already.
        let label =
            &if only || pkg == super::SCREEN { label.to_owned() } else { format!("{label} ({phone})") };
        let launcher = crate::platform::autostart::launcher(exe);
        let exec = crate::platform::autostart::escape_desktop_exec_arg(&launcher.to_string_lossy());
        let program = crate::platform::autostart::try_exec(&launcher);
        let single = |s: &str| s.replace(['\n', '\r'], " ");
        let icon_line = icon.map_or_else(|| "nectarlink".to_owned(), |p| single(&p.to_string_lossy()));
        let content = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec=\"{exec}\" {} {task}\nTryExec={program}\nIcon={icon_line}\nTerminal=false\n",
            single(&super::file_stem(label, pkg)),
            crate::platform::jumplist::ARG,
        );
        std::fs::write(&path, content).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// The app menu entry for `pkg`, when it opens `task` (this phone's).
    pub fn existing(task: &str, pkg: &str) -> Vec<PathBuf> {
        let Some(apps) = dirs::data_dir().map(|d| d.join("applications")) else { return Vec::new() };
        names(&apps, task, pkg).into_iter().filter(|path| opens(path, task)).collect()
    }

    /// The names an entry can have. The first is from before they said which
    /// phone they're for, when a second phone's replaced it.
    fn names(apps: &Path, task: &str, pkg: &str) -> [PathBuf; 2] {
        let device = super::parse_screen_task(task).or_else(|| Some(super::parse_task(task)?.0));
        let phone = device.map(|device| device.to_string()).unwrap_or_default();
        let pkg = super::file_key(pkg);
        let tag: String = phone.chars().take(8).collect();
        [
            apps.join(format!("nectarlink-app-{pkg}.desktop")),
            apps.join(format!("nectarlink-app-{pkg}-{tag}.desktop")),
        ]
    }

    /// Where the entry for `task` goes, and whether no other phone has one for
    /// this app.
    pub(super) fn place(apps: &Path, task: &str, pkg: &str) -> (PathBuf, bool) {
        let [old, new] = names(apps, task, pkg);
        let path = if opens(&old, task) { old } else { new };
        let prefix = format!("nectarlink-app-{}", super::file_key(pkg));
        let others = std::fs::read_dir(apps).into_iter().flatten().flatten().any(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let same_app =
                name.strip_prefix(&prefix).is_some_and(|rest| rest == ".desktop" || rest.starts_with('-'));
            same_app && entry.path() != path
        });
        (path, !others)
    }

    fn opens(path: &Path, task: &str) -> bool {
        std::fs::read_to_string(path).is_ok_and(|text| {
            text.lines()
                .any(|line| line.strip_prefix("Exec=").is_some_and(|exec| super::runs_task(exec, task)))
        })
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use std::path::{Path, PathBuf};

    pub fn add(
        _: &Path,
        _: &Path,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&Path>,
    ) -> Result<PathBuf, String> {
        Err("not on this system".into())
    }

    pub fn existing(_: &str, _: &str) -> Vec<PathBuf> {
        Vec::new()
    }
}

fn shortcut_icons(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("shortcut-icons")
}

/// Each phone's own, as their icons for an app can differ.
fn menu_icons_dir(data_dir: &Path, device: DeviceId) -> PathBuf {
    shortcut_icons(data_dir).join(device.to_string())
}

fn menu_icon(data_dir: &Path, device: DeviceId, pkg: &str) -> Option<PathBuf> {
    nectarlink_core::is_app_key(pkg).then(|| menu_icons_dir(data_dir, device).join(format!("{pkg}.png")))
}

fn copy_icon(png: &Path, to: &Path) -> std::io::Result<()> {
    let bytes = std::fs::read(png)?;
    if std::fs::read(to).is_ok_and(|kept| kept == bytes) {
        return Ok(());
    }
    crate::app_icons::write_atomic(to, &bytes)
}

#[cfg(target_os = "linux")]
fn keep_png(data_dir: &Path, device: DeviceId, pkg: &str, png: &Path) -> Option<PathBuf> {
    let path = menu_icon(data_dir, device, pkg)?;
    copy_icon(png, &path).ok()?;
    Some(path)
}

/// App keys whose Linux menu entries hold a sharper icon copy for `device`.
pub fn menu_icon_keys(data_dir: &Path, device: DeviceId) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(menu_icons_dir(data_dir, device)) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let key = name.strip_suffix(".png")?;
            nectarlink_core::is_app_key(key).then(|| key.to_owned())
        })
        .collect()
}

/// Brings that copy up to `png`. An app without one gets none.
pub fn refresh_menu_icon(data_dir: &Path, device: DeviceId, pkg: &str, png: &Path) {
    let Some(path) = menu_icon(data_dir, device, pkg) else { return };
    if path.is_file()
        && let Err(e) = copy_icon(png, &path)
    {
        // The kind only: the path says which apps a phone has.
        tracing::warn!(kind = ?e.kind(), "can't refresh an app menu icon");
    }
}

/// Deletes every icon kept for `device`'s apps: the copies for the Linux menu, and those
/// Windows shows for a window or shortcut. Not the ones all phones share.
pub fn remove_device_menu_icons(data_dir: &Path, device: DeviceId) {
    let _ = std::fs::remove_dir_all(menu_icons_dir(data_dir, device));
    let own = ico_ending(device);
    for entry in std::fs::read_dir(shortcut_icons(data_dir)).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(|name| name.ends_with(&own)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// How the name of an `.ico` for one of `device`'s apps ends.
fn ico_ending(device: DeviceId) -> String {
    let tag: String = device.to_string().chars().take(8).collect();
    format!("-{tag}.ico")
}

/// The `.ico` a Windows shortcut and the taskbar need for `png_path`, each
/// phone's own, named like a Linux menu entry (`names`). Written
/// only when it differs, as the taskbar asks each time a window changes. File
/// times can't decide: a sharper icon may predate the `.ico`. A smaller picture
/// never replaces a bigger one, since the sharper icon isn't always loaded.
#[cfg_attr(not(windows), allow(dead_code))]
fn current_ico(data_dir: &Path, device: DeviceId, pkg: &str, png_path: &Path) -> Option<PathBuf> {
    let ico = ico_from_png(&std::fs::read(png_path).ok()?)?;
    let dir = shortcut_icons(data_dir);
    let path = dir.join(format!("{pkg}{}", ico_ending(device)));
    if let Ok(kept) = std::fs::read(&path)
        && (kept == ico || ico_side(&kept) > ico_side(&ico))
    {
        return Some(path);
    }
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, ico).ok()?;
    Some(path)
}

/// The width of a one-image ICO's picture, or `None` when it isn't a whole one.
#[cfg_attr(not(windows), allow(dead_code))]
fn ico_side(ico: &[u8]) -> Option<u32> {
    let length = u32::from_le_bytes(ico.get(14..18)?.try_into().ok()?);
    if ico.len() != 22 + usize::try_from(length).ok()? {
        return None;
    }
    Some(match ico[6] {
        0 => 256,
        side => u32::from(side),
    })
}

/// Wraps a PNG in a one-image ICO file.
#[cfg_attr(not(windows), allow(dead_code))]
fn ico_from_png(png: &[u8]) -> Option<Vec<u8>> {
    ico_from_pngs(&[png.to_vec()])
}

/// Wraps PNGs in an ICO file, an image each. A size comes from the PNG's
/// header; 256 and up is written as 0, as ICO does.
#[cfg_attr(not(windows), allow(dead_code))]
fn ico_from_pngs(pngs: &[Vec<u8>]) -> Option<Vec<u8>> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if pngs.is_empty() {
        return None;
    }
    let side = |n: u32| if n >= 256 { 0 } else { n as u8 };
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&u16::try_from(pngs.len()).ok()?.to_le_bytes());
    let mut offset = 6 + 16 * pngs.len();
    for png in pngs {
        if !png.starts_with(SIGNATURE) || png.len() < 24 {
            return None;
        }
        let width = u32::from_be_bytes(png[16..20].try_into().ok()?);
        let height = u32::from_be_bytes(png[20..24].try_into().ok()?);
        out.extend_from_slice(&[side(width), side(height), 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&u32::try_from(png.len()).ok()?.to_le_bytes());
        out.extend_from_slice(&u32::try_from(offset).ok()?.to_le_bytes());
        offset += png.len();
    }
    for png in pngs {
        out.extend_from_slice(png);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_round_trip_and_refuse_junk() {
        let device = DeviceId([7; 32]);
        let t = task(&device, "com.example.app");
        assert_eq!(parse_task(&t), Some((device, "com.example.app".to_owned())));
        let cloned = task(&device, "com.example.app.999");
        assert_eq!(parse_task(&cloned), Some((device, "com.example.app.999".to_owned())));
        assert!(runs_task(&format!("--task {cloned}"), &cloned));
        assert!(!runs_task(&format!("--task {t}"), &cloned));
        assert!(!runs_task(&format!("--task {cloned}"), &t));
        assert_eq!(parse_task("open-app:nonsense"), None);
        assert_eq!(parse_task(&format!("{TASK_PREFIX}{device}:not a package")), None);
        assert_eq!(parse_task(&format!("{TASK_PREFIX}{device}:com.example.app.0")), None);
        assert_eq!(parse_task("send-files"), None);
    }

    #[test]
    fn a_shortcut_runs_its_own_task_only() {
        let device = DeviceId([7; 32]);
        let t = task(&device, "com.example.app");
        assert!(runs_task(&format!("--task {t}"), &t));
        assert!(runs_task(&format!("\"/opt/nectarlink\" --task \"{t}\""), &t));
        assert!(!runs_task(&format!("--task {t}.pro"), &t), "another app whose name starts the same");
        assert!(
            !runs_task(&format!("--task {}", task(&DeviceId([8; 32]), "com.example.app")), &t),
            "another phone"
        );
    }

    #[test]
    fn a_shortcut_never_goes_over_one_that_isnt_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let place = |own: &str| {
            let own = at(own);
            free_path(dir.path(), "Spotify", "Pixel 9", |path| path == own).unwrap()
        };
        assert_eq!(place(""), at("Spotify.lnk"));
        std::fs::write(at("Spotify.lnk"), "the PC's own").unwrap();
        assert_eq!(place(""), at("Spotify (Pixel 9).lnk"));
        assert_eq!(place("Spotify.lnk"), at("Spotify.lnk"), "its own is written again");
        std::fs::write(at("Spotify (Pixel 9).lnk"), "another").unwrap();
        assert_eq!(place(""), at("Spotify (Pixel 9) 2.lnk"));
        assert_eq!(std::fs::read(at("Spotify.lnk")).unwrap(), b"the PC's own");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn two_phones_keep_their_own_entry_for_the_same_app() {
        let apps = tempfile::tempdir().unwrap();
        let (one, two) = (task(&DeviceId([7; 32]), "com.spotify"), task(&DeviceId([8; 32]), "com.spotify"));
        let write = |path: &Path, task: &str| std::fs::write(path, format!("Exec=\"nl\" --task {task}\n"));
        let (first, only) = imp::place(apps.path(), &one, "com.spotify");
        assert!(only);
        write(&first, &one).unwrap();
        let (second, only) = imp::place(apps.path(), &two, "com.spotify");
        assert_ne!(second, first);
        assert!(!only);
        // One from before entries said whose they are is found and kept.
        std::fs::remove_file(&first).unwrap();
        let old = apps.path().join("nectarlink-app-com.spotify.desktop");
        write(&old, &one).unwrap();
        assert_eq!(imp::place(apps.path(), &one, "com.spotify").0, old);
        assert_ne!(imp::place(apps.path(), &two, "com.spotify").0, old);
    }

    #[test]
    fn file_names_lose_what_windows_refuses() {
        assert_eq!(file_stem("Maps: Go/Now?", "com.maps"), "Maps Go Now");
        assert_eq!(file_stem("  ...  ", "com.x"), "com.x");
        assert_eq!(file_stem("Notes.", "com.notes"), "Notes");
    }

    #[test]
    fn an_ico_wraps_the_png_with_its_size() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&96u32.to_be_bytes());
        png.extend_from_slice(&300u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        let ico = ico_from_pngs(std::slice::from_ref(&png)).unwrap();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 1, 0]);
        assert_eq!(ico[6], 96);
        assert_eq!(ico[7], 0, "300 px is written as 0");
        assert_eq!(u32::from_le_bytes(ico[14..18].try_into().unwrap()) as usize, png.len());
        assert_eq!(&ico[22..], &png[..]);
        assert!(ico_from_pngs(&[b"GIF89a".to_vec()]).is_none());
        assert!(ico_from_pngs(&[]).is_none());
        // Two images: each entry says where its own starts.
        let two = ico_from_pngs(&[png.clone(), png.clone()]).unwrap();
        assert_eq!(&two[..6], &[0, 0, 1, 0, 2, 0]);
        for (entry, at) in [(6, 38), (22, 38 + png.len())] {
            assert_eq!(u32::from_le_bytes(two[entry + 12..entry + 16].try_into().unwrap()) as usize, at);
            assert_eq!(&two[at..at + png.len()], &png[..]);
        }
    }

    #[test]
    fn a_screens_task_names_its_phone_and_nothing_else_is_one() {
        let device = DeviceId([7; 32]);
        let t = task(&device, SCREEN);
        assert_eq!(t, format!("open-screen:{device}"));
        assert_eq!(parse_screen_task(&t), Some(device));
        assert_eq!(parse_task(&t), None, "not an app");
        assert_eq!(parse_screen_task(&task(&device, "com.example.app")), None);
        assert_eq!(parse_screen_task("open-screen:"), None);
        assert_eq!(parse_screen_task("open-screen:nobody"), None);
        assert_eq!(parse_screen_task(&format!("{t} --quit")), None);
        assert!(opens(SCREEN) && opens("com.example.app") && !opens("#other"));
        // Its files can't be an app's.
        assert!(!nectarlink_core::is_app_key(file_key(SCREEN)));
    }

    fn state(phones: &[(u8, &str, i64)], pcs: &[u8]) -> AppState {
        use crate::state::DeviceView;
        let device = |id: u8, name: &str, paired_at: i64, kind: &str, os: &str| {
            let info = serde_json::from_value(serde_json::json!({
                "name": name, "kind": kind, "os": os, "os_ver": "1", "app_ver": "1",
            }))
            .unwrap();
            DeviceView::from(nectarlink_core::PairedDevice {
                id: DeviceId([id; 32]),
                info,
                paired_at,
                link: nectarlink_core::LinkState::Offline { last_seen: None },
                can_wake: false,
                reconnect: true,
                removed_by_peer: false,
                bluetooth_only: false,
                bluetooth_only_there: false,
                can_be_bluetooth_only: false,
                sleeps: false,
                asleep: false,
                too_old: false,
            })
        };
        let mut s = AppState::default();
        s.devices.extend(phones.iter().map(|(id, name, at)| device(*id, name, *at, "phone", "android")));
        s.devices.extend(pcs.iter().map(|id| device(*id, "Desk", 1, "desktop", "windows")));
        s
    }

    #[test]
    fn the_taskbar_menu_has_each_phone_up_to_three_else_the_last_shown() {
        let names = |s: &AppState, last| -> Vec<String> {
            menu_screens(s, last).into_iter().map(|(_, name)| name).collect()
        };
        assert!(names(&state(&[], &[9]), None).is_empty(), "another PC isn't a phone");
        // In the order they were paired, whichever connected last.
        let three = state(&[(3, "Tab", 30), (1, "Pixel", 10), (2, "Fold", 20)], &[9]);
        assert_eq!(
            names(&three, Some(DeviceId([3; 32]))),
            ["Pixel's screen", "Fold's screen", "Tab's screen"]
        );
        let four = state(&[(3, "Tab", 30), (1, "Pixel", 10), (2, "Fold", 20), (4, "Old", 5)], &[]);
        assert_eq!(names(&four, Some(DeviceId([2; 32]))), ["Fold's screen"]);
        // None shown yet, or it was unpaired: the first, which was seen last.
        assert_eq!(names(&four, None), ["Tab's screen"]);
        assert_eq!(names(&four, Some(DeviceId([8; 32]))), ["Tab's screen"]);
    }

    #[test]
    fn a_pin_waits_for_its_phone_only_while_it_may_still_connect() {
        let phone = DeviceId([1; 32]);
        let mut s = state(&[(1, "Pixel", 10)], &[]);
        assert!(may_connect_yet(&s, &phone), "the core is only starting");
        s.status = Some(CoreStatus::Ready { device_id: DeviceId([9; 32]), name: String::new() });
        assert!(may_connect_yet(&s, &phone));
        assert!(!may_connect_yet(&s, &DeviceId([2; 32])), "not paired any more");
        s.devices[0].link = nectarlink_core::LinkState::Connecting;
        assert!(may_connect_yet(&s, &phone));
        s.devices[0].link =
            nectarlink_core::LinkState::Online { path: nectarlink_core::ConnectionPath::Lan, rtt_ms: 4 };
        assert!(!may_connect_yet(&s, &phone));
        s.status = Some(CoreStatus::Failed(String::new()));
        assert!(!may_connect_yet(&s, &phone), "it never will");
    }

    #[test]
    fn the_screens_icon_is_written_again_when_its_gone_or_old() {
        let dir = tempfile::tempdir().unwrap();
        for (make, start) in [
            (screen_picture as fn(&Path) -> Option<PathBuf>, &b"\x89PNG"[..]),
            (screen_ico, &[0, 0, 1, 0, 8, 0][..]),
        ] {
            let path = make(dir.path()).unwrap();
            let drawing = std::fs::read(&path).unwrap();
            assert!(drawing.starts_with(start));
            std::fs::remove_file(&path).unwrap();
            assert_eq!(make(dir.path()), Some(path.clone()));
            assert_eq!(std::fs::read(&path).unwrap(), drawing);
            // Another run finds an older version's.
            std::fs::write(&path, "old").unwrap();
            keep_drawing(path.clone(), &Mutex::new(false), || Some(drawing.clone())).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), drawing);
        }
    }

    #[test]
    fn the_screens_ico_and_an_apps_stay_apart() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("app.png");
        std::fs::write(&png, screen_png(48).unwrap()).unwrap();
        let app = current_ico(dir.path(), DeviceId([7; 32]), "com.example.app", &png).unwrap();
        let screen = screen_ico(dir.path()).unwrap();
        assert_ne!(app, screen);
        let (app, screen) = (std::fs::read(app).unwrap(), std::fs::read(screen).unwrap());
        assert_eq!(ico_side(&app), Some(48));
        // Several pictures: never taken for one picture of the first one's size.
        assert_eq!(u16::from_le_bytes([screen[4], screen[5]]), 8);
        assert_eq!(ico_side(&screen), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn two_phones_screens_keep_an_entry_each() {
        let apps = tempfile::tempdir().unwrap();
        let (one, two) = (task(&DeviceId([7; 32]), SCREEN), task(&DeviceId([8; 32]), SCREEN));
        let (first, _) = imp::place(apps.path(), &one, SCREEN);
        std::fs::write(&first, format!("Exec=\"nl\" --task {one}\n")).unwrap();
        let (second, _) = imp::place(apps.path(), &two, SCREEN);
        assert_ne!(first, second);
        // Uninstalling removes what starts and ends like this.
        let name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("nectarlink-app-phone-screen-") && name.ends_with(".desktop"), "{name}");
    }

    #[test]
    fn an_ico_follows_the_picture_not_the_file_times() {
        let dir = tempfile::tempdir().unwrap();
        let png = |name: &str, side: u32, body: &[u8]| {
            let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            png.extend_from_slice(&side.to_be_bytes());
            png.extend_from_slice(&side.to_be_bytes());
            png.extend_from_slice(body);
            let path = dir.path().join(name);
            std::fs::write(&path, &png).unwrap();
            (path, ico_from_png(&png).unwrap())
        };
        // The sharp one is on disk before there's an .ico at all.
        let (sharp, sharp_ico) = png("sharp.png", 96, b"sharp");
        let (small, small_ico) = png("small.png", 64, b"small");
        let (newer, newer_ico) = png("newer.png", 96, b"newer");
        let make = |png: &Path| current_ico(dir.path(), DeviceId([7; 32]), "com.example.app", png);
        let ico = make(&small).unwrap();
        assert_eq!(std::fs::read(&ico).unwrap(), small_ico);
        make(&sharp).unwrap();
        assert_eq!(std::fs::read(&ico).unwrap(), sharp_ico);
        make(&small).unwrap();
        assert_eq!(std::fs::read(&ico).unwrap(), sharp_ico, "a smaller one doesn't take its place");
        let other = current_ico(dir.path(), DeviceId([8; 32]), "com.example.app", &small).unwrap();
        assert_eq!(std::fs::read(other).unwrap(), small_ico, "another phone's icon is its own");
        assert_eq!(std::fs::read(&ico).unwrap(), sharp_ico);
        make(&newer).unwrap();
        assert_eq!(std::fs::read(&ico).unwrap(), newer_ico, "the app's new icon does");
        // One cut short is made again, also from a smaller picture.
        std::fs::write(&ico, &newer_ico[..30]).unwrap();
        make(&small).unwrap();
        assert_eq!(std::fs::read(&ico).unwrap(), small_ico);
        assert_eq!(make(&dir.path().join("gone.png")), None);
        assert_eq!(std::fs::read(&ico).unwrap(), small_ico);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_menu_entrys_icon_outlives_the_one_it_was_copied_from() {
        let dir = tempfile::tempdir().unwrap();
        let revision = dir.path().join("com.example.app-1.png");
        std::fs::write(&revision, "sharp").unwrap();
        let keep = || keep_png(dir.path(), DeviceId([7; 32]), "com.example.app", &revision);
        let kept = keep().unwrap();
        std::fs::remove_file(&revision).unwrap();
        assert_eq!(std::fs::read(kept).unwrap(), b"sharp");
        assert_eq!(keep(), None);
    }

    #[test]
    fn a_new_icon_replaces_only_a_menu_entrys_own_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (phone, other) = (DeviceId([7; 32]), DeviceId([8; 32]));
        let png = dir.path().join("new.png");
        std::fs::write(&png, "new").unwrap();
        let refresh = |device| refresh_menu_icon(dir.path(), device, "com.example.app", &png);
        let copy = menu_icon(dir.path(), phone, "com.example.app").unwrap();

        assert!(menu_icon_keys(dir.path(), phone).is_empty());
        refresh(phone);
        assert!(!shortcut_icons(dir.path()).exists(), "no entry, no copy");
        assert_eq!(menu_icon(dir.path(), phone, "../escape"), None);
        refresh_menu_icon(dir.path(), phone, "../escape", &png);

        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(&copy, "old").unwrap();
        refresh(other);
        assert_eq!(std::fs::read(&copy).unwrap(), b"old", "another phone's icon");
        assert!(menu_icon_keys(dir.path(), other).is_empty());
        assert_eq!(menu_icon_keys(dir.path(), phone), vec!["com.example.app"]);
        refresh(phone);
        assert_eq!(std::fs::read(&copy).unwrap(), b"new");

        let long_ago = std::time::SystemTime::UNIX_EPOCH;
        std::fs::File::options().write(true).open(&copy).unwrap().set_modified(long_ago).unwrap();
        refresh(phone);
        assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), long_ago, "not written again");

        remove_device_menu_icons(dir.path(), phone);
        assert!(menu_icon_keys(dir.path(), phone).is_empty());
    }

    /// Which apps a phone has goes with it.
    #[test]
    fn an_unpaired_phones_icons_go_and_no_others() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("app.png");
        std::fs::write(&png, screen_png(48).unwrap()).unwrap();
        let make = |device, pkg| current_ico(dir.path(), device, pkg, &png).unwrap();
        let (phone, other) = (DeviceId([7; 32]), DeviceId([8; 32]));
        let gone = [make(phone, "com.example.app"), make(phone, "com.example.other")];
        let stays = [
            make(other, "com.example.app"),
            screen_ico(dir.path()).unwrap(),
            screen_picture(dir.path()).unwrap(),
        ];
        // From before each phone had its own: another one's shortcut may show it.
        let untagged = shortcut_icons(dir.path()).join("com.example.app.ico");
        std::fs::write(&untagged, "old").unwrap();
        remove_device_menu_icons(dir.path(), phone);
        assert!(gone.iter().all(|path| !path.exists()));
        assert!(stays.iter().chain([&untagged]).all(|path| path.exists()));
    }

    /// Shortcuts are found by what they run, so renaming one on the desktop
    /// doesn't hide it from Remove (#370), and another app's stays.
    #[cfg(windows)]
    #[test]
    fn a_windows_shortcut_is_found_by_its_task() {
        use crate::platform::shortcut::{self, Shortcut};
        let dir = std::env::temp_dir().join(format!("nl-shortcut-find-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let device = DeviceId([7; 32]);
        let exe = std::env::current_exe().unwrap();
        let mine = task(&device, "com.example.app");
        let other = task(&device, "com.example.other");
        for (name, t) in [("Renamed by me.lnk", &mine), ("Other.lnk", &other)] {
            let link = Shortcut {
                target: exe.clone(),
                arguments: format!("{} {t}", crate::platform::jumplist::ARG),
                description: String::new(),
            };
            shortcut::write(&dir.join(name), &link).unwrap();
        }
        assert_eq!(imp::existing_in(&dir, &mine), vec![dir.join("Renamed by me.lnk")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real shortcut, in a temporary folder: it starts this app with the
    /// task, and carries the app's icon.
    #[cfg(windows)]
    #[test]
    fn a_windows_shortcut_opens_the_app_with_its_icon() {
        use crate::platform::{image, shortcut};
        let dir = tempfile::tempdir().unwrap();
        let bitmap = image::Bitmap { width: 48, height: 48, bgra: vec![0x80; 48 * 48 * 4] };
        let ico = ico_from_pngs(&[image::encode_png(&bitmap).unwrap()]).unwrap();
        let ico_path = dir.path().join("app.ico");
        std::fs::write(&ico_path, ico).unwrap();
        let exe = std::env::current_exe().unwrap();
        let device = DeviceId([7; 32]);
        let link_path = dir.path().join("Maps.lnk");
        let link = shortcut::Shortcut {
            target: exe.clone(),
            arguments: format!("{} {}", crate::platform::jumplist::ARG, task(&device, "com.maps")),
            description: "Maps".into(),
        };
        shortcut::write_with_icon(&link_path, &link, Some(&ico_path), None).unwrap();
        assert_eq!(shortcut::target(&link_path).as_deref(), Some(exe.as_path()));
        let args = shortcut::arguments(&link_path).unwrap();
        let action = args.strip_prefix("--task ").unwrap();
        assert_eq!(parse_task(action), Some((device, "com.maps".to_owned())));
        assert_eq!(shortcut::app_id(&link_path), None);
        // The phone's screen: its window's taskbar ID, so a pin of it is the window's.
        let link = shortcut::Shortcut {
            arguments: format!("{} {}", crate::platform::jumplist::ARG, task(&device, SCREEN)),
            ..link
        };
        let ico = screen_ico(dir.path()).unwrap();
        shortcut::write_with_icon(&link_path, &link, Some(&ico), Some(&screen_app_id(&device))).unwrap();
        assert_eq!(imp::existing_in(dir.path(), &task(&device, SCREEN)), std::slice::from_ref(&link_path));
        assert_eq!(shortcut::app_id(&link_path), Some(screen_app_id(&device)));
    }
}
