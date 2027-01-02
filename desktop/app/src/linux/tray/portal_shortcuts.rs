// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Global shortcuts on Wayland, through the desktop's own shortcut service
//! (`org.freedesktop.portal.GlobalShortcuts`). The app names its shortcuts and
//! suggests a key for each once; from then on the desktop keeps the keys, and
//! they are changed there. Settings shows the keys the desktop really uses.

use std::{collections::HashMap, future::poll_fn, pin::Pin, task::Poll};

use tokio::sync::Notify;
use zbus::{
    Connection, DynamicType, MatchRule, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant,
    export::futures_core::Stream, message::Type,
};

use super::{
    hotkeys::{hotkey_specs, hotkey_to_portal_trigger, parse_portal_shortcut_id, portal_shortcut_ids},
    *,
};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
/// The app's desktop file, without its ending: what the portal knows apps by.
const APP_ID: &str = "nectarlink";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const BUS: &str = "org.freedesktop.DBus";
/// How long the portal has to answer something it doesn't ask the user about.
const ANSWER: Duration = Duration::from_secs(20);
/// The first version with `ConfigureShortcuts`.
const CONFIGURE_SINCE: u32 = 2;
/// Before a session the portal closed is opened again.
const REOPEN_AFTER: Duration = Duration::from_secs(5);

type Options<'a> = HashMap<&'static str, Variant<'a>>;
type Response = HashMap<String, OwnedVariant>;

/// The shortcuts as the desktop has them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Keys {
    /// Shortcut ID and its key, in the desktop's own words; empty for none.
    pub keys: Vec<(String, String)>,
    /// The portal can open the desktop's page to change them.
    pub can_configure: bool,
}

static KEYS: Mutex<Option<Keys>> = Mutex::new(None);
static WAKE: Notify = Notify::const_new();
static CONFIGURE: AtomicBool = AtomicBool::new(false);

/// The hotkeys changed, or the tray is going: looked at at once.
pub(super) fn wake() {
    WAKE.notify_one();
}

/// The desktop's keys for Settings: `{"keys":{"shelf":"Ctrl+Alt+S",...},
/// "canChange":true}`, or empty where the app sets its shortcuts itself.
pub fn desktop_shortcuts_json() -> String {
    let keys = KEYS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    keys.map_or_else(String::new, |k| {
        serde_json::json!({
            "keys": k.keys.into_iter().collect::<HashMap<_, _>>(),
            "canChange": k.can_configure || settings_page().is_some(),
        })
        .to_string()
    })
}

/// Opens the desktop's own page for these shortcuts.
pub fn change_desktop_shortcuts() {
    let can_configure =
        KEYS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|k| k.can_configure);
    if can_configure {
        CONFIGURE.store(true, Ordering::Release);
        wake();
    } else if let Some((program, args)) = settings_page()
        && let Err(error) = crate::platform::shell::spawn_detached(program, args)
    {
        tracing::warn!(%error, "couldn't open the desktop's shortcut settings");
    }
}

/// The desktop's settings page for shortcuts, for portals that can't open it.
fn settings_page() -> Option<(&'static str, &'static [&'static str])> {
    let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
    if desktop.contains("kde") {
        Some(("systemsettings", &["kcm_keys"]))
    } else if desktop.contains("gnome") {
        Some(("gnome-control-center", &["keyboard"]))
    } else {
        None
    }
}

fn show(keys: Option<Keys>) {
    let mut shown = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    if *shown == keys {
        return;
    }
    *shown = keys;
    drop(shown);
    if let Some(host) = crate::core_host::try_host() {
        host.hub.changed(crate::state::Changes::PREFS);
    }
}

/// What a run needs from the app; tests bring their own.
pub(super) struct App<'a> {
    pub stop: &'a AtomicBool,
    pub wake: &'a Notify,
    pub configure: &'a AtomicBool,
    pub specs: &'a dyn Fn() -> HotkeySpecs,
    pub emit: &'a dyn Fn(TrayEvent),
    pub show: &'a dyn Fn(Option<Keys>),
}

