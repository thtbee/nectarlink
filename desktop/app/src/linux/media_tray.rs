// SPDX-License-Identifier: GPL-3.0-or-later
//! The media tray icon on Linux (#911): a second Qt `QSystemTrayIcon` (a
//! StatusNotifierItem where the desktop has one), beside NectarLink's own
//! (`tray`). It shows what `crate::media_tray::view` works out, with the
//! Play and Pause signs as symbolic theme icons that panels which recolor
//! icons (KDE Plasma) match to their own colors, as the main icon's one-color
//! look does (#555). Clicks and menu picks come back as
//! `crate::media_tray::Event`s on a thread of their own, which tells one
//! click from two with a `tray_clicks::Dispatcher` of its own, as the main
//! icon's thread does (#914), with the media icon's choices of what each
//! click does (#1100). Qt reports clicks but not scrolling over tray icons on
//! Linux.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Instant,
};

use crate::{
    media_tray::{Event, Glyph, MenuCommand, View, glyph},
    tray_clicks::{Actions, Click, Dispatcher},
};

/// The glyphs' names in the icon theme, as the panel looks them up.
fn icon_name(g: Glyph) -> &'static str {
    match g {
        Glyph::Playing => "nectarlink-media-pause-symbolic",
        Glyph::Paused => "nectarlink-media-play-symbolic",
        Glyph::Idle => "nectarlink-media-idle-symbolic",
    }
}

/// Where a glyph goes in the user's hicolor theme under `data_dir`.
fn icon_path(data_dir: &Path, g: Glyph) -> PathBuf {
    data_dir.join("icons/hicolor/scalable/apps").join(format!("{}.svg", icon_name(g)))
}

/// Puts the glyphs in the user's hicolor theme, where the panel finds them
/// by name whatever way NectarLink was installed. Each one's path, or `None`
/// where it couldn't be written.
fn install_icons() -> Vec<(Glyph, Option<PathBuf>)> {
    let data = dirs::data_dir().filter(|p| p.is_absolute());
    [Glyph::Playing, Glyph::Paused, Glyph::Idle]
        .into_iter()
        .map(|g| {
            let Some(data) = data.as_deref() else { return (g, None) };
            let path = icon_path(data, g);
            let svg = glyph::svg(g);
            if std::fs::read_to_string(&path).is_ok_and(|now| now == svg) {
                return (g, Some(path));
            }
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, &svg));
            match written {
                Ok(()) => (g, Some(path)),
                Err(e) => {
                    tracing::debug!(error = %e, "couldn't add a media tray icon to the icon theme");
                    (g, None)
                }
            }
        })
        .collect()
}

/// A click on the icon as the Qt side queues it. Qt has no middle
/// double-click: the dispatcher takes two quick middle-clicks as one.
fn parse_click(line: &str) -> Option<Click> {
    match line.trim() {
        "CLICK" => Some(Click::Left),
        "DOUBLE_CLICK" => Some(Click::Double),
        "MIDDLE_CLICK" => Some(Click::Middle),
        _ => None,
    }
}

/// A menu pick as the Qt side queues it.
fn parse_action(line: &str) -> Option<Event> {
    match line.trim() {
        "PREVIOUS" => Some(Event::Menu(MenuCommand::Previous)),
        "PLAY_PAUSE" => Some(Event::Menu(MenuCommand::PlayPause)),
        "NEXT" => Some(Event::Menu(MenuCommand::Next)),
        "OPEN" => Some(Event::OpenNowPlaying),
        _ => None,
    }
}

/// The media tray icon. Removed when dropped.
#[derive(Debug)]
pub struct MediaTray {
    icons: Vec<(Glyph, Option<PathBuf>)>,
    /// What the icon shows now; `None` until the first `show`.
    shown: Mutex<Option<View>>,
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
    /// The icon as an item of its own, where the desktop has a tray watcher
    /// (`media_sni`); Qt's icon is for where it doesn't.
    item: Mutex<Option<super::media_sni::MediaItem>>,
}

impl MediaTray {
    /// Gets the icon ready; it shows from the first [`show`](Self::show) that
    /// makes it visible.
    pub fn create(handler: impl Fn(Event) + Send + 'static) -> std::io::Result<MediaTray> {
        let stop = Arc::new(AtomicBool::new(false));
        let icons = if cfg!(test) { Vec::new() } else { install_icons() };
        let thread = if cfg!(test) {
            None
        } else {
            let stop = Arc::clone(&stop);
            Some(std::thread::Builder::new().name("media-tray-actions".into()).spawn(move || {
                let mut clicks = Dispatcher::default();
                while !stop.load(Ordering::Acquire) {
                    // Wake for a click waiting to see if a second one follows.
                    let timeout = clicks
                        .wait(super::tray::double_click_time(), Instant::now())
                        .map_or(200, |wait| u32::try_from(wait.as_millis()).unwrap_or(200).clamp(1, 200));
                    let action = crate::bridge::native::ffi::linux_media_tray_wait_action(timeout);
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let (actions, interval, now) =
                        (Actions::media(), super::tray::double_click_time(), Instant::now());
                    let outcome = match parse_click(&action) {
                        Some(click) => clicks.click(click, actions, interval, now),
                        None => {
                            if let Some(event) = parse_action(&action) {
                                handler(event);
                            }
                            clicks.timer(actions, interval, now)
                        }
                    };
                    for action in outcome.run {
                        handler(Event::Click(action));
                    }
                }
            })?)
        };
        Ok(MediaTray {
            icons,
            shown: Mutex::new(None),
            stop,
            thread: Mutex::new(thread),
            item: Mutex::new(None),
        })
    }

