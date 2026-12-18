// SPDX-License-Identifier: GPL-3.0-or-later
//! The media tray icon as a StatusNotifierItem of its own.
//!
//! Qt's `QSystemTrayIcon` gives every icon an app has the same item `Id`, the
//! application's name. Some panels tell tray items apart by it, so with
//! NectarLink's own icon and the media icon beside it they took the two for
//! one: hovering either opened one menu with both icons' entries on top of
//! each other. This item has an `Id` of its own, and its own menu.
//!
//! It speaks `org.kde.StatusNotifierItem` and `com.canonical.dbusmenu` over
//! zbus, and registers with the desktop's StatusNotifierWatcher. Where there is
//! none (a desktop with only the older X11 tray), `linux/media_tray.rs` keeps
//! using the Qt icon.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use zbus::{
    blocking::Connection,
    zvariant::{ObjectPath, OwnedValue, Type, Value},
};

use crate::media_tray::{Item, Menu};

/// What tells this item from NectarLink's own icon, which Qt gives the app's name.
const ITEM_ID: &str = "nectarlink-media";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const MENU_INTERFACE: &str = "com.canonical.dbusmenu";
const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";
const WATCHERS: [&str; 2] = ["org.kde.StatusNotifierWatcher", "org.freedesktop.StatusNotifierWatcher"];
/// How often the item looks for a watcher that came back (a panel restarted),
/// and how often it looks up from that to see it's been dropped.
const WATCH_EVERY: Duration = Duration::from_millis(1500);
const WATCH_NAP: Duration = Duration::from_millis(100);

/// The menu's entries by their id in the menu.
const PREVIOUS: i32 = 1;
const PLAY_PAUSE: i32 = 2;
const NEXT: i32 = 3;
const SEPARATOR: i32 = 4;
const OPEN: i32 = 5;

/// What the item shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Content {
    /// The icon's name in the icon theme.
    pub icon_name: String,
    /// A folder with an icon theme the icon may be in, as well as the user's own.
    pub icon_theme_path: String,
    pub tooltip: String,
    pub menu: Option<Menu>,
}

/// Where a click or a menu pick goes, as the words `linux/media_tray.rs` knows.
pub type Action = Arc<dyn Fn(&'static str) + Send + Sync>;

/// A menu entry and its children, as `com.canonical.dbusmenu` has it.
#[derive(Debug, Clone, serde::Serialize, Type)]
struct Node {
    id: i32,
    props: HashMap<String, OwnedValue>,
    children: Vec<OwnedValue>,
}

fn text(s: &str) -> OwnedValue {
    OwnedValue::try_from(Value::from(s)).expect("a string is a value")
}

fn flag(b: bool) -> OwnedValue {
    OwnedValue::try_from(Value::from(b)).expect("a bool is a value")
}

/// The entry `id`'s properties: the label, whether it can be picked, a separator's type.
fn properties(content: &Content, id: i32) -> Option<HashMap<String, OwnedValue>> {
    let menu = content.menu.as_ref();
    let entry = |item: Option<&Item>| {
        let mut props = HashMap::new();
        props.insert("label".to_owned(), text(item.map_or("", |i| i.label.as_str())));
        props.insert("enabled".to_owned(), flag(item.is_some_and(|i| i.enabled)));
        props.insert("visible".to_owned(), flag(true));
        props
    };
    Some(match id {
        0 => HashMap::from([("children-display".to_owned(), text("submenu"))]),
        PREVIOUS => entry(menu.map(|m| &m.previous)),
        PLAY_PAUSE => entry(menu.map(|m| &m.play_pause)),
        NEXT => entry(menu.map(|m| &m.next)),
        OPEN => entry(menu.map(|m| &m.open)),
        SEPARATOR => HashMap::from([("type".to_owned(), text("separator"))]),
        _ => return None,
    })
}

/// The ids of the root's entries, in order.
const ENTRIES: [i32; 5] = [PREVIOUS, PLAY_PAUSE, NEXT, SEPARATOR, OPEN];

/// The layout under entry `parent`, `depth` levels deep (negative: all of them).
fn layout(content: &Content, parent: i32, depth: i32) -> Option<Node> {
    let props = properties(content, parent)?;
    let children = if parent == 0 && depth != 0 {
        ENTRIES
            .iter()
            .filter_map(|&id| {
                let node = Node { id, props: properties(content, id)?, children: Vec::new() };
                OwnedValue::try_from(node_value(&node)).ok()
            })
            .collect()
    } else {
        Vec::new()
    };
    Some(Node { id: parent, props, children })
}

/// A node as the value `dbusmenu` nests in its parent: `(ia{sv}av)`.
fn node_value(node: &Node) -> Value<'static> {
    let props: HashMap<String, Value<'static>> =
        node.props.iter().map(|(k, v)| (k.clone(), Value::from(v.try_clone().expect("no fds")))).collect();
    let children: Vec<Value<'static>> =
        node.children.iter().map(|c| Value::from(c.try_clone().expect("no fds"))).collect();
    let structure = zbus::zvariant::StructureBuilder::new()
        .append_field(Value::from(node.id))
        .append_field(Value::from(zbus::zvariant::Dict::from(props)))
        .append_field(Value::from(zbus::zvariant::Array::from(children)))
        .build()
        .expect("a menu entry is a structure");
    Value::from(structure)
}

