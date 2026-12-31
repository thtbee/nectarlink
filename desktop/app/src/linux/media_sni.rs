// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The media tray icon as a StatusNotifierItem of its own.
//!
//! Qt's `QSystemTrayIcon` gives every icon an app has the same item `Id`, the
//! application's name. Some panels tell tray items apart by it, so with
//! NectarLink's own icon and the media icon beside it they took the two for
//! one: hovering either opened one menu with both icons' entries on top of
//! each other. This item has an `Id` of its own, and its own menu.
//!
//! It speaks `org.kde.StatusNotifierItem` and `com.canonical.dbusmenu` over
//! zbus, and registers with `org.kde.StatusNotifierWatcher`, the one watcher
//! Qt's own tray looks for. Where there is none (a desktop with only the older
//! X11 tray), `linux/media_tray.rs` keeps using the Qt icon. Everything here
//! talks to the bus, so `linux/media_tray.rs` calls it from a thread of its
//! own, never from Qt's.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use zbus::{ObjectPath, OwnedVariant, Type, Variant, object_server::SignalEmitter};

use super::dbus::{Connection, Waiting};
use crate::media_tray::{Glyph, Item, Menu, NOTCH, glyph, wheel_notches};

/// What tells this item from NectarLink's own icon, which Qt gives the app's name.
const ITEM_ID: &str = "nectarlink-media";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
/// The watcher Qt's tray registers with; the item serves its interface.
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
/// How long a call to the bus may take before the item gives up on it, and
/// how long connecting may. A bus that stops answering mustn't hold the item
/// up for good.
const BUS_TIMEOUT: Duration = Duration::from_secs(2);

/// The menu's entries by their id in the menu.
const PREVIOUS: i32 = 1;
const PLAY_PAUSE: i32 = 2;
const NEXT: i32 = 3;
const SEPARATOR: i32 = 4;
const OPEN: i32 = 5;

/// The sizes of the icon's pixels, for panels that can't find it by name in
/// the icon theme. Panels pick the one nearest their size, as with Qt's icon.
const PIXMAP_SIZES: [usize; 6] = [16, 22, 24, 32, 48, 64];
/// The pixels' ink. The panels that draw them rather than the theme icon
/// (GNOME's top bar with AppIndicator, Waybar's default style) are dark.
const PIXMAP_INK: [u8; 3] = [0xF2, 0xF2, 0xF2];

/// What the item shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// The icon's name in the icon theme.
    pub icon_name: String,
    /// A folder with an icon theme the icon may be in, as well as the user's own.
    pub icon_theme_path: String,
    /// The sign the icon shows, drawn into its pixels.
    pub glyph: Glyph,
    /// The item's name, in the app's language.
    pub title: String,
    pub tooltip: String,
    /// Whether the menu reads right to left, as the app does.
    pub right_to_left: bool,
    pub menu: Menu,
}

/// Where a click or a menu pick goes, as the words `linux/media_tray.rs` knows.
pub type Action = Arc<dyn Fn(&'static str) + Send + Sync>;

/// A menu entry and its children, as `com.canonical.dbusmenu` has it.
#[derive(Debug, Clone, serde::Serialize, Type)]
struct Node {
    id: i32,
    props: HashMap<String, OwnedVariant>,
    children: Vec<OwnedVariant>,
}

fn text(s: &str) -> OwnedVariant {
    OwnedVariant::try_from(Variant::from(s)).expect("a string is a value")
}

fn flag(b: bool) -> OwnedVariant {
    OwnedVariant::try_from(Variant::from(b)).expect("a bool is a value")
}

/// The entry `id`'s properties: the label, whether it can be picked, a separator's type.
fn properties(menu: &Menu, id: i32) -> Option<HashMap<String, OwnedVariant>> {
    let entry = |item: &Item| {
        HashMap::from([
            ("label".to_owned(), text(&item.label)),
            ("enabled".to_owned(), flag(item.enabled)),
            ("visible".to_owned(), flag(true)),
        ])
    };
    Some(match id {
        0 => HashMap::from([("children-display".to_owned(), text("submenu"))]),
        PREVIOUS => entry(&menu.previous),
        PLAY_PAUSE => entry(&menu.play_pause),
        NEXT => entry(&menu.next),
        OPEN => entry(&menu.open),
        SEPARATOR => HashMap::from([("type".to_owned(), text("separator"))]),
        _ => return None,
    })
}

/// The ids of the root's entries, in order.
const ENTRIES: [i32; 5] = [PREVIOUS, PLAY_PAUSE, NEXT, SEPARATOR, OPEN];

/// The layout under entry `parent`, `depth` levels deep (negative: all of them).
fn layout(menu: &Menu, parent: i32, depth: i32) -> Option<Node> {
    let props = properties(menu, parent)?;
    let children = if parent == 0 && depth != 0 {
        ENTRIES
            .iter()
            .filter_map(|&id| {
                let node = Node { id, props: properties(menu, id)?, children: Vec::new() };
                OwnedVariant::try_from(node_value(&node)).ok()
            })
            .collect()
    } else {
        Vec::new()
    };
    Some(Node { id: parent, props, children })
}

/// A node as the value `dbusmenu` nests in its parent: `(ia{sv}av)`.
fn node_value(node: &Node) -> Variant<'static> {
    let props: HashMap<String, Variant<'static>> =
        node.props.iter().map(|(k, v)| (k.clone(), Variant::from(v.try_clone().expect("no fds")))).collect();
    let children: Vec<Variant<'static>> =
        node.children.iter().map(|c| Variant::from(c.try_clone().expect("no fds"))).collect();
    let structure = zbus::Structure::builder()
        .append_field(Variant::from(node.id))
        .append_field(Variant::from(zbus::Dict::from(props)))
        .append_field(Variant::from(zbus::Array::from(children)))
        .build()
        .expect("a menu entry is a structure");
    Variant::from(structure)
}

