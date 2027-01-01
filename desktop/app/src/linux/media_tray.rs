// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The media tray icon on Linux (#911): a second Qt `QSystemTrayIcon` (a
//! StatusNotifierItem where the desktop has one), beside NectarLink's own
//! (`tray`). It shows what `crate::media_tray::view` works out, with the
//! Play and Pause signs as symbolic theme icons that panels which recolor
//! icons (KDE Plasma) match to their own colors, as the main icon's one-color
//! look does (#555). Clicks and menu picks come back as
//! `crate::media_tray::Event`s on a thread of their own, which tells one
//! click from two with a `tray_clicks::Dispatcher` of its own, as the main
//! icon's thread does (#914), with the media icon's choices of what each
//! click does (#1100). The item also reports the wheel (#1854); Qt's icon,
//! where there's no tray watcher, reports only clicks.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread::JoinHandle,
    time::Instant,
};

use super::media_sni::{self, Content};
use crate::{
    i18n::tr,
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

/// Takes the icons out of the icon theme again, when uninstalling.
pub fn remove_icons() {
    let Some(data) = dirs::data_dir().filter(|p| p.is_absolute()) else { return };
    for glyph in [Glyph::Playing, Glyph::Paused, Glyph::Idle] {
        let _ = std::fs::remove_file(icon_path(&data, glyph));
    }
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

/// A menu pick as the Qt side queues it, or a notch of the wheel over the item.
fn parse_action(line: &str) -> Option<Event> {
    match line.trim() {
        "PREVIOUS" => Some(Event::Menu(MenuCommand::Previous)),
        "PLAY_PAUSE" => Some(Event::Menu(MenuCommand::PlayPause)),
        "NEXT" => Some(Event::Menu(MenuCommand::Next)),
        "OPEN" => Some(Event::OpenNowPlaying),
        "WHEEL_UP" => Some(Event::Wheel(1)),
        "WHEEL_DOWN" => Some(Event::Wheel(-1)),
        _ => None,
    }
}

/// What the Qt icon shows, for where the item can't go (`linux_media_tray_show`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct QtIcon {
    icon_name: &'static str,
    icon_path: String,
}

/// What the icon should show, as the Qt thread works it out.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    content: Content,
    qt: QtIcon,
}

/// What the icon thread is told.
#[derive(Debug)]
enum Message {
    Show(Box<Shown>),
    Hide,
    /// The tray watcher's owner now; `None` when there is none.
    Watcher(Option<String>),
}

/// The two icons the media icon can be: an item of its own where the desktop
/// has a tray watcher (`media_sni`), and Qt's for where it doesn't.
trait Icons {
    /// Puts the item on the bus and registers it; false where it couldn't.
    fn start_item(&mut self, content: &Content) -> bool;
    fn update_item(&mut self, content: &Content);
    /// Registers the item with a new watcher; false where the watcher didn't take it.
    fn register_item(&mut self) -> bool;
    fn stop_item(&mut self);
    fn show_qt(&mut self, shown: &Shown);
    fn hide_qt(&mut self);
}

/// Which icon shows, given what should and the watcher. All of it runs on the
/// icon thread, one message at a time, so the two icons never show together
/// and hiding then showing again can't leave two items.
#[derive(Debug, Default)]
struct Plan<I> {
    icons: I,
    /// What should show; `None` while the icon is hidden.
    wanted: Option<Shown>,
    /// Who has the tray watcher's name.
    watcher: Option<String>,
    /// The item is on the bus.
    item: bool,
    /// Qt's icon shows.
    qt: bool,
    /// The item couldn't start with this watcher: Qt's icon stands in until a new one comes.
    failed: bool,
    /// Failed tries to register the item with this watcher, retried every
    /// [`REGISTER_RETRY`]; 0 while it's registered.
    unregistered: u32,
}