/// Runs until `stop`. False when this desktop has no such service, so the
/// caller can do without it.
pub(super) fn run(stop: &AtomicBool, emit: &dyn Fn(TrayEvent)) -> bool {
    let app = App { stop, wake: &WAKE, configure: &CONFIGURE, specs: &hotkey_specs, emit, show: &show };
    zbus::block_on(async {
        let connect = async { zbus::connection::Builder::session().method_timeout(ANSWER).build().await };
        match connect.await {
            Ok(conn) => serve(&conn, &app).await,
            Err(error) => {
                tracing::debug!(%error, "no session bus for global shortcuts");
                false
            }
        }
    })
}

/// How a session ended.
enum End {
    Stopped,
    /// Another set of shortcuts is wanted, or the portal started anew.
    Again,
    /// The portal closed the session.
    Closed,
    /// There's no portal, or it doesn't do shortcuts.
    Unavailable,
    BusGone,
}

pub(super) async fn serve(conn: &Connection, app: &App<'_>) -> bool {
    let Some(mut portal) = Portal::listen(conn).await else { return false };
    let mut worked = false;
    let done = loop {
        match portal.session(app).await {
            End::Stopped => break true,
            End::BusGone => break worked,
            End::Unavailable if !worked => break false,
            End::Unavailable => {
                // It went away while the app runs: its return is a signal.
                (app.show)(None);
                tokio::select! {
                    () = app.wake.notified() => {}
                    message = portal.next() => if message.is_none() { break true },
                }
                if app.stop.load(Ordering::Acquire) {
                    break true;
                }
            }
            End::Closed => {
                worked = true;
                tokio::select! {
                    () = app.wake.notified() => {}
                    () = tokio::time::sleep(REOPEN_AFTER) => {}
                }
            }
            End::Again => worked = true,
        }
    };
    (app.show)(None);
    done
}

struct Portal<'a> {
    conn: &'a Connection,
    signals: MessageStream,
    /// Tells when the portal's name changes hands.
    owners: MessageStream,
    /// The portal's unique name: the only sender whose signals count.
    owner: String,
    tokens: u32,
}