/// What picking entry `id` does, when it can be picked.
fn action_for(menu: &Menu, id: i32) -> Option<&'static str> {
    let (name, item) = match id {
        PREVIOUS => ("PREVIOUS", &menu.previous),
        PLAY_PAUSE => ("PLAY_PAUSE", &menu.play_pause),
        NEXT => ("NEXT", &menu.next),
        OPEN => ("OPEN", &menu.open),
        _ => return None,
    };
    item.enabled.then_some(name)
}

/// The menu's `TextDirection`.
fn text_direction(right_to_left: bool) -> &'static str {
    if right_to_left { "rtl" } else { "ltr" }
}

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

/// `glyph` at each of [`PIXMAP_SIZES`], as the item's `IconPixmap` has it:
/// width, height, then ARGB32 pixels in network byte order, row by row,
/// as Qt's tray sends them.
fn pixmaps(glyph: Glyph) -> Pixmaps {
    PIXMAP_SIZES
        .iter()
        .map(|&size| {
            let side = i32::try_from(size).expect("a small icon");
            (side, side, argb(&glyph::render(glyph, size, PIXMAP_INK)))
        })
        .collect()
}

/// Straight-alpha RGBA as ARGB32 in network (big-endian) byte order.
fn argb(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| [a, r, g, b]).collect()
}

/// The most notches one report counts for.
const MAX_NOTCHES: u32 = 10;

/// Whether the panel of `desktop` (`XDG_CURRENT_DESKTOP`) is made with Qt.
fn qt_panel(desktop: &str) -> bool {
    desktop.split(':').any(|name| ["KDE", "LXQt"].iter().any(|qt| name.eq_ignore_ascii_case(qt)))
}

/// How far the wheel turned, in Qt's units: [`NOTCH`] a notch, up above zero.
/// The protocol doesn't say what `delta` counts. Panels made with Qt (Plasma,
/// LXQt) send that; the others (Waybar, GNOME's AppIndicator) send one a notch,
/// and down above zero.
fn turned(delta: i32, qt_panel: bool) -> i32 {
    if qt_panel || delta.unsigned_abs() >= 15 { delta } else { -delta * NOTCH }
}

/// Which signals tell the panel about a change from `before` to `after`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Changes {
    icon: bool,
    title: bool,
    tooltip: bool,
    direction: bool,
    menu: bool,
}

fn changes(before: &Content, after: &Content) -> Changes {
    Changes {
        icon: before.icon_name != after.icon_name
            || before.icon_theme_path != after.icon_theme_path
            || before.glyph != after.glyph,
        title: before.title != after.title,
        tooltip: before.tooltip != after.tooltip,
        direction: before.right_to_left != after.right_to_left,
        menu: before.menu != after.menu,
    }
}

struct Shared {
    content: Mutex<Content>,
    revision: Mutex<u32>,
    /// What's left of the wheel's last notch.
    wheel: Mutex<i32>,
    action: Action,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").field("content", &*self.content()).finish_non_exhaustive()
    }
}