/// How often a registration the watcher refused is tried again: a panel that
/// just took the watcher's name may not answer yet.
const REGISTER_RETRY: std::time::Duration = std::time::Duration::from_millis(1500);
/// Tries before Qt's icon stands in for the item with this watcher.
const REGISTER_TRIES: u32 = 5;

impl<I: Icons> Plan<I> {
    fn handle(&mut self, message: Message) {
        match message {
            Message::Show(shown) => self.show(*shown),
            Message::Hide => self.hide(),
            Message::Watcher(owner) => self.watcher(owner),
        }
    }

    fn show(&mut self, shown: Shown) {
        if self.wanted.as_ref() == Some(&shown) {
            return;
        }
        if self.item {
            self.icons.update_item(&shown.content);
        } else if self.watcher.is_some() && !self.failed && self.icons.start_item(&shown.content) {
            self.item = true;
            // The item takes over from Qt's icon.
            if self.qt {
                self.icons.hide_qt();
                self.qt = false;
            }
        } else {
            self.failed |= self.watcher.is_some();
            self.icons.show_qt(&shown);
            self.qt = true;
        }
        self.wanted = Some(shown);
    }

    /// Whether a registration is waiting to be tried again.
    fn retrying(&self) -> bool {
        self.item && self.unregistered > 0
    }

    fn register(&mut self) {
        if self.icons.register_item() {
            self.unregistered = 0;
            return;
        }
        self.unregistered += 1;
        if self.unregistered < REGISTER_TRIES {
            return;
        }
        // The watcher keeps refusing it: Qt's icon stands in until a new one comes.
        self.unregistered = 0;
        self.icons.stop_item();
        self.item = false;
        self.failed = true;
        if let Some(shown) = self.wanted.as_ref() {
            self.icons.show_qt(shown);
            self.qt = true;
        }
    }

    /// Tries a refused registration again.
    fn retry(&mut self) {
        if self.retrying() && self.watcher.is_some() {
            self.register();
        }
    }

    fn hide(&mut self) {
        self.wanted = None;
        self.unregistered = 0;
        if self.item {
            self.icons.stop_item();
            self.item = false;
        }
        if self.qt {
            self.icons.hide_qt();
            self.qt = false;
        }
    }

    fn watcher(&mut self, owner: Option<String>) {
        if owner == self.watcher {
            return;
        }
        self.watcher = owner;
        self.failed = false;
        self.unregistered = 0;
        // With the watcher gone (a panel restarting), the item stays on the
        // bus for the next one.
        if self.watcher.is_none() {
            return;
        }
        if self.item {
            // A panel that restarts forgets the icons it had.
            self.register();
        } else if let Some(shown) = self.wanted.take() {
            // A panel came after the icon: the item takes over from Qt's.
            self.show(shown);
        }
    }
}

/// The real icons: the item on the session bus, and Qt's through the bridge.
#[derive(Default)]
struct Live {
    bus: Option<media_sni::Bus>,
    item: Option<media_sni::MediaItem>,
}

impl Icons for Live {
    fn start_item(&mut self, content: &Content) -> bool {
        let Some(bus) = self.bus.as_ref() else { return false };
        let action: media_sni::Action = Arc::new(crate::bridge::native::ffi::linux_media_tray_push_action);
        self.item = media_sni::MediaItem::start(bus, content.clone(), action);
        self.item.is_some()
    }

    fn update_item(&mut self, content: &Content) {
        if let Some(item) = self.item.as_ref() {
            item.update(content.clone());
        }
    }

    fn register_item(&mut self) -> bool {
        let registered = self.item.as_ref().is_some_and(|item| item.register());
        if registered {
            tracing::debug!("registered the media tray item with a new watcher");
        }
        registered
    }

    fn stop_item(&mut self) {
        // Dropping it takes it off the bus.
        self.item = None;
    }