    /// Shows `view`: adds, updates or removes the icon.
    pub fn show(&self, view: &View) {
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        if shown.as_ref() == Some(view) {
            return;
        }
        let was_visible = shown.as_ref().is_some_and(|v| v.visible);
        *shown = Some(view.clone());
        if cfg!(test) {
            return;
        }
        let mut item = self.item.lock().unwrap_or_else(|e| e.into_inner());
        if !view.visible {
            *item = None;
            if was_visible {
                crate::bridge::native::ffi::linux_media_tray_hide();
            }
            return;
        }
        if let Some(item) = item.as_ref() {
            item.update(self.content(view));
            return;
        }
        if super::media_sni::available() {
            let action: super::media_sni::Action =
                Arc::new(crate::bridge::native::ffi::linux_media_tray_push_action);
            if let Some(started) = super::media_sni::MediaItem::start(self.content(view), action) {
                // Its own item takes over from Qt's icon.
                crate::bridge::native::ffi::linux_media_tray_hide();
                *item = Some(started);
                return;
            }
        }
        let path = self
            .icons
            .iter()
            .find(|(g, _)| *g == view.glyph)
            .and_then(|(_, p)| p.as_ref())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let menu = &view.menu;
        crate::bridge::native::ffi::linux_media_tray_show(
            icon_name(view.glyph),
            &path,
            &view.tooltip,
            &menu.previous.label,
            menu.previous.enabled,
            &menu.play_pause.label,
            menu.play_pause.enabled,
            &menu.next.label,
            menu.next.enabled,
            &menu.open.label,
        );
    }
}

impl MediaTray {
    /// What the item shows for `view`.
    fn content(&self, view: &View) -> super::media_sni::Content {
        let installed = self.icons.iter().find(|(g, _)| *g == view.glyph).is_some_and(|(_, p)| p.is_some());
        super::media_sni::Content {
            icon_name: if installed { icon_name(view.glyph).to_owned() } else { "nectarlink".to_owned() },
            icon_theme_path: dirs::data_dir()
                .filter(|p| p.is_absolute())
                .map(|p| p.join("icons").to_string_lossy().into_owned())
                .unwrap_or_default(),
            tooltip: view.tooltip.clone(),
            menu: Some(view.menu.clone()),
        }
    }
}

impl Drop for MediaTray {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if !cfg!(test) {
            crate::bridge::native::ffi::linux_media_tray_hide();
        }
        if let Some(handle) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_click_and_menu_pick_is_understood() {
        assert_eq!(parse_click("CLICK\n"), Some(Click::Left));
        assert_eq!(parse_click("DOUBLE_CLICK"), Some(Click::Double));
        assert_eq!(parse_click("MIDDLE_CLICK"), Some(Click::Middle));
        assert_eq!(parse_click("NEXT"), None, "menu picks aren't clicks");
        assert_eq!(parse_action("CLICK"), None, "clicks go through the dispatcher");
        assert_eq!(parse_action("PREVIOUS"), Some(Event::Menu(MenuCommand::Previous)));
        assert_eq!(parse_action("PLAY_PAUSE"), Some(Event::Menu(MenuCommand::PlayPause)));
        assert_eq!(parse_action("NEXT"), Some(Event::Menu(MenuCommand::Next)));
        assert_eq!(parse_action("OPEN"), Some(Event::OpenNowPlaying));
        assert_eq!(parse_action(""), None);
        assert_eq!(parse_action("QUIT"), None, "the main icon's actions aren't this one's");
    }

    #[test]
    fn the_glyphs_go_in_the_users_icon_theme_by_name() {
        assert_eq!(
            icon_path(Path::new("/home/a/.local/share"), Glyph::Paused),
            PathBuf::from(
                "/home/a/.local/share/icons/hicolor/scalable/apps/nectarlink-media-play-symbolic.svg"
            )
        );
        let names = [Glyph::Playing, Glyph::Paused, Glyph::Idle].map(icon_name);
        assert!(names.iter().all(|n| n.ends_with("-symbolic")));
        assert_ne!(names[0], names[1]);
        assert_ne!(names[1], names[2]);
    }

    #[test]
    fn showing_the_same_view_twice_is_a_no_op() {
        let tray = MediaTray::create(|_| {}).expect("create");
        let view = crate::media_tray::view(None, true, true);
        tray.show(&view);
        tray.show(&view);
        assert_eq!(tray.shown.lock().unwrap().as_ref(), Some(&view));
        drop(tray);
    }
}