impl Shared {
    fn content(&self) -> MutexGuard<'_, Content> {
        self.content.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn revision(&self) -> MutexGuard<'_, u32> {
        self.revision.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct ItemInterface(Arc<Shared>);

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl ItemInterface {
    #[zbus(property)]
    fn category(&self) -> String {
        "ApplicationStatus".into()
    }
    #[zbus(property)]
    fn id(&self) -> String {
        ITEM_ID.into()
    }
    #[zbus(property)]
    fn title(&self) -> String {
        self.0.content().title.clone()
    }
    #[zbus(property)]
    fn status(&self) -> String {
        "Active".into()
    }
    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> String {
        self.0.content().icon_theme_path.clone()
    }
    #[zbus(property)]
    fn icon_name(&self) -> String {
        self.0.content().icon_name.clone()
    }
    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        let glyph = self.0.content().glyph;
        pixmaps(glyph)
    }
    #[zbus(property)]
    fn overlay_icon_name(&self) -> String {
        String::new()
    }
    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Pixmaps {
        Vec::new()
    }
    #[zbus(property)]
    fn attention_icon_name(&self) -> String {
        String::new()
    }
    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Pixmaps {
        Vec::new()
    }
    #[zbus(property)]
    fn attention_movie_name(&self) -> String {
        String::new()
    }
    #[zbus(property)]
    fn tool_tip(&self) -> (String, Pixmaps, String, String) {
        // As its title, which panels show as it is; the text below it may be markup to them.
        (String::new(), Vec::new(), self.0.content().tooltip.clone(), String::new())
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn activate(&self, _x: i32, _y: i32) {
        (self.0.action)("CLICK");
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        (self.0.action)("MIDDLE_CLICK");
    }

    fn scroll(&self, delta: i32, orientation: &str) {
        if !orientation.eq_ignore_ascii_case("vertical") {
            return;
        }
        let notches = {
            let mut left = self.0.wheel.lock().unwrap_or_else(|e| e.into_inner());
            let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
            wheel_notches(&mut left, turned(delta, qt_panel(&desktop)))
        };
        let action = if notches > 0 { "WHEEL_UP" } else { "WHEEL_DOWN" };
        for _ in 0..notches.unsigned_abs().min(MAX_NOTCHES) {
            (self.0.action)(action);
        }
    }

    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    /// Part of the interface; the item has no attention icon to change.
    #[allow(dead_code)]
    #[zbus(signal)]
    async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    /// Part of the interface; the item has no overlay icon to change.
    #[allow(dead_code)]
    #[zbus(signal)]
    async fn new_overlay_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    /// Part of the interface; the item is always Active.
    #[allow(dead_code)]
    #[zbus(signal)]
    async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;
}

struct MenuInterface(Arc<Shared>);

type Properties = HashMap<String, OwnedVariant>;

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl MenuInterface {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> String {
        text_direction(self.0.content().right_to_left).into()
    }
    #[zbus(property)]
    fn status(&self) -> String {
        "normal".into()
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> zbus::fdo::Result<(u32, Node)> {
        let revision = *self.0.revision();
        let node = layout(&self.0.content().menu, parent_id, recursion_depth)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no menu entry {parent_id}")))?;
        Ok((revision, node))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _property_names: Vec<String>) -> Vec<(i32, Properties)> {
        let menu = &self.0.content().menu;
        let ids = if ids.is_empty() { [&[0][..], &ENTRIES[..]].concat() } else { ids };
        ids.into_iter().filter_map(|id| Some((id, properties(menu, id)?))).collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedVariant> {
        properties(&self.0.content().menu, id)
            .and_then(|mut p| p.remove(&name))
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no property {name} on entry {id}")))
    }

    fn event(&self, id: i32, event_id: String, _data: Variant<'_>, _timestamp: u32) {
        // Not under the content's lock: the action may take a moment.
        let action = (event_id == "clicked").then(|| action_for(&self.0.content().menu, id)).flatten();
        if let Some(action) = action {
            (self.0.action)(action);
        }
    }

    fn event_group(&self, events: Vec<(i32, String, Variant<'_>, u32)>) -> Vec<i32> {
        let mut unknown = Vec::new();
        for (id, event_id, data, timestamp) in events {
            if properties(&self.0.content().menu, id).is_none() {
                unknown.push(id);
                continue;
            }
            self.event(id, event_id, data, timestamp);
        }
        unknown
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    /// Part of the interface; the menu sends whole layouts instead.
    #[allow(dead_code)]
    #[zbus(signal)]
    async fn items_properties_updated(
        emitter: &SignalEmitter<'_>,
        updated: Vec<(i32, Properties)>,
        removed: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;

    /// Part of the interface; the app never opens the menu by itself.
    #[allow(dead_code)]
    #[zbus(signal)]
    async fn item_activation_requested(
        emitter: &SignalEmitter<'_>,
        id: i32,
        timestamp: u32,
    ) -> zbus::Result<()>;
}

/// A connection to the session bus that items go on, and that follows the
/// watcher. It stays for the app's life.
#[derive(Debug, Clone)]
pub struct Bus {
    connection: Connection,
}

impl Bus {
    /// The session bus, or `None` when it can't be reached within [`BUS_TIMEOUT`].
    pub fn session() -> Option<Bus> {
        Self::connect(zbus::connection::Builder::session)
    }

    /// Connects with what `builder` gives, giving up after [`BUS_TIMEOUT`].
    fn connect(builder: impl FnOnce() -> zbus::connection::Builder<'static> + Send + 'static) -> Option<Bus> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        // A thread of its own, so a bus that never answers costs only that thread.
        std::thread::Builder::new()
            .name("media-tray-connect".into())
            .spawn(move || {
                let connection = Connection::open(builder().method_timeout(BUS_TIMEOUT));
                if let Ok(connection) = &connection {
                    // The object server starts the first time it's used: here,
                    // so items going on and off later find it running.
                    let _ = connection.inner().object_server();
                }
                let _ = tx.send(connection);
            })
            .ok()?;
        match rx.recv_timeout(BUS_TIMEOUT) {
            Ok(Ok(connection)) => Some(Bus { connection }),
            Ok(Err(e)) => {
                tracing::debug!(error = %e, "no session bus for the media tray item");
                None
            }
            Err(_) => {
                tracing::debug!("the session bus didn't answer in time for the media tray item");
                None
            }
        }
    }

    /// Follows the watcher: tells `changed` who has it now (`None`: nobody),
    /// at once and from a thread of its own each time that changes. It starts
    /// listening before it looks, so a panel that restarts at any moment is
    /// told about. `None` when the bus won't let it listen.
    pub fn follow_watcher(&self, changed: impl Fn(Option<String>) + Send + 'static) -> Option<()> {
        let owners = zbus::block_on(async {
            let dbus = zbus::fdo::DBusProxy::new(self.connection.inner()).await?;
            dbus.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await
        })
        .map(Waiting::new)
        .map_err(|e| tracing::debug!(error = %e, "can't follow the tray watcher"))
        .ok()?;
        changed(self.watcher_owner());
        std::thread::Builder::new()
            .name("media-tray-watcher".into())
            .spawn(move || {
                for signal in owners {
                    if let Ok(args) = signal.args() {
                        let owner: &Option<_> = args.new_owner();
                        changed(owner.as_ref().map(ToString::to_string));
                    }
                }
            })
            .map_err(|e| tracing::debug!(error = %e, "can't follow the tray watcher"))
            .ok()?;
        Some(())
    }

    /// Who has the watcher's name now.
    fn watcher_owner(&self) -> Option<String> {
        super::dbus_name_owner(&self.connection, WATCHER)
    }
}

/// The item on the bus, until dropped.
#[derive(Debug)]
pub struct MediaItem {
    connection: Connection,
    service: String,
    shared: Arc<Shared>,
}

impl MediaItem {
    /// Puts the item on `bus` and registers it with the watcher; `None` where
    /// there is no watcher, or the bus won't have it.
    pub fn start(bus: &Bus, content: Content, action: Action) -> Option<MediaItem> {
        // A name for each start: a watcher may still know the last item's for a moment.
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let service = format!(
            "org.kde.StatusNotifierItem-{}-media{}",
            std::process::id(),
            STARTS.fetch_add(1, Ordering::Relaxed)
        );
        let shared = Arc::new(Shared {
            content: Mutex::new(content),
            revision: Mutex::new(1),
            wheel: Mutex::new(0),
            action,
        });
        let connection = bus.connection.clone();
        let served = zbus::block_on(async {
            let server = connection.inner().object_server();
            // `at` hands the interface back where something is served at the
            // path already: only one item at a time goes on a connection.
            if server.at(ITEM_PATH, ItemInterface(Arc::clone(&shared))).await?.is_some()
                || server.at(MENU_PATH, MenuInterface(Arc::clone(&shared))).await?.is_some()
            {
                return Err(zbus::Error::Failure("another media tray item is on the bus".into()));
            }
            connection.inner().request_name(service.as_str()).await
        });
        // From here, dropping it takes it off the bus again.
        let item = MediaItem { connection, service, shared };
        if let Err(e) = served {
            tracing::debug!(error = %e, "couldn't put the media tray item on the bus");
            return None;
        }
        item.register().then_some(item)
    }

    /// Registers the item with the watcher: at the start, and again when the
    /// watcher is replaced (a panel that restarts forgets the icons it had).
    pub fn register(&self) -> bool {
        let registered = self.connection.call_method(
            Some(WATCHER),
            WATCHER_PATH,
            Some(WATCHER),
            "RegisterStatusNotifierItem",
            &(self.service.as_str(),),
        );
        if let Err(e) = &registered {
            tracing::debug!(error = %e, "the tray watcher didn't take the media tray item");
        }
        registered.is_ok()
    }

    /// Shows `content`, telling the panel what changed.
    pub fn update(&self, content: Content) {
        let changed = {
            let mut now = self.shared.content();
            if *now == content {
                return;
            }
            let changed = changes(&now, &content);
            *now = content;
            changed
        };
        let server = self.connection.inner().object_server();
        if changed.icon || changed.title || changed.tooltip {
            match zbus::block_on(server.interface::<_, ItemInterface>(ITEM_PATH)) {
                Ok(item) => {
                    let emitter = item.signal_emitter();
                    if changed.icon {
                        report(zbus::block_on(ItemInterface::new_icon(emitter)), "NewIcon");
                    }
                    if changed.title {
                        report(zbus::block_on(ItemInterface::new_title(emitter)), "NewTitle");
                    }
                    if changed.tooltip {
                        report(zbus::block_on(ItemInterface::new_tool_tip(emitter)), "NewToolTip");
                    }
                }
                Err(e) => report(Err(e), "the item's signals"),
            }
        }
        if changed.direction || changed.menu {
            match zbus::block_on(server.interface::<_, MenuInterface>(MENU_PATH)) {
                Ok(menu) => {
                    let emitter = menu.signal_emitter();
                    if changed.direction {
                        let sent =
                            zbus::block_on(async { menu.get().await.text_direction_changed(emitter).await });
                        report(sent, "TextDirection");
                    }
                    if changed.menu {
                        let revision = {
                            let mut revision = self.shared.revision();
                            *revision = revision.wrapping_add(1);
                            *revision
                        };
                        let sent = zbus::block_on(MenuInterface::layout_updated(emitter, revision, 0));
                        report(sent, "LayoutUpdated");
                    }
                }
                Err(e) => report(Err(e), "the menu's signals"),
            }
        }
    }
}

fn report(sent: zbus::Result<()>, what: &str) {
    if let Err(e) = sent {
        tracing::debug!(error = %e, signal = what, "couldn't tell the panel the media tray item changed");
    }
}

impl Drop for MediaItem {
    /// Gives up the name at once, which tells the watcher the item is gone,
    /// so a new item can't show beside this one.
    fn drop(&mut self) {
        if let Err(e) = self.connection.release_name(self.service.as_str()) {
            tracing::debug!(error = %e, "couldn't take the media tray item's name off the bus");
        }
        let server = self.connection.inner().object_server();
        zbus::block_on(async {
            let _ = server.remove::<ItemInterface, _>(ITEM_PATH).await;
            let _ = server.remove::<MenuInterface, _>(MENU_PATH).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::dbus::Proxy;

    fn menu() -> Menu {
        Menu {
            previous: Item { label: "Previous".into(), enabled: false },
            play_pause: Item { label: "Pause".into(), enabled: true },
            next: Item { label: "Next".into(), enabled: true },
            open: Item { label: "Open Now playing".into(), enabled: true },
        }
    }

    fn content() -> Content {
        Content {
            icon_name: "nectarlink-media-pause-symbolic".into(),
            icon_theme_path: "/home/a/.local/share/icons".into(),
            glyph: Glyph::Playing,
            title: "NectarLink media".into(),
            tooltip: "Song\nArtist".into(),
            right_to_left: false,
            menu: menu(),
        }
    }

    fn label(props: &HashMap<String, OwnedVariant>) -> String {
        String::try_from(props["label"].try_clone().unwrap()).unwrap()
    }

    #[test]
    fn the_item_has_an_id_of_its_own() {
        // Qt gives NectarLink's own icon the app's name; the panel tells them apart by this.
        assert_ne!(ITEM_ID.to_lowercase(), "nectarlink");
        assert!(ITEM_ID.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }

    #[test]
    fn the_root_has_the_four_entries_and_a_separator_in_order() {
        let root = layout(&menu(), 0, -1).unwrap();
        assert_eq!(root.id, 0);
        assert_eq!(root.children.len(), 5);
        let ids: Vec<i32> = ENTRIES.to_vec();
        assert_eq!(ids, [PREVIOUS, PLAY_PAUSE, NEXT, SEPARATOR, OPEN]);
        let labels: Vec<Option<String>> = ids
            .iter()
            .map(|&id| properties(&menu(), id).filter(|p| p.contains_key("label")).map(|p| label(&p)))
            .collect();
        assert_eq!(
            labels,
            [
                Some("Previous".into()),
                Some("Pause".into()),
                Some("Next".into()),
                None,
                Some("Open Now playing".into())
            ]
        );
        assert_eq!(
            String::try_from(properties(&menu(), SEPARATOR).unwrap()["type"].try_clone().unwrap()).unwrap(),
            "separator"
        );
    }

    #[test]
    fn a_leaf_or_a_shallow_ask_has_no_children() {
        assert!(layout(&menu(), 0, 0).unwrap().children.is_empty());
        assert!(layout(&menu(), PLAY_PAUSE, -1).unwrap().children.is_empty());
        assert!(layout(&menu(), 99, -1).is_none());
    }

    #[test]
    fn disabled_entries_cant_be_picked() {
        let m = menu();
        assert_eq!(action_for(&m, PREVIOUS), None);
        assert_eq!(action_for(&m, PLAY_PAUSE), Some("PLAY_PAUSE"));
        assert_eq!(action_for(&m, NEXT), Some("NEXT"));
        assert_eq!(action_for(&m, OPEN), Some("OPEN"));
        assert_eq!(action_for(&m, SEPARATOR), None);
        assert_eq!(action_for(&m, 0), None);
    }

    #[test]
    fn up_is_up_whatever_the_panel_counts() {
        // Plasma and LXQt: 120 a notch, and less from a touchpad.
        assert_eq!(turned(120, true), 120);
        assert_eq!(turned(-8, true), -8);
        // Another panel made with Qt.
        assert_eq!(turned(-120, false), -120);
        // Waybar and GNOME's AppIndicator: -1 is one notch up.
        assert_eq!(turned(-1, false), 120);
        assert_eq!(turned(2, false), -240);
        assert!(qt_panel("KDE") && qt_panel("LXQt") && qt_panel("X-Test:kde"));
        assert!(!qt_panel("ubuntu:GNOME") && !qt_panel("Hyprland") && !qt_panel(""));
    }

    #[test]
    fn enabled_follows_the_player() {
        let props = properties(&menu(), PREVIOUS).unwrap();
        assert!(!bool::try_from(props["enabled"].try_clone().unwrap()).unwrap());
        let props = properties(&menu(), NEXT).unwrap();
        assert!(bool::try_from(props["enabled"].try_clone().unwrap()).unwrap());
    }

    #[test]
    fn the_layout_can_be_sent_on_the_bus() {
        // The signature dbusmenu wants for a layout: (ia{sv}av).
        assert_eq!(Node::SIGNATURE.to_string(), "(ia{sv}av)");
        let root = layout(&menu(), 0, -1).unwrap();
        let bytes = zbus::wire::to_bytes(zbus::wire::serialized::Context::new(zbus::wire::LE, 0), &root);
        assert!(bytes.is_ok(), "{bytes:?}");
    }

    #[test]
    fn each_child_is_one_variant_around_its_entry() {
        // A variant inside a variant is not what a panel reads: it saw empty entries with arrows.
        let root = layout(&menu(), 0, -1).unwrap();
        for child in &root.children {
            let value: Variant<'_> = child.try_clone().unwrap().into();
            assert!(matches!(value, Variant::Structure(_)), "{value:?}");
        }
    }

    #[test]
    fn the_menu_reads_the_way_the_app_does() {
        assert_eq!(text_direction(false), "ltr");
        assert_eq!(text_direction(true), "rtl");
    }

    #[test]
    fn pixels_are_argb_in_network_byte_order() {
        assert_eq!(
            argb(&[0x11, 0x22, 0x33, 0x44, 0xAA, 0xBB, 0xCC, 0xDD]),
            [0x44, 0x11, 0x22, 0x33, 0xDD, 0xAA, 0xBB, 0xCC]
        );
        assert_eq!(<Pixmaps as Type>::SIGNATURE.to_string(), "a(iiay)");
    }

    #[test]
    fn the_icon_has_pixels_at_each_size() {
        for glyph in [Glyph::Playing, Glyph::Paused, Glyph::Idle] {
            let pixmaps = pixmaps(glyph);
            assert_eq!(pixmaps.len(), PIXMAP_SIZES.len());
            for ((w, h, pixels), size) in pixmaps.iter().zip(PIXMAP_SIZES) {
                assert_eq!((*w as usize, *h as usize), (size, size));
                assert_eq!(pixels.len(), size * size * 4);
                // Some of it is drawn, in the ink, and some of it is clear.
                assert!(
                    pixels.as_chunks::<4>().0.iter().any(|&[a, r, g, b]| a > 0 && [r, g, b] == PIXMAP_INK)
                );
                assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[0] == 0));
            }
        }
        assert_ne!(pixmaps(Glyph::Playing), pixmaps(Glyph::Paused));
    }

    #[test]
    fn each_change_sends_its_own_signal() {
        let before = content();
        assert_eq!(changes(&before, &before), Changes::default());
        let after =
            Content { glyph: Glyph::Paused, icon_name: "nectarlink-media-play-symbolic".into(), ..content() };
        assert_eq!(changes(&before, &after), Changes { icon: true, ..Changes::default() });
        let after = Content { tooltip: "Other song".into(), ..content() };
        assert_eq!(changes(&before, &after), Changes { tooltip: true, ..Changes::default() });
        let after = Content { title: "وسائط NectarLink".into(), right_to_left: true, ..content() };
        assert_eq!(changes(&before, &after), Changes { title: true, direction: true, ..Changes::default() });
        let mut after = content();
        after.menu.previous.enabled = true;
        assert_eq!(changes(&before, &after), Changes { menu: true, ..Changes::default() });
    }

    /// A private bus from `dbus-daemon`, stopped when dropped.
    struct TestBus {
        daemon: std::process::Child,
        address: String,
    }

    impl TestBus {
        fn start() -> Option<Self> {
            use std::io::BufRead;
            let mut daemon = std::process::Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address"])
                .stdout(std::process::Stdio::piped())
                .spawn()
                .ok()?;
            let mut address = String::new();
            std::io::BufReader::new(daemon.stdout.take()?).read_line(&mut address).ok()?;
            Some(Self { daemon, address: address.trim().to_owned() })
        }

        fn builder(&self) -> zbus::connection::Builder<'static> {
            zbus::connection::Builder::address(self.address.as_str())
        }

        fn bus(&self) -> Bus {
            let address = self.address.clone();
            Bus::connect(move || zbus::connection::Builder::address(address.as_str())).unwrap()
        }
    }

    impl Drop for TestBus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }

    /// Stands in for a panel's watcher: records the items registered with it.
    #[derive(Clone, Default)]
    struct FakeWatcher {
        registered: Arc<Mutex<Vec<String>>>,
    }

    #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
    impl FakeWatcher {
        fn register_status_notifier_item(&self, service: &str) {
            self.registered.lock().unwrap().push(service.to_owned());
        }
    }

    impl FakeWatcher {
        fn serve(&self, bus: &TestBus) -> Connection {
            Connection::open(bus.builder().name(WATCHER).serve_at(WATCHER_PATH, self.clone())).unwrap()
        }

        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.registered.lock().unwrap())
        }
    }

    fn eventually(what: &str, mut done: impl FnMut() -> bool) {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(std::time::Instant::now() < until, "timed out waiting: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn has_owner(bus: &Bus, name: &str) -> bool {
        crate::platform::dbus_name_has_owner(&bus.connection, name)
    }

    #[test]
    fn the_item_registers_follows_a_new_watcher_and_leaves_at_once() {
        let Some(test_bus) = TestBus::start() else {
            eprintln!("skipped: dbus-daemon isn't installed");
            return;
        };
        let bus = test_bus.bus();
        let owners = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&owners);
        bus.follow_watcher(move |owner| seen.lock().unwrap().push(owner)).unwrap();
        // No panel yet: nobody has the watcher, and the item can't register.
        assert_eq!(*owners.lock().unwrap(), [None]);
        let action: Action = Arc::new(|_| {});
        assert!(MediaItem::start(&bus, content(), Arc::clone(&action)).is_none());

        let watcher = FakeWatcher::default();
        let panel = watcher.serve(&test_bus);
        eventually("the watcher to be seen", || owners.lock().unwrap().last().is_some_and(Option::is_some));
        let item = MediaItem::start(&bus, content(), Arc::clone(&action)).unwrap();
        let registered = watcher.take();
        assert_eq!(registered, std::slice::from_ref(&item.service));
        assert!(has_owner(&bus, &item.service));

        // The panel restarts: its watcher goes, and a new one comes.
        drop(panel);
        eventually("the watcher to go", || owners.lock().unwrap().last().is_some_and(Option::is_none));
        let _panel = watcher.serve(&test_bus);
        eventually("the new watcher to be seen", || {
            owners.lock().unwrap().last().is_some_and(Option::is_some)
        });
        assert!(item.register());
        assert_eq!(watcher.take(), std::slice::from_ref(&item.service));

        // Dropping it gives up the name before it returns.
        let service = item.service.clone();
        drop(item);
        assert!(!has_owner(&bus, &service));
        // A new one gets a name of its own.
        let again = MediaItem::start(&bus, content(), action).unwrap();
        assert_ne!(again.service, service);
    }

    #[test]
    fn the_item_serves_its_properties_and_menu() {
        let Some(test_bus) = TestBus::start() else {
            eprintln!("skipped: dbus-daemon isn't installed");
            return;
        };
        let bus = test_bus.bus();
        let watcher = FakeWatcher::default();
        let _panel = watcher.serve(&test_bus);
        let picked = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&picked);
        let action: Action = Arc::new(move |a| record.lock().unwrap().push(a));
        let item = MediaItem::start(&bus, content(), action).unwrap();

        let host = Connection::open(test_bus.builder()).unwrap();
        let property = |path: &str, iface: &str, name: &str| -> OwnedVariant {
            let reply = host.call_method(
                Some(item.service.as_str()),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(iface, name),
            );
            reply.unwrap().body().deserialize().unwrap()
        };
        let item_iface = "org.kde.StatusNotifierItem";
        assert_eq!(String::try_from(property(ITEM_PATH, item_iface, "Id")).unwrap(), ITEM_ID);
        assert_eq!(String::try_from(property(ITEM_PATH, item_iface, "Title")).unwrap(), "NectarLink media");
        assert_eq!(i32::try_from(property(ITEM_PATH, item_iface, "WindowId")).unwrap(), 0);
        match Variant::from(property(ITEM_PATH, item_iface, "IconPixmap")) {
            Variant::Array(sizes) => assert_eq!(sizes.len(), PIXMAP_SIZES.len()),
            other => panic!("IconPixmap is {other:?}"),
        }
        assert_eq!(
            String::try_from(property(MENU_PATH, "com.canonical.dbusmenu", "TextDirection")).unwrap(),
            "ltr"
        );

        // The signals are in the introspection.
        let xml: String = Proxy::new(&host, &item.service, ITEM_PATH, "org.freedesktop.DBus.Introspectable")
            .and_then(|item| item.call("Introspect", &()))
            .unwrap();
        for signal in ["NewTitle", "NewIcon", "NewAttentionIcon", "NewOverlayIcon", "NewToolTip", "NewStatus"]
        {
            assert!(xml.contains(&format!("<signal name=\"{signal}\"")), "{signal} in {xml}");
        }

        // A pick in the menu comes back as its action; a disabled one doesn't.
        for id in [PREVIOUS, PLAY_PAUSE] {
            host.call_method(
                Some(item.service.as_str()),
                MENU_PATH,
                Some("com.canonical.dbusmenu"),
                "Event",
                &(id, "clicked", Variant::from(0i32), 0u32),
            )
            .unwrap();
        }
        assert_eq!(*picked.lock().unwrap(), ["PLAY_PAUSE"]);

        item.update(Content { right_to_left: true, ..content() });
        assert_eq!(
            String::try_from(property(MENU_PATH, "com.canonical.dbusmenu", "TextDirection")).unwrap(),
            "rtl"
        );
    }
}