    fn show_qt(&mut self, shown: &Shown) {
        let menu = &shown.content.menu;
        crate::bridge::native::ffi::linux_media_tray_show(
            shown.qt.icon_name,
            &shown.qt.icon_path,
            &shown.content.tooltip,
            &menu.previous.label,
            menu.previous.enabled,
            &menu.play_pause.label,
            menu.play_pause.enabled,
            &menu.next.label,
            menu.next.enabled,
            &menu.open.label,
        );
    }

    fn hide_qt(&mut self) {
        crate::bridge::native::ffi::linux_media_tray_hide();
    }
}

/// The icon thread, started with the first icon and kept for the app's life:
/// one for every `MediaTray`, so one that's dropped and one made just after
/// take turns. It connects to the session bus once and follows the tray
/// watcher from there, so showing the icon never waits on the bus, nor asks
/// it again on each change. `None` where it couldn't start.
fn icon_thread() -> Option<&'static Sender<Message>> {
    static THREAD: OnceLock<Option<Sender<Message>>> = OnceLock::new();
    THREAD
        .get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            let watcher = tx.clone();
            std::thread::Builder::new()
                .name("media-tray-icon".into())
                .spawn(move || {
                    let bus = media_sni::Bus::session();
                    let mut plan = Plan { icons: Live { bus: bus.clone(), item: None }, ..Plan::default() };
                    // Who has the watcher now comes before anything else is shown,
                    // so the icon starts as the right one.
                    if let Some(bus) = bus {
                        let (first_tx, first_rx) = std::sync::mpsc::channel();
                        let first = Mutex::new(Some(first_tx));
                        let followed = bus.follow_watcher(move |owner| {
                            match first.lock().unwrap_or_else(|e| e.into_inner()).take() {
                                Some(first) => {
                                    let _ = first.send(owner);
                                }
                                None => {
                                    let _ = watcher.send(Message::Watcher(owner));
                                }
                            }
                        });
                        if followed.is_some()
                            && let Ok(owner) = first_rx.recv()
                        {
                            plan.watcher(owner);
                        }
                    }
                    loop {
                        let message = if plan.retrying() {
                            match rx.recv_timeout(REGISTER_RETRY) {
                                Ok(message) => message,
                                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                                    plan.retry();
                                    continue;
                                }
                                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                            }
                        } else {
                            match rx.recv() {
                                Ok(message) => message,
                                Err(_) => break,
                            }
                        };
                        plan.handle(message);
                    }
                })
                .map_err(|e| tracing::debug!(error = %e, "no media tray icon thread"))
                .ok()
                .map(|_| tx)
        })
        .as_ref()
}

/// The media tray icon. Removed when dropped.
#[derive(Debug)]
pub struct MediaTray {
    icons: Vec<(Glyph, Option<PathBuf>)>,
    /// What the icon shows now; `None` until the first `show`.
    shown: Mutex<Option<View>>,
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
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
                    // Anything else, stopping too, wakes it by itself.
                    let timeout = clicks
                        .wait(super::tray::double_click_time(), Instant::now())
                        .map_or(60_000, |wait| u32::try_from(wait.as_millis()).unwrap_or(200).max(1));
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
        Ok(MediaTray { icons, shown: Mutex::new(None), stop, thread: Mutex::new(thread) })
    }

    /// Shows `view`: adds, updates or removes the icon. Call on the Qt
    /// thread; the icon thread does the rest.
    pub fn show(&self, view: &View) {
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        if shown.as_ref() == Some(view) {
            return;
        }
        *shown = Some(view.clone());
        if cfg!(test) {
            return;
        }
        let message =
            if view.visible { Message::Show(Box::new(self.shown_for(view))) } else { Message::Hide };
        match icon_thread() {
            Some(thread) => {
                let _ = thread.send(message);
            }
            // Without the thread, Qt's icon does: it doesn't wait on the bus.
            None => match message {
                Message::Show(shown) => Live::default().show_qt(&shown),
                _ => crate::bridge::native::ffi::linux_media_tray_hide(),
            },
        }
    }

    /// What the icon shows for `view`, read on the Qt thread: the words in
    /// the app's language, the menu in its direction.
    fn shown_for(&self, view: &View) -> Shown {
        let path = self.icons.iter().find(|(g, _)| *g == view.glyph).and_then(|(_, p)| p.as_ref());
        let content = Content {
            // A panel that can't find the glyph by name may find the app's icon.
            icon_name: (if path.is_some() { icon_name(view.glyph) } else { "nectarlink" }).to_owned(),
            icon_theme_path: dirs::data_dir()
                .filter(|p| p.is_absolute())
                .map(|p| p.join("icons").to_string_lossy().into_owned())
                .unwrap_or_default(),
            glyph: view.glyph,
            title: tr!("MediaTray", "NectarLink media"),
            tooltip: view.tooltip.clone(),
            right_to_left: crate::bridge::native::ffi::app_layout_right_to_left(),
            menu: view.menu.clone(),
        };
        let qt = QtIcon {
            icon_name: icon_name(view.glyph),
            icon_path: path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        };
        Shown { content, qt }
    }
}