/// What picking entry `id` does, when it can be picked.
fn action_for(content: &Content, id: i32) -> Option<&'static str> {
    let menu = content.menu.as_ref()?;
    let (name, item) = match id {
        PREVIOUS => ("PREVIOUS", &menu.previous),
        PLAY_PAUSE => ("PLAY_PAUSE", &menu.play_pause),
        NEXT => ("NEXT", &menu.next),
        OPEN => ("OPEN", &menu.open),
        _ => return None,
    };
    item.enabled.then_some(name)
}

struct Shared {
    content: Mutex<Content>,
    revision: Mutex<u32>,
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
}

struct ItemInterface(Arc<Shared>);

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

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
        "NectarLink media".into()
    }
    #[zbus(property)]
    fn status(&self) -> String {
        "Active".into()
    }
    #[zbus(property)]
    fn window_id(&self) -> u32 {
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
        Vec::new()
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

    fn scroll(&self, _delta: i32, _orientation: &str) {}
}

struct MenuInterface(Arc<Shared>);

type Properties = HashMap<String, OwnedValue>;

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl MenuInterface {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> String {
        "ltr".into()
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
        let revision = *self.0.revision.lock().unwrap_or_else(|e| e.into_inner());
        let node = layout(&self.0.content(), parent_id, recursion_depth)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no menu entry {parent_id}")))?;
        Ok((revision, node))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _property_names: Vec<String>) -> Vec<(i32, Properties)> {
        let content = self.0.content();
        let ids = if ids.is_empty() { [&[0][..], &ENTRIES[..]].concat() } else { ids };
        ids.into_iter().filter_map(|id| Some((id, properties(&content, id)?))).collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        properties(&self.0.content(), id)
            .and_then(|mut p| p.remove(&name))
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no property {name} on entry {id}")))
    }

    fn event(&self, id: i32, event_id: String, _data: Value<'_>, _timestamp: u32) {
        if event_id == "clicked"
            && let Some(action) = action_for(&self.0.content(), id)
        {
            (self.0.action)(action);
        }
    }

    fn event_group(&self, events: Vec<(i32, String, Value<'_>, u32)>) -> Vec<i32> {
        for (id, event_id, data, timestamp) in events {
            self.event(id, event_id, data, timestamp);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }
}

/// The item on the bus, until dropped.
#[derive(Debug)]
pub struct MediaItem {
    connection: Connection,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
}

/// Whether a StatusNotifierWatcher is on the session bus.
pub fn available() -> bool {
    Connection::session().is_ok_and(|c| watcher_owner(&c).is_some())
}

fn watcher_owner(connection: &Connection) -> Option<(String, String)> {
    let dbus = zbus::blocking::fdo::DBusProxy::new(connection).ok()?;
    WATCHERS.iter().find_map(|name| {
        let owner = dbus.get_name_owner(zbus::names::BusName::try_from(*name).ok()?).ok()?;
        Some(((*name).to_owned(), owner.to_string()))
    })
}

fn register(connection: &Connection, service: &str) -> bool {
    let Some((watcher, _)) = watcher_owner(connection) else { return false };
    connection
        .call_method(
            Some(watcher.as_str()),
            "/StatusNotifierWatcher",
            Some(watcher.as_str()),
            "RegisterStatusNotifierItem",
            &(service,),
        )
        .is_ok()
}

impl MediaItem {
    /// Puts the item on the bus and registers it with the watcher; `None` where
    /// there is no watcher, or the bus won't have it.
    pub fn start(content: Content, action: Action) -> Option<MediaItem> {
        let shared = Arc::new(Shared { content: Mutex::new(content), revision: Mutex::new(1), action });
        // A name for each start: the last item's connection may still be on the bus for a moment.
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let service = format!(
            "org.kde.StatusNotifierItem-{}-media{}",
            std::process::id(),
            STARTS.fetch_add(1, Ordering::Relaxed)
        );
        let connection = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(service.as_str()))
            .and_then(|b| b.serve_at(ITEM_PATH, ItemInterface(Arc::clone(&shared))))
            .and_then(|b| b.serve_at(MENU_PATH, MenuInterface(Arc::clone(&shared))))
            .and_then(|b| b.build())
            .map_err(|e| tracing::debug!(error = %e, "couldn't put the media tray item on the bus"))
            .ok()?;
        if !register(&connection, &service) {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        watch(connection.clone(), service, Arc::clone(&stop));
        Some(MediaItem { connection, shared, stop })
    }

    /// Shows `content`, telling the panel what changed.
    pub fn update(&self, content: Content) {
        let (icon, tooltip, menu) = {
            let mut now = self.shared.content();
            if *now == content {
                return;
            }
            let changed = (
                now.icon_name != content.icon_name || now.icon_theme_path != content.icon_theme_path,
                now.tooltip != content.tooltip,
                now.menu != content.menu,
            );
            *now = content;
            changed
        };
        if icon {
            self.signal(ITEM_PATH, ITEM_INTERFACE, "NewIcon", &());
        }
        if tooltip {
            self.signal(ITEM_PATH, ITEM_INTERFACE, "NewToolTip", &());
        }
        if menu {
            let revision = {
                let mut revision = self.shared.revision.lock().unwrap_or_else(|e| e.into_inner());
                *revision += 1;
                *revision
            };
            self.signal(MENU_PATH, MENU_INTERFACE, "LayoutUpdated", &(revision, 0i32));
        }
    }

    fn signal<B>(&self, path: &str, interface: &str, name: &str, body: &B)
    where
        B: serde::Serialize + Type,
    {
        if let Err(e) = self.connection.emit_signal(None::<&str>, path, interface, name, body) {
            tracing::debug!(error = %e, signal = name, "couldn't tell the panel the media tray item changed");
        }
    }
}

impl Drop for MediaItem {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Registers the item again when the watcher is replaced: a panel that restarts
/// forgets the icons it had.
fn watch(connection: Connection, service: String, stop: Arc<AtomicBool>) {
    let _ = std::thread::Builder::new().name("media-tray-watch".into()).spawn(move || {
        let mut owner = watcher_owner(&connection).map(|(_, owner)| owner);
        while !stop.load(Ordering::Acquire) {
            let mut waited = Duration::ZERO;
            while waited < WATCH_EVERY && !stop.load(Ordering::Acquire) {
                std::thread::sleep(WATCH_NAP);
                waited += WATCH_NAP;
            }
            if stop.load(Ordering::Acquire) {
                break;
            }
            let now = watcher_owner(&connection).map(|(_, owner)| owner);
            if now.is_none() {
                owner = None;
            } else if now != owner && register(&connection, &service) {
                // Only a registration that took counts: otherwise it is tried again.
                tracing::debug!("registered the media tray item with a new watcher");
                owner = now;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content() -> Content {
        Content {
            menu: Some(Menu {
                previous: Item { label: "Previous".into(), enabled: false },
                play_pause: Item { label: "Pause".into(), enabled: true },
                next: Item { label: "Next".into(), enabled: true },
                open: Item { label: "Open Now playing".into(), enabled: true },
            }),
            ..Content::default()
        }
    }

    fn label(props: &HashMap<String, OwnedValue>) -> String {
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
        let root = layout(&content(), 0, -1).unwrap();
        assert_eq!(root.id, 0);
        assert_eq!(root.children.len(), 5);
        let ids: Vec<i32> = ENTRIES.to_vec();
        assert_eq!(ids, [PREVIOUS, PLAY_PAUSE, NEXT, SEPARATOR, OPEN]);
        let labels: Vec<Option<String>> = ids
            .iter()
            .map(|&id| properties(&content(), id).filter(|p| p.contains_key("label")).map(|p| label(&p)))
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
            String::try_from(properties(&content(), SEPARATOR).unwrap()["type"].try_clone().unwrap())
                .unwrap(),
            "separator"
        );
    }

    #[test]
    fn a_leaf_or_a_shallow_ask_has_no_children() {
        assert!(layout(&content(), 0, 0).unwrap().children.is_empty());
        assert!(layout(&content(), PLAY_PAUSE, -1).unwrap().children.is_empty());
        assert!(layout(&content(), 99, -1).is_none());
    }

    #[test]
    fn disabled_entries_cant_be_picked() {
        let c = content();
        assert_eq!(action_for(&c, PREVIOUS), None);
        assert_eq!(action_for(&c, PLAY_PAUSE), Some("PLAY_PAUSE"));
        assert_eq!(action_for(&c, NEXT), Some("NEXT"));
        assert_eq!(action_for(&c, OPEN), Some("OPEN"));
        assert_eq!(action_for(&c, SEPARATOR), None);
        assert_eq!(action_for(&c, 0), None);
        assert_eq!(action_for(&Content::default(), PLAY_PAUSE), None);
    }

    #[test]
    fn enabled_follows_the_player() {
        let props = properties(&content(), PREVIOUS).unwrap();
        assert!(!bool::try_from(props["enabled"].try_clone().unwrap()).unwrap());
        let props = properties(&content(), NEXT).unwrap();
        assert!(bool::try_from(props["enabled"].try_clone().unwrap()).unwrap());
    }

    #[test]
    fn the_layout_can_be_sent_on_the_bus() {
        // The signature dbusmenu wants for a layout: (ia{sv}av).
        assert_eq!(Node::SIGNATURE.to_string(), "(ia{sv}av)");
        let root = layout(&content(), 0, -1).unwrap();
        let bytes = zbus::zvariant::to_bytes(
            zbus::zvariant::serialized::Context::new_dbus(zbus::zvariant::LE, 0),
            &root,
        );
        assert!(bytes.is_ok(), "{bytes:?}");
    }

    #[test]
    fn each_child_is_one_variant_around_its_entry() {
        // A variant inside a variant is not what a panel reads: it saw empty entries with arrows.
        let root = layout(&content(), 0, -1).unwrap();
        for child in &root.children {
            let value: Value<'_> = child.try_clone().unwrap().into();
            assert!(matches!(value, Value::Structure(_)), "{value:?}");
        }
    }
}