impl<'a> Portal<'a> {
    async fn listen(conn: &'a Connection) -> Option<Self> {
        // Before any call, so no answer is missed.
        let from_portal = MatchRule::builder().msg_type(Type::Signal).sender(PORTAL).build().ok()?;
        let owners = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BUS)
            .interface(BUS)
            .member("NameOwnerChanged")
            .add_arg(PORTAL)
            .build()
            .ok()?;
        Some(Self {
            conn,
            signals: MessageStream::for_match_rule(from_portal, conn, None).await.ok()?,
            owners: MessageStream::for_match_rule(owners, conn, None).await.ok()?,
            owner: String::new(),
            tokens: 0,
        })
    }

    /// The next signal, from the portal or about its name; `None` when the bus
    /// is gone.
    async fn next(&mut self) -> Option<Message> {
        poll_fn(|cx| {
            if let Poll::Ready(message) = Pin::new(&mut self.owners).poll_next(cx) {
                return Poll::Ready(message);
            }
            Pin::new(&mut self.signals).poll_next(cx)
        })
        .await?
        .ok()
    }

    async fn call<B>(&self, interface: &str, method: &str, body: &B) -> zbus::Result<Message>
    where
        B: serde::Serialize + DynamicType,
    {
        self.conn.call_method(Some(PORTAL), DESKTOP, Some(interface), method, body).await
    }

    fn token(&mut self) -> String {
        self.tokens += 1;
        format!("nectarlink_gs_{}_{}", std::process::id(), self.tokens)
    }

    /// Whether `message` is one of the portal's own signals.
    fn sent(&self, message: &Message) -> bool {
        message.header().sender().is_some_and(|s| s.as_str() == self.owner)
    }

    /// The answer to the request at `path`, given within [`ANSWER`].
    async fn answer(&mut self, path: &OwnedObjectPath) -> Option<Response> {
        let wait = async {
            loop {
                let message = self.next().await?;
                if self.sent(&message)
                    && let Some(answer) = response_to(&message, path)
                {
                    return answer;
                }
            }
        };
        tokio::time::timeout(ANSWER, wait).await.ok().flatten()
    }

    async fn session(&mut self, app: &App<'_>) -> End {
        let owner = self
            .conn
            .call_method(Some(BUS), "/org/freedesktop/DBus", Some(BUS), "GetNameOwner", &(PORTAL,))
            .await
            .ok()
            .and_then(|reply| reply.body().deserialize::<String>().ok());
        let Some(owner) = owner else { return End::Unavailable };
        self.owner = owner;
        self.introduce().await;
        let Some(session) = self.open().await else { return End::Unavailable };

        let mut keys = Keys { keys: self.list(&session).await, can_configure: self.can_configure().await };
        // Bound once a session: the portal takes no second set, and KDE opens a
        // dialog for shortcuts it doesn't know.
        let specs = (app.specs)();
        let mut bound = portal_shortcut_ids(&specs);
        let mut binding = None;
        if bound.iter().any(|id| !keys.keys.iter().any(|(known, _)| known == id)) {
            match self.bind(&session, &specs).await {
                Ok(request) => binding = Some(request),
                Err(error) => tracing::warn!(%error, "the desktop didn't take the global shortcuts"),
            }
        } else {
            bound.clear();
            bound.extend(keys.keys.iter().map(|(known, _)| known.clone()));
        }
        (app.show)(Some(keys.clone()));

        loop {
            let message = tokio::select! {
                () = app.wake.notified() => {
                    if app.stop.load(Ordering::Acquire) {
                        self.close(&session).await;
                        return End::Stopped;
                    }
                    if app.configure.swap(false, Ordering::AcqRel) {
                        let body = (&session, "", Options::new());
                        if let Err(error) = self.call(SHORTCUTS, "ConfigureShortcuts", &body).await {
                            tracing::warn!(%error, "couldn't open the desktop's shortcut settings");
                        }
                    }
                    // A shortcut set for the first time needs a new session.
                    // Another key for one that's there doesn't: the desktop's counts.
                    if portal_shortcut_ids(&(app.specs)()).iter().any(|id| !bound.contains(id)) {
                        self.close(&session).await;
                        return End::Again;
                    }
                    continue;
                }
                message = self.next() => message,
            };
            let Some(message) = message else { return End::BusGone };
            let header = message.header();
            let interface = header.interface().map(|i| i.as_str());
            if interface == Some(BUS) {
                return End::Again;
            }
            if !self.sent(&message) {
                continue;
            }
            if let Some(request) = &binding
                && let Some(answer) = response_to(&message, request)
            {
                binding = None;
                if let Some(list) = answer.and_then(shortcuts_in) {
                    keys.keys = list;
                    (app.show)(Some(keys.clone()));
                }
                continue;
            }
            match (interface, header.member().map(|m| m.as_str())) {
                (Some(SHORTCUTS), Some("Activated")) => {
                    // A shortcut removed in the app does nothing, whatever the desktop keeps.
                    if let Ok((_, id, _, _)) =
                        message.body().deserialize::<(OwnedObjectPath, String, u64, Response)>()
                        && portal_shortcut_ids(&(app.specs)()).contains(&id)
                        && let Some(event) = parse_portal_shortcut_id(&id)
                    {
                        (app.emit)(event);
                    }
                }
                (Some(SHORTCUTS), Some("ShortcutsChanged")) => {
                    if let Ok((at, list)) =
                        message.body().deserialize::<(OwnedObjectPath, Vec<(String, Response)>)>()
                        && at == session
                    {
                        keys.keys = list.into_iter().map(described).collect();
                        (app.show)(Some(keys.clone()));
                    }
                }
                (Some(SESSION), Some("Closed")) if header.path().is_some_and(|p| *p == *session) => {
                    return End::Closed;
                }
                _ => {}
            }
        }
    }

    /// Says which app this connection is from. A portal takes no shortcuts from one it can't
    /// name, as when NectarLink runs as a service, and Qt's word for its own connection doesn't
    /// count for this one (#1959). It has to come before any other call to this portal. One
    /// without the registry, or that knows this connection already, says no, and nothing is lost.
    async fn introduce(&self) {
        if let Err(error) = self.call(REGISTRY, "Register", &(APP_ID, Options::new())).await {
            tracing::debug!(%error, "the portal took no app ID");
        }
    }

    async fn open(&mut self) -> Option<OwnedObjectPath> {
        let token = self.token();
        let options = Options::from([
            ("handle_token", Variant::from(token.as_str())),
            ("session_handle_token", Variant::from(token.as_str())),
        ]);
        let reply = match self.call(SHORTCUTS, "CreateSession", &(options,)).await {
            Ok(reply) => reply,
            Err(error) => {
                tracing::info!(%error, "the desktop keeps no global shortcuts for NectarLink");
                return None;
            }
        };
        let request = reply.body().deserialize::<OwnedObjectPath>().ok()?;
        let answer = self.answer(&request).await?;
        // A string by the documentation; some portals send a path.
        let handle = answer.get("session_handle")?;
        let handle = <&str>::try_from(handle)
            .map(str::to_owned)
            .ok()
            .or_else(|| <zbus::ObjectPath<'_>>::try_from(&**handle).ok().map(|p| p.as_str().to_owned()))?;
        OwnedObjectPath::try_from(handle).ok()
    }

    /// The shortcuts the desktop has kept from before.
    async fn list(&mut self, session: &OwnedObjectPath) -> Vec<(String, String)> {
        let token = self.token();
        let options = Options::from([("handle_token", Variant::from(token.as_str()))]);
        let Ok(reply) = self.call(SHORTCUTS, "ListShortcuts", &(session, options)).await else {
            return Vec::new();
        };
        let Ok(request) = reply.body().deserialize::<OwnedObjectPath>() else { return Vec::new() };
        self.answer(&request).await.and_then(shortcuts_in).unwrap_or_default()
    }

    /// Asks for the shortcuts of `specs`, with their keys as a suggestion. The
    /// desktop may ask the user first, so the answer comes whenever it does.
    async fn bind(
        &mut self,
        session: &OwnedObjectPath,
        specs: &HotkeySpecs,
    ) -> zbus::Result<OwnedObjectPath> {
        let (photo, scan, palette, shelf, lock_phone, adb) = specs;
        // The desktop lists these in its shortcut settings, in the app's language.
        let shortcuts = [
            ("take-photo", crate::i18n::tr!("Shortcuts", "Take photo with phone"), photo),
            ("scan-document", crate::i18n::tr!("Shortcuts", "Scan document with phone"), scan),
            ("command-palette", crate::i18n::tr!("Shortcuts", "Open Command Palette"), palette),
            ("shelf", crate::i18n::tr!("Shortcuts", "Open File Shelf"), shelf),
            ("lock-phone", crate::i18n::tr!("Shortcuts", "Lock phone"), lock_phone),
        ];
        let of_adb =
            adb.iter().map(|a| (crate::adb_commands::id_of(a.number), format!("adb: {}", a.name), &a.keys));
        let shortcuts: Vec<(String, Options<'_>)> = shortcuts
            .into_iter()
            .map(|(id, description, spec)| (id.to_owned(), description, spec))
            .chain(of_adb)
            .filter_map(|(id, description, spec)| {
                let trigger = hotkey_to_portal_trigger(spec)?;
                let about = [
                    ("description", Variant::from(description)),
                    ("preferred_trigger", Variant::from(trigger)),
                ];
                Some((id, Options::from(about)))
            })
            .collect();
        let token = self.token();
        let options = Options::from([("handle_token", Variant::from(token.as_str()))]);
        let reply = self.call(SHORTCUTS, "BindShortcuts", &(session, shortcuts, "", options)).await?;
        reply.body().deserialize()
    }

    async fn can_configure(&self) -> bool {
        let version = self.call("org.freedesktop.DBus.Properties", "Get", &(SHORTCUTS, "version")).await;
        version
            .ok()
            .and_then(|reply| reply.body().deserialize::<OwnedVariant>().ok())
            .and_then(|version| u32::try_from(version).ok())
            .is_some_and(|version| version >= CONFIGURE_SINCE)
    }

    async fn close(&self, session: &OwnedObjectPath) {
        let _ = self.conn.call_method(Some(PORTAL), session, Some(SESSION), "Close", &()).await;
    }
}

/// `message`'s answer when it is the one to the request at `path`: what the
/// portal gave, or `None` inside when it or the user said no.
fn response_to(message: &Message, path: &OwnedObjectPath) -> Option<Option<Response>> {
    let header = message.header();
    if header.interface().map(|i| i.as_str()) != Some(REQUEST)
        || header.member().map(|m| m.as_str()) != Some("Response")
        || header.path().is_none_or(|p| *p != **path)
    {
        return None;
    }
    let answer = message.body().deserialize::<(u32, Response)>().ok();
    Some(answer.and_then(|(code, results)| (code == 0).then_some(results)))
}

/// The `shortcuts` (`a(sa{sv})`) in an answer.
fn shortcuts_in(mut answer: Response) -> Option<Vec<(String, String)>> {
    let list: Vec<(String, Response)> = answer.remove("shortcuts")?.try_into().ok()?;
    Some(list.into_iter().map(described).collect())
}

/// A shortcut's ID and its key as the desktop writes it.
fn described((id, about): (String, Response)) -> (String, String) {
    let key = about.get("trigger_description").and_then(|v| <&str>::try_from(v).ok()).unwrap_or_default();
    (id, key.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::test_bus::TestBus;

    /// A portal that keeps an app's keys, as KDE's does: a shortcut it knows
    /// stays on its key whatever is suggested later.
    #[derive(Clone, Default)]
    struct FakePortal {
        calls: Arc<Mutex<Vec<String>>>,
        kept: Arc<Mutex<Vec<(String, String)>>>,
        /// The app the caller said it is.
        app: Arc<Mutex<String>>,
    }

    struct FakeRegistry(Arc<Mutex<String>>);

    #[zbus::interface(name = "org.freedesktop.host.portal.Registry")]
    impl FakeRegistry {
        fn register(&self, app: String, _options: Response) -> zbus::fdo::Result<()> {
            let mut known = self.0.lock().unwrap();
            if !known.is_empty() {
                return Err(zbus::fdo::Error::Failed(
                    "Connection already associated with an application ID".into(),
                ));
            }
            *known = app;
            Ok(())
        }
    }

    impl FakePortal {
        async fn respond(&self, conn: &Connection, token: &str, results: Options<'_>) -> OwnedObjectPath {
            let path = OwnedObjectPath::try_from(format!("{DESKTOP}/request/{token}")).unwrap();
            conn.emit_signal(None::<&str>, &path, REQUEST, "Response", &(0u32, results)).await.unwrap();
            path
        }

        fn list(&self) -> Variant<'static> {
            let kept = self.kept.lock().unwrap().clone();
            let entry = |(id, key): (String, String)| {
                (id, HashMap::from([("trigger_description".to_owned(), Variant::from(key))]))
            };
            Variant::from(kept.into_iter().map(entry).collect::<Vec<_>>())
        }

        fn note(&self, call: impl Into<String>) {
            self.calls.lock().unwrap().push(call.into());
        }
    }

    fn text(options: &Response, key: &str) -> String {
        options.get(key).and_then(|v| <&str>::try_from(v).ok()).unwrap_or_default().to_owned()
    }

    #[zbus::interface(name = "org.freedesktop.portal.GlobalShortcuts")]
    impl FakePortal {
        #[zbus(property, name = "version")]
        fn version(&self) -> u32 {
            2
        }

        async fn create_session(
            &self,
            #[zbus(connection)] conn: &Connection,
            options: Response,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            if *self.app.lock().unwrap() != APP_ID {
                return Err(zbus::fdo::Error::AccessDenied("An app id is required".into()));
            }
            self.note("create");
            let session = format!("{DESKTOP}/session/{}", text(&options, "session_handle_token"));
            conn.object_server().at(session.as_str(), FakeSession(self.calls.clone())).await.unwrap();
            let results = Options::from([("session_handle", Variant::from(session))]);
            Ok(self.respond(conn, &text(&options, "handle_token"), results).await)
        }

        async fn list_shortcuts(
            &self,
            #[zbus(connection)] conn: &Connection,
            _session: OwnedObjectPath,
            options: Response,
        ) -> OwnedObjectPath {
            let results = Options::from([("shortcuts", self.list())]);
            self.respond(conn, &text(&options, "handle_token"), results).await
        }

        async fn bind_shortcuts(
            &self,
            #[zbus(connection)] conn: &Connection,
            _session: OwnedObjectPath,
            shortcuts: Vec<(String, Response)>,
            _parent: String,
            options: Response,
        ) -> OwnedObjectPath {
            let ids: Vec<_> = shortcuts.iter().map(|(id, _)| id.as_str()).collect();
            self.note(format!("bind {}", ids.join(" ")));
            {
                let mut kept = self.kept.lock().unwrap();
                for (id, about) in &shortcuts {
                    if !kept.iter().any(|(known, _)| known == id) {
                        kept.push((id.clone(), text(about, "preferred_trigger")));
                    }
                }
            }
            let results = Options::from([("shortcuts", self.list())]);
            self.respond(conn, &text(&options, "handle_token"), results).await
        }

        async fn configure_shortcuts(
            &self,
            #[zbus(connection)] conn: &Connection,
            session: OwnedObjectPath,
            _parent: String,
            _options: Response,
        ) {
            self.note("configure");
            // The user picks another key for the Shelf there.
            for (id, key) in self.kept.lock().unwrap().iter_mut() {
                if id == "shelf" {
                    *key = "Meta+S".into();
                }
            }
            let list = OwnedVariant::try_from(self.list()).unwrap();
            let body = (session, Vec::<(String, Response)>::try_from(list).unwrap());
            conn.emit_signal(None::<&str>, DESKTOP, SHORTCUTS, "ShortcutsChanged", &body).await.unwrap();
        }
    }

    struct FakeSession(Arc<Mutex<Vec<String>>>);

    #[zbus::interface(name = "org.freedesktop.portal.Session")]
    impl FakeSession {
        fn close(&self) {
            self.0.lock().unwrap().push("close".into());
        }
    }

    /// Ends the run when a check fails too, or the test would wait for it.
    struct StopAtEnd<'a>(&'a AtomicBool, &'a Notify);

    impl Drop for StopAtEnd<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
            self.1.notify_one();
        }
    }

    fn specs(palette: &str, shelf: &str) -> HotkeySpecs {
        (String::new(), String::new(), palette.to_owned(), shelf.to_owned(), String::new(), Vec::new())
    }

    /// Waits for `ready`, a few seconds at most.
    fn eventually(what: &str, ready: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !ready() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_desktop_keeps_the_keys_and_new_shortcuts_are_bound_at_once() {
        let Some(bus) = TestBus::start() else { return };
        let portal = FakePortal::default();
        let registry = FakeRegistry(portal.app.clone());
        let desktop =
            bus.open(|b| b.name(PORTAL).serve_at(DESKTOP, portal.clone()).serve_at(DESKTOP, registry));
        let calls = || portal.calls.lock().unwrap().clone();

        let (stop, wake, configure) = (AtomicBool::new(false), Notify::new(), AtomicBool::new(false));
        let wanted = Mutex::new(specs("", "Ctrl+Alt+S"));
        let shown = Mutex::new(None::<Keys>);
        let events = Mutex::new(Vec::new());
        let key = |id: &str| {
            let shown = shown.lock().unwrap();
            let keys = &shown.as_ref()?.keys;
            keys.iter().find(|(known, _)| known == id).map(|(_, key)| key.clone())
        };
        std::thread::scope(|scope| {
            let served = scope.spawn(|| {
                let app = App {
                    stop: &stop,
                    wake: &wake,
                    configure: &configure,
                    specs: &|| wanted.lock().unwrap().clone(),
                    emit: &|event| events.lock().unwrap().push(event),
                    show: &|keys| *shown.lock().unwrap() = keys,
                };
                zbus::block_on(async {
                    let address = bus.address.as_str();
                    let conn = zbus::connection::Builder::address(address).build().await.unwrap();
                    serve(&conn, &app).await
                })
            });
            let stopping = StopAtEnd(&stop, &wake);
            eventually("bound", || key("shelf").as_deref() == Some("CTRL+ALT+s"));
            assert_eq!(calls(), ["create", "bind shelf"]);

            // Another key in the app's settings: the desktop's stays, and shows.
            *wanted.lock().unwrap() = specs("", "Ctrl+Alt+X");
            wake.notify_one();
            // A shortcut that wasn't there: a new session takes the whole set.
            *wanted.lock().unwrap() = specs("Ctrl+Alt+Space", "Ctrl+Alt+X");
            wake.notify_one();
            eventually("bound again", || key("command-palette").is_some());
            assert_eq!(calls()[2..], ["close", "create", "bind command-palette shelf"]);
            assert_eq!(key("shelf").as_deref(), Some("CTRL+ALT+s"));

            // Changed on the desktop's own page.
            configure.store(true, Ordering::Release);
            wake.notify_one();
            eventually("changed there", || key("shelf").as_deref() == Some("Meta+S"));

            let session = OwnedObjectPath::try_from("/x").unwrap();
            for id in ["shelf", "take-photo"] {
                let body = (&session, id, 0u64, Options::new());
                desktop.emit_signal(None::<&str>, DESKTOP, SHORTCUTS, "Activated", &body).unwrap();
            }
            eventually("pressed", || !events.lock().unwrap().is_empty());
            assert_eq!(*events.lock().unwrap(), [TrayEvent::Shelf], "take-photo has no key in the app");

            drop(stopping);
            assert!(served.join().unwrap());
        });
        assert_eq!(calls().last().map(String::as_str), Some("close"));
        assert_eq!(*shown.lock().unwrap(), None);
    }

    #[test]
    fn a_desktop_without_the_service_is_left_at_once() {
        let Some(bus) = TestBus::start() else { return };
        let (stop, wake, configure) = (AtomicBool::new(false), Notify::new(), AtomicBool::new(false));
        let app = App {
            stop: &stop,
            wake: &wake,
            configure: &configure,
            specs: &|| specs("", "Ctrl+Alt+S"),
            emit: &|_| {},
            show: &|_| {},
        };
        let served = zbus::block_on(async {
            let address = bus.address.as_str();
            let conn = zbus::connection::Builder::address(address).build().await.unwrap();
            serve(&conn, &app).await
        });
        assert!(!served);
    }
}