impl Drop for MediaTray {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if !cfg!(test) {
            if let Some(thread) = icon_thread() {
                let _ = thread.send(Message::Hide);
            }
            crate::bridge::native::ffi::linux_media_tray_hide();
            // Wakes the action thread, which then sees it's to stop.
            crate::bridge::native::ffi::linux_media_tray_push_action("");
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
        assert_eq!(parse_action("WHEEL_UP"), Some(Event::Wheel(1)));
        assert_eq!(parse_action("WHEEL_DOWN"), Some(Event::Wheel(-1)));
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

    /// Records what the plan asked of the icons.
    #[derive(Debug, Default)]
    struct Fake {
        calls: Vec<String>,
        /// Whether the bus takes the item.
        refuse: bool,
        /// Registrations the watcher refuses before it takes one.
        refuse_registers: u32,
    }

    impl Icons for Fake {
        fn start_item(&mut self, content: &Content) -> bool {
            self.calls.push(format!("start {}", content.tooltip));
            !self.refuse
        }
        fn update_item(&mut self, content: &Content) {
            self.calls.push(format!("update {}", content.tooltip));
        }
        fn register_item(&mut self) -> bool {
            self.calls.push("register".into());
            if self.refuse_registers > 0 {
                self.refuse_registers -= 1;
                return false;
            }
            true
        }
        fn stop_item(&mut self) {
            self.calls.push("stop".into());
        }
        fn show_qt(&mut self, shown: &Shown) {
            self.calls.push(format!("qt {}", shown.content.tooltip));
        }
        fn hide_qt(&mut self) {
            self.calls.push("hide qt".into());
        }
    }

    fn shown(tooltip: &str) -> Message {
        let view = crate::media_tray::view(None, true, true);
        Message::Show(Box::new(Shown {
            content: Content {
                icon_name: icon_name(view.glyph).into(),
                icon_theme_path: String::new(),
                glyph: view.glyph,
                title: "NectarLink media".into(),
                tooltip: tooltip.into(),
                right_to_left: false,
                menu: view.menu,
            },
            qt: QtIcon { icon_name: icon_name(view.glyph), icon_path: String::new() },
        }))
    }

    fn watcher(owner: &str) -> Message {
        Message::Watcher(Some(owner.into()))
    }

    fn run(plan: &mut Plan<Fake>, messages: impl IntoIterator<Item = Message>) -> Vec<String> {
        for message in messages {
            plan.handle(message);
        }
        std::mem::take(&mut plan.icons.calls)
    }

    #[test]
    fn with_a_watcher_the_item_shows_and_updates_without_asking_the_bus_again() {
        let mut plan = Plan::<Fake>::default();
        let calls = run(&mut plan, [watcher(":1.5"), shown("a"), shown("b"), shown("b")]);
        assert_eq!(calls, ["start a", "update b"]);
    }

    #[test]
    fn without_a_watcher_qts_icon_shows() {
        let mut plan = Plan::<Fake>::default();
        let calls = run(&mut plan, [Message::Watcher(None), shown("a"), shown("b"), Message::Hide]);
        assert_eq!(calls, ["qt a", "qt b", "hide qt"]);
    }

    #[test]
    fn a_panel_that_comes_later_takes_the_icon_from_qt() {
        let mut plan = Plan::<Fake>::default();
        let calls = run(&mut plan, [shown("a"), watcher(":1.5"), shown("b")]);
        assert_eq!(calls, ["qt a", "start a", "hide qt", "update b"]);
    }

    #[test]
    fn a_registration_the_new_watcher_refuses_is_tried_again() {
        let mut plan = Plan::<Fake>::default();
        run(&mut plan, [watcher(":1.5"), shown("a"), Message::Watcher(None)]);
        // A panel that just took the name doesn't answer yet.
        plan.icons.refuse_registers = 2;
        assert_eq!(run(&mut plan, [watcher(":1.9")]), ["register"]);
        assert!(plan.retrying());
        plan.retry();
        assert!(plan.retrying());
        plan.retry();
        assert!(!plan.retrying(), "the third try is taken");
        assert_eq!(std::mem::take(&mut plan.icons.calls), ["register", "register"]);
        // Nothing left to retry.
        plan.retry();
        assert!(plan.icons.calls.is_empty());
    }

    #[test]
    fn a_watcher_that_keeps_refusing_the_item_gets_qts_icon() {
        let mut plan = Plan::<Fake>::default();
        run(&mut plan, [watcher(":1.5"), shown("a"), Message::Watcher(None)]);
        plan.icons.refuse_registers = u32::MAX;
        run(&mut plan, [watcher(":1.9")]);
        for _ in 1..REGISTER_TRIES {
            plan.retry();
        }
        let calls = std::mem::take(&mut plan.icons.calls);
        assert_eq!(calls[calls.len() - 2..], ["stop", "qt a"]);
        assert!(!plan.retrying());
        // Updates go to Qt's icon until a new watcher comes.
        assert_eq!(run(&mut plan, [shown("b")]), ["qt b"]);
        plan.icons.refuse_registers = 0;
        assert_eq!(run(&mut plan, [watcher(":1.12"), shown("c")]), ["start b", "hide qt", "update c"]);
    }

    #[test]
    fn a_restarted_panel_gets_the_item_again() {
        let mut plan = Plan::<Fake>::default();
        let calls = run(
            &mut plan,
            [
                watcher(":1.5"),
                shown("a"),
                Message::Watcher(None),
                watcher(":1.9"),
                // The same owner told twice registers once.
                watcher(":1.9"),
            ],
        );
        assert_eq!(calls, ["start a", "register"]);
        // A watcher that changes hands without a gap between counts too.
        assert_eq!(run(&mut plan, [watcher(":1.12")]), ["register"]);
    }

    #[test]
    fn hiding_then_showing_takes_the_item_off_before_the_next() {
        let mut plan = Plan::<Fake>::default();
        let calls = run(&mut plan, [watcher(":1.5"), shown("a"), Message::Hide, shown("a"), Message::Hide]);
        assert_eq!(calls, ["start a", "stop", "start a", "stop"]);
        // Hidden, a new panel has nothing to show.
        assert!(run(&mut plan, [watcher(":1.6")]).is_empty());
    }

    #[test]
    fn an_item_the_bus_refuses_leaves_qts_icon_until_a_new_watcher() {
        let mut plan = Plan { icons: Fake { refuse: true, ..Fake::default() }, ..Plan::default() };
        let calls = run(&mut plan, [watcher(":1.5"), shown("a"), shown("b")]);
        // It isn't tried again on each change.
        assert_eq!(calls, ["start a", "qt a", "qt b"]);
        plan.icons.refuse = false;
        assert_eq!(run(&mut plan, [watcher(":1.6")]), ["start b", "hide qt"]);
    }
}
