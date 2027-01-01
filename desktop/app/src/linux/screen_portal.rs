// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One XDG portal session for sharing approved monitors and, when enabled, controlling them.

use std::{
    collections::HashMap,
    future::poll_fn,
    os::fd::OwnedFd,
    pin::Pin,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    task::{Context as TaskContext, Poll, Waker},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use zbus::{
    Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant,
    export::futures_core::Stream, message::Type,
};

use super::input::{
    RemoteDesktopPortal,
    output_pointer::{self, Shown},
};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";
const SCREEN_CAST: &str = "org.freedesktop.portal.ScreenCast";
const REMOTE_DESKTOP: &str = "org.freedesktop.portal.RemoteDesktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const INPUT_DEVICES: u32 = 3; // Keyboard and pointer.
const TIMEOUT: Duration = Duration::from_secs(20);
/// The same for a monitor's dialog, where there's a choice to think about.
const MONITOR_TIMEOUT: Duration = Duration::from_secs(60);
/// The portal's kinds of source (`AvailableSourceTypes`): a monitor the PC has...
const SOURCE_MONITOR: u32 = 1;
/// ... and a new virtual one, there for as long as it's shared.
const SOURCE_VIRTUAL: u32 = 4;
/// Where the choice for a monitor is kept, apart from the usual sharing's.
const MONITOR_TOKEN: &str = "extra-monitor-restore-token";
/// The same for a phone's monitor, with its touch...
const PHONE_MONITOR_TOKEN: &str = "phone-monitor-restore-token";
/// ... and for looking at it only.
const PHONE_MONITOR_VIEW_TOKEN: &str = "phone-monitor-view-restore-token";
/// The same for one that the app had the desktop make ([`Wanted::Output`]).
const PHONE_OUTPUT_TOKEN: &str = "phone-monitor-output-restore-token";
/// Before this KDE Plasma shares the PC's own screens when it's asked for a new one
/// together with the mouse and keyboard.
const KWIN_CONTROLS_NEW_SCREENS: (u32, u32) = (6, 5);
const CLOSE_TIMEOUT: Duration = Duration::from_millis(500);

type Options<'a> = HashMap<&'static str, Variant<'a>>;
type Response = HashMap<String, OwnedVariant>;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ScreenSource {
    pub(crate) id: u32,
    pub(crate) node_id: u32,
    pub(crate) serial: Option<u64>,
    pub(crate) size: Option<(u32, u32)>,
    /// Made by the desktop for this sharing, rather than a monitor of the PC.
    pub(crate) made: bool,
    /// The monitor it surely is ([`output_pointer::find`]), where the portal has no remote
    /// control and the app's own pointer goes there.
    pub(crate) output: Option<u32>,
}

/// What a sharing asks the portal for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// The PC's monitors, controlled from the viewer when `input` says so.
    Monitors { input: bool },
    /// One screen for a viewer that uses it as a monitor of `size`: a new
    /// virtual one, where the desktop makes them, or a monitor the PC has.
    /// The PC's own mouse moves onto it, so the viewer's isn't asked for.
    ExtraMonitor { size: (u32, u32) },
    /// A new virtual screen for a phone or tablet that is a monitor of `size`, and
    /// nothing else: a screen the PC has would only be a copy. Touched there when
    /// `input` says so, and the desktop lets it in on a new screen.
    PhoneMonitor { size: (u32, u32), input: bool },
    /// The monitor that the app made for a phone, by its [`output_pointer::Output::global`].
    /// The dialog lists the PC's own beside it, and any other than that one is turned down.
    Output { global: u32 },
}

/// The desktop has no new screen to give, or shared another one instead.
#[derive(Debug)]
pub(crate) struct NoNewScreen;

impl std::fmt::Display for NoNewScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the desktop made no new screen")
    }
}

impl std::error::Error for NoNewScreen {}

/// Whether `desktop` (`XDG_CURRENT_DESKTOP`) makes new screens through its portal.
/// Hyprland's portal offers the same kind of source, and means a workspace by it.
pub(crate) fn makes_new_screens(desktop: &str) -> bool {
    desktop.split(':').any(|name| name.eq_ignore_ascii_case("gnome") || is_kde(name))
}

fn is_kde(name: &str) -> bool {
    name.eq_ignore_ascii_case("kde")
}

/// The version in what KWin says of itself (`supportInformation`).
fn kwin_version(information: &str) -> Option<(u32, u32)> {
    let version = information.lines().find_map(|line| line.trim().strip_prefix("KWin version:"))?;
    let mut parts = version.trim().split('.').map(|part| part.parse().ok());
    Some((parts.next()??, parts.next()??))
}

impl Wanted {
    fn timeout(self) -> Duration {
        match self {
            Wanted::Monitors { .. } => TIMEOUT,
            Wanted::ExtraMonitor { .. } | Wanted::PhoneMonitor { .. } | Wanted::Output { .. } => {
                MONITOR_TIMEOUT
            }
        }
    }

    /// The kinds of source to offer, from those the portal has.
    fn source_types(self, available: u32) -> u32 {
        match self {
            Wanted::Monitors { .. } | Wanted::Output { .. } => SOURCE_MONITOR,
            Wanted::ExtraMonitor { .. } => SOURCE_MONITOR | (available & SOURCE_VIRTUAL),
            Wanted::PhoneMonitor { .. } => SOURCE_VIRTUAL,
        }
    }
}

/// A new virtual screen's choice as it's kept: for the size it was made at, so a
/// viewer with another monitor is asked again, as KDE's dialog sets the size.
fn sized_token((width, height): (u32, u32), token: &str) -> String {
    format!("{width}x{height} {token}")
}

/// The token of a choice kept by [`sized_token`], if it was made for this size.
fn token_for((width, height): (u32, u32), kept: &str) -> Option<&str> {
    kept.strip_prefix(&format!("{width}x{height} "))
}

/// Keep the portal's order (the first stream was already shared by default).
/// Returns the sources and whether the only granted stream is view-only.
fn screen_sources(streams: Vec<(u32, Response)>) -> (Vec<ScreenSource>, bool) {
    let single_stream = streams.len() == 1;
    let mut screens = Vec::new();
    let mut view_only = false;
    for (node_id, props) in streams {
        let source_type = props.get("source_type").and_then(|v| u32::try_from(v).ok());
        let non_monitor = source_type.is_some_and(|kind| !matches!(kind, 0 | 1));
        // 0 is the PipeWire core; u32::MAX means "any node", not a screen.
        if matches!(node_id, 0 | u32::MAX)
            || (non_monitor && !single_stream)
            || screens.iter().any(|s: &ScreenSource| s.node_id == node_id)
        {
            continue;
        }
        let size = props
            .get("size")
            .and_then(|v| <(i32, i32)>::try_from(v.try_clone().ok()?).ok())
            .filter(|&(w, h)| (1..=65_536).contains(&w) && (1..=65_536).contains(&h))
            .map(|(w, h)| (w as u32, h as u32));
        let serial =
            props.get("pipewire-serial").and_then(|v| u64::try_from(v).ok()).filter(|&serial| serial != 0);
        let made = source_type == Some(SOURCE_VIRTUAL);
        screens.push(ScreenSource { id: next_source_id(), node_id, serial, size, made, output: None });
        view_only = non_monitor; // An explicit non-monitor is only accepted on its own.
    }
    (screens, view_only)
}

/// What the portal says of each screen that helps to know which monitor it is, by its node.
fn shown(streams: &[(u32, Response)]) -> Vec<(u32, Shown)> {
    let pair = |props: &Response, key: &str| {
        props.get(key).and_then(|v| <(i32, i32)>::try_from(v.try_clone().ok()?).ok())
    };
    let each = |(node_id, props): &(u32, Response)| {
        let size =
            pair(props, "size").and_then(|(w, h)| Some((u32::try_from(w).ok()?, u32::try_from(h).ok()?)));
        let name = props.get("mapping_id").and_then(|v| <&str>::try_from(v).ok()).map(str::to_owned);
        (*node_id, Shown { name, place: pair(props, "position"), size })
    };
    streams.iter().map(each).collect()
}

/// A new ID for a shared screen, for one grant.
pub(super) fn next_source_id() -> u32 {
    static NEXT_ID: OnceLock<AtomicU32> = OnceLock::new();
    // Don't start reissuing the same IDs after restarting the PC app.
    // Keep them positive: the Android caller passes them through an Int.
    let sequence = NEXT_ID.get_or_init(|| AtomicU32::new(rand::random())).fetch_add(1, Ordering::Relaxed);
    0x4000_0000 | (sequence & 0x3fff_ffff)
}

/// The screens shared for one sharing: through the XDG portal, or straight
/// from Gamescope's own PipeWire node in its session (Steam's Game Mode).
pub(crate) struct ScreenPortal {
    /// `None` for Gamescope's screen, which needs no portal.
    session: Option<PortalSession>,
    pub(crate) sources: Vec<ScreenSource>,
    /// Number of streams granted by the portal, including ones we don't list.
    pub(crate) stream_count: usize,
    pub(crate) view_only: bool,
    input: bool,
    screencast_pointer: Option<Arc<RemoteDesktopPortal>>,
    /// Shares the monitor that the app made for a phone ([`Wanted::Output`]).
    pub(crate) own_output: bool,
}

struct PortalSession {
    conn: Connection,
    path: OwnedObjectPath,
    /// `None` once the session is closed or dropping has begun.
    closed: Option<MessageStream>,
    /// The runtime the portal was opened on. Dropping a zbus signal stream
    /// schedules a Tokio task to remove its match rule, which panics on a
    /// thread with no runtime (#933), so `Drop` hands the stream to this one.
    runtime: tokio::runtime::Handle,
}

impl ScreenPortal {
    /// Gamescope's screen, read from its PipeWire node without a portal.
    /// Input goes the way it does on X11: there's no RemoteDesktop grant.
    pub(crate) fn gamescope(source: ScreenSource) -> Self {
        ScreenPortal {
            session: None,
            sources: vec![source],
            stream_count: 1,
            view_only: false,
            input: false,
            screencast_pointer: None,
            own_output: false,
        }
    }

    pub(crate) async fn open(
        wanted: Wanted,
        token_dir: &std::path::Path,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        let mut pending = None;
        let result = tokio::select! {
            biased;
            () = wait_for_cancel(&cancelled) => Err(anyhow::anyhow!("Wayland screen sharing was cancelled")),
            () = tokio::time::sleep(wanted.timeout()) => Err(anyhow::anyhow!("Timed out waiting for the Wayland screen sharing portal")),
            result = async {
                pending.insert(PortalRequest::connect().await?).start(wanted, token_dir).await
            } => result,
        };
        if let Some(pending) = pending
            && result.is_err()
        {
            tracing::debug!(method = pending.method, "closing unfinished Wayland portal request");
            pending.close().await;
        }
        result
    }

    /// Whether the pointer has to be drawn into the picture: Gamescope's
    /// stream comes without one, where the portal's has it embedded.
    pub(crate) fn draws_pointer(&self) -> bool {
        self.session.is_none()
    }

    pub(crate) fn is_closed(&mut self) -> bool {
        let Some(session) = self.session.as_mut() else { return false };
        let Some(closed) = session.closed.as_mut() else { return true };
        !matches!(Pin::new(closed).poll_next(&mut TaskContext::from_waker(Waker::noop())), Poll::Pending)
    }

    /// Each GStreamer process needs its own PipeWire connection to this session.
    pub(crate) async fn open_remote(&self) -> Result<OwnedFd> {
        let Some(session) = self.session.as_ref() else { return super::gamescope::connect_pipewire() };
        let reply = session
            .conn
            .call_method(
                Some(PORTAL),
                DESKTOP,
                Some(SCREEN_CAST),
                "OpenPipeWireRemote",
                &(&session.path, Options::new()),
            )
            .await
            .context("open the portal's PipeWire connection")?;
        let remote: zbus::OwnedFd = reply.body().deserialize()?;
        Ok(remote.into())
    }

    /// Closes the session and waits for the portal to let go of it, so the
    /// next request can use the restore token.
    pub(crate) async fn close(mut self) {
        if let Some(session) = self.session.take() {
            session.close().await;
        }
    }

    pub(crate) fn input_portal(&mut self, source: ScreenSource) -> Option<Arc<RemoteDesktopPortal>> {
        let session = self.session.as_ref().filter(|_| self.input && !self.view_only)?;
        let multiple = self.sources.len() > 1;
        // Keep the existing single-stream fallback. Never guess a multi-stream target's size.
        let size = if multiple { source.size } else { Some(source.size.unwrap_or((1920, 1080))) };
        let portal = Arc::new(RemoteDesktopPortal::for_screencast(
            session.conn.clone().into(),
            session.path.clone(),
            size.map(|size| (source.node_id, size)),
        ));
        if multiple {
            self.screencast_pointer = Some(Arc::clone(&portal));
        }
        Some(portal)
    }

    pub(crate) fn finish_pointer(&mut self) -> bool {
        self.screencast_pointer.take().is_none_or(|portal| portal.reset_screencast_pointer(true))
    }
}

impl PortalSession {
    async fn close(mut self) {
        let closed = self.closed.take();
        close(&self.conn, SESSION, &self.path).await;
        drop(closed);
    }
}

/// Safe on any thread: the session is closed and the signal stream dropped on
/// the portal's own runtime. A session already closed with `close` is left alone.
impl Drop for PortalSession {
    fn drop(&mut self) {
        let Some(closed) = self.closed.take() else { return };
        let conn = self.conn.clone();
        let path = self.path.clone();
        // Entered too, so a runtime that has already shut down drops the task
        // right here without panicking.
        let _entered = self.runtime.enter();
        self.runtime.spawn(async move {
            close(&conn, SESSION, &path).await;
            drop(closed);
        });
    }
}

struct PortalRequest {
    conn: Connection,
    responses: MessageStream,
    sender: String,
    session: Option<OwnedObjectPath>,
    request: Option<OwnedObjectPath>,
    method: &'static str,
}

impl PortalRequest {
    async fn connect() -> Result<Self> {
        let conn = zbus::connection::Builder::session()
            .method_timeout(Duration::from_secs(3))
            .build()
            .await
            .context("connect to the Wayland screen sharing portal")?;
        let sender = conn.unique_name().context("missing D-Bus client name")?[1..].replace('.', "_");
        // Listen before issuing any portal call, including when a restore token
        // lets the portal answer immediately.
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(PORTAL)
            .interface(REQUEST)
            .member("Response")
            .build()?;
        let responses = MessageStream::for_match_rule(rule, &conn, None).await?;
        Ok(Self { conn, responses, sender, session: None, request: None, method: "" })
    }

    async fn start(&mut self, wanted: Wanted, token_dir: &std::path::Path) -> Result<ScreenPortal> {
        let input = match wanted {
            Wanted::Monitors { input } => input && self.input_available().await,
            Wanted::ExtraMonitor { .. } | Wanted::Output { .. } => false,
            Wanted::PhoneMonitor { input, .. } => {
                input && self.input_available().await && self.controls_new_screens().await
            }
        };
        let interface = if input { REMOTE_DESKTOP } else { SCREEN_CAST };
        // Ask once for the new multi-monitor grant; a token from the old
        // single-screen request could otherwise hide the chooser on upgrade.
        let (token_name, legacy_token_name) = match wanted {
            Wanted::ExtraMonitor { .. } => (MONITOR_TOKEN, None),
            Wanted::PhoneMonitor { .. } if input => (PHONE_MONITOR_TOKEN, None),
            Wanted::PhoneMonitor { .. } => (PHONE_MONITOR_VIEW_TOKEN, None),
            Wanted::Output { .. } => (PHONE_OUTPUT_TOKEN, None),
            Wanted::Monitors { .. } if input => {
                ("remote-desktop-monitors-restore-token", Some("remote-desktop-restore-token"))
            }
            Wanted::Monitors { .. } => {
                ("screencast-monitors-restore-token", Some("screencast-restore-token"))
            }
        };
        let token_path = token_dir.join(token_name);
        // The size a choice was made for, where a dialog sets it: with control there's
        // no size in it, and a phone that turned isn't asked about again.
        let chosen_size = match wanted {
            Wanted::Monitors { .. } | Wanted::Output { .. } => None,
            Wanted::ExtraMonitor { size } => Some(size),
            Wanted::PhoneMonitor { size, .. } => (!input).then_some(size),
        };
        let restore = read_restore_token(&token_path).and_then(|kept| match chosen_size {
            None => Some(kept),
            Some(size) => token_for(size, &kept).map(str::to_owned),
        });
        let mut persist = Options::from([("persist_mode", Variant::from(2u32))]);
        if let Some(token) = restore.as_deref() {
            persist.insert("restore_token", Variant::from(token));
        }

        // The predicted paths also let cancellation close a request whose
        // method call has been sent but whose handle has yet to arrive.
        self.session = Some(self.path("session", "nectarlink_screen")?);
        let results = self
            .request(interface, "CreateSession", "create", |mut opts| {
                opts.insert("session_handle_token", Variant::from("nectarlink_screen"));
                (opts,)
            })
            .await?;
        // session_handle was originally declared as a string by mistake.
        let handle = results.get("session_handle").context("missing portal session handle")?;
        let path = <&str>::try_from(handle)
            .or_else(|_| <&zbus::ObjectPath<'_>>::try_from(handle).map(|p| p.as_str()))?;
        let path = OwnedObjectPath::try_from(path)?;
        self.session = Some(path.clone());

        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(PORTAL)
            .interface(SESSION)
            .member("Closed")
            .path(path.as_str())
            .build()?;
        let closed = MessageStream::for_match_rule(rule, &self.conn, None).await?;
        // Asked for only where it may be offered: a portal refuses a kind it doesn't have.
        let available = match wanted {
            Wanted::Monitors { .. } | Wanted::Output { .. } => 0,
            Wanted::ExtraMonitor { .. } | Wanted::PhoneMonitor { .. } => {
                self.portal_number(SCREEN_CAST, "AvailableSourceTypes").await
            }
        };
        if matches!(wanted, Wanted::PhoneMonitor { .. }) && available & SOURCE_VIRTUAL == 0 {
            return Err(NoNewScreen.into());
        }
        let mut sources = Options::from([
            ("types", Variant::from(wanted.source_types(available))),
            ("cursor_mode", Variant::from(2u32)), // Embedded.
            ("multiple", Variant::from(matches!(wanted, Wanted::Monitors { .. }))),
        ]);
        if input {
            persist.insert("types", Variant::from(INPUT_DEVICES));
            self.request(REMOTE_DESKTOP, "SelectDevices", "input", |mut opts| {
                opts.extend(persist);
                (&path, opts)
            })
            .await?;
        } else {
            sources.extend(persist);
        }
        self.request(SCREEN_CAST, "SelectSources", "sources", |mut opts| {
            opts.extend(sources);
            (&path, opts)
        })
        .await?;
        // Good for this one start. Whatever comes of it, also when the app ends
        // meanwhile, a monitor that comes back by itself never opens the dialog twice.
        if restore.is_some() && matches!(wanted, Wanted::ExtraMonitor { .. }) {
            let _ = std::fs::remove_file(&token_path);
        }
        let results = self.request(interface, "Start", "start", |opts| (&path, "", opts)).await?;
        let token = results
            .get("restore_token")
            .and_then(|v| <&str>::try_from(v).ok())
            .and_then(usable_restore_token)
            .map(str::to_owned);
        let input = input
            && results.get("devices").and_then(|v| u32::try_from(v).ok()).unwrap_or(0) & INPUT_DEVICES
                == INPUT_DEVICES;
        let streams = results
            .into_iter()
            .find_map(|(key, value)| (key == "streams").then_some(value))
            .context("missing PipeWire streams in the portal response")?;
        let streams: Vec<(u32, Response)> = streams.try_into()?;
        let stream_count = streams.len();
        let shown = shown(&streams);
        let (mut sources, view_only) = screen_sources(streams);
        if sources.is_empty() {
            bail!("the portal returned no monitor to share");
        }
        let own_output = matches!(wanted, Wanted::Output { .. });
        // A portal with remote control asks its user about that, and its answer counts:
        // the app's own pointer is only for where there's none.
        let portal_controls = output_pointer::here() && self.input_available().await;
        if !view_only && output_pointer::here() && (own_output || !portal_controls) {
            let outputs = tokio::task::spawn_blocking(output_pointer::outputs).await.unwrap_or_default();
            let hyprland = super::hyprland::session();
            for source in &mut sources {
                let shown = shown.iter().find(|(node_id, _)| *node_id == source.node_id);
                source.output = shown.and_then(|(_, shown)| output_pointer::find(shown, &outputs, hyprland));
            }
        }
        if let Wanted::Output { global } = wanted
            && sources[0].output != Some(global)
        {
            tracing::info!("another screen was chosen than the one made for the phone");
            return Err(NoNewScreen.into());
        }
        // What the PC's user has before them isn't a monitor for anyone else.
        if matches!(wanted, Wanted::PhoneMonitor { .. }) && !sources[0].made {
            return Err(NoNewScreen.into());
        }
        let kept = match chosen_size {
            // Only a new screen is chosen for good. With a monitor of the PC kept, the
            // dialog would never come back to offer one.
            Some(size) => token.filter(|_| sources[0].made).map(|token| sized_token(size, &token)),
            None => token,
        };
        let token_saved = kept.is_some_and(|token| match save_restore_token(&token_path, &token) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "can't save the Wayland screen sharing permission");
                false
            }
        });
        if let Some(legacy) = legacy_token_name {
            remove_legacy_restore_token(&token_dir.join(legacy), token_saved);
        }
        let view_only = match wanted {
            Wanted::Monitors { .. } => view_only,
            Wanted::Output { .. } => portal_controls,
            Wanted::ExtraMonitor { .. } => true,
            // Without a grant of its own a touch would land on another screen.
            Wanted::PhoneMonitor { .. } => !input,
        };
        Ok(ScreenPortal {
            session: Some(PortalSession {
                conn: self.conn.clone(),
                path,
                closed: Some(closed),
                runtime: tokio::runtime::Handle::current(),
            }),
            sources,
            stream_count,
            view_only,
            input,
            screencast_pointer: None,
            own_output,
        })
    }

    async fn input_available(&self) -> bool {
        self.portal_number(REMOTE_DESKTOP, "AvailableDeviceTypes").await & INPUT_DEVICES == INPUT_DEVICES
    }

    /// Whether the desktop lets the mouse and keyboard in together with a new screen.
    async fn controls_new_screens(&self) -> bool {
        if !std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.split(':').any(is_kde)) {
            return true;
        }
        let kwin = "org.kde.KWin";
        let reply = self.conn.call_method(Some(kwin), "/KWin", Some(kwin), "supportInformation", &()).await;
        let information = reply.ok().and_then(|reply| reply.body().deserialize::<String>().ok());
        information
            .and_then(|information| kwin_version(&information))
            .is_some_and(|version| version >= KWIN_CONTROLS_NEW_SCREENS)
    }

    /// A number the portal says about itself; 0 when it doesn't.
    async fn portal_number(&self, interface: &str, property: &str) -> u32 {
        let reply = self
            .conn
            .call_method(
                Some(PORTAL),
                DESKTOP,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(interface, property),
            )
            .await;
        reply
            .ok()
            .and_then(|reply| reply.body().deserialize::<OwnedVariant>().ok())
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(0)
    }

    fn path(&self, kind: &str, token: &str) -> Result<OwnedObjectPath> {
        Ok(OwnedObjectPath::try_from(format!("{DESKTOP}/{kind}/{}/{token}", self.sender))?)
    }

    async fn request<'a, B>(
        &mut self,
        interface: &str,
        method: &'static str,
        token: &'a str,
        body: impl FnOnce(Options<'a>) -> B,
    ) -> Result<Response>
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        self.method = method;
        self.request = Some(self.path("request", token)?);
        let opts = Options::from([("handle_token", Variant::from(token))]);
        let reply = self
            .conn
            .call_method(Some(PORTAL), DESKTOP, Some(interface), method, &body(opts))
            .await
            .with_context(|| format!("Wayland portal {method}"))?;
        let path: OwnedObjectPath = reply.body().deserialize()?;
        self.request = Some(path.clone());
        while let Some(message) = poll_fn(|cx| Pin::new(&mut self.responses).poll_next(cx)).await {
            let message = message?;
            if message.header().path().map(|p| p.as_str()) != Some(path.as_str()) {
                continue;
            }
            self.request = None;
            let (code, result): (u32, Response) = message.body().deserialize()?;
            return match code {
                0 => Ok(result),
                1 => bail!("Wayland portal {method} was cancelled"),
                _ => bail!("Wayland portal {method} failed (response {code})"),
            };
        }
        bail!("The Wayland screen sharing portal disconnected")
    }

    async fn close(self) {
        if let Some(path) = self.request.as_ref() {
            close(&self.conn, REQUEST, path).await;
        }
        if let Some(path) = self.session.as_ref() {
            close(&self.conn, SESSION, path).await;
        }
    }
}

async fn wait_for_cancel(cancelled: impl Fn() -> bool) {
    while !cancelled() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn close(conn: &Connection, interface: &str, path: &OwnedObjectPath) {
    let _ = tokio::time::timeout(
        CLOSE_TIMEOUT,
        conn.call_method(Some(PORTAL), path.as_str(), Some(interface), "Close", &()),
    )
    .await;
}

/// Whether a new screen of this size was chosen before, which the portal then
/// makes again without its dialog.
pub(crate) fn monitor_is_kept(size: (u32, u32), token_dir: &std::path::Path) -> bool {
    read_restore_token(&token_dir.join(MONITOR_TOKEN)).is_some_and(|kept| token_for(size, &kept).is_some())
}

pub(super) fn read_restore_token(path: &std::path::Path) -> Option<String> {
    let token = std::fs::read_to_string(path).ok()?;
    usable_restore_token(&token).map(str::to_owned)
}

fn usable_restore_token(token: &str) -> Option<&str> {
    let token = token.trim();
    (!token.is_empty() && token.len() <= 256).then_some(token)
}

pub(super) fn save_restore_token(path: &std::path::Path, token: &str) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let tmp = path.with_extension("tmp");
    let mut file =
        std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&tmp)?;
    file.write_all(token.as_bytes())?;
    drop(file);
    std::fs::rename(&tmp, path)
}

fn remove_legacy_restore_token(path: &std::path::Path, replacement_saved: bool) {
    if replacement_saved
        && let Err(error) = std::fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "can't remove the old Wayland screen sharing permission");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PC mirroring drops the portal on its capture thread, which has no Tokio
    /// runtime of its own (#933). It must still close the session there.
    #[test]
    fn a_portal_dropped_on_a_thread_without_a_runtime_still_closes() {
        /// A private bus from `dbus-daemon`, stopped when dropped.
        struct TestBus(std::process::Child);
        impl Drop for TestBus {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let Ok(daemon) = std::process::Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(std::process::Stdio::piped())
            .spawn()
        else {
            eprintln!("skipped: dbus-daemon isn't installed");
            return;
        };
        let mut bus = TestBus(daemon);
        let mut address = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(bus.0.stdout.take().unwrap()), &mut address)
            .unwrap();
        let address = address.trim();

        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let path = OwnedObjectPath::try_from(format!("{DESKTOP}/session/1_2/nectarlink_screen")).unwrap();
        let (portal, mut calls) = runtime.block_on(async {
            // Stands in for the portal, to see the session closed.
            let peer = zbus::connection::Builder::address(address).name(PORTAL).build().await.unwrap();
            let conn = zbus::connection::Builder::address(address).build().await.unwrap();
            let rule = MatchRule::builder()
                .msg_type(Type::Signal)
                .interface(SESSION)
                .member("Closed")
                .path(path.as_str())
                .build()
                .unwrap();
            let closed = MessageStream::for_match_rule(rule, &conn, None).await.unwrap();
            let portal = ScreenPortal {
                session: Some(PortalSession {
                    conn,
                    path: path.clone(),
                    closed: Some(closed),
                    runtime: tokio::runtime::Handle::current(),
                }),
                sources: Vec::new(),
                stream_count: 1,
                view_only: false,
                input: false,
                screencast_pointer: None,
                own_output: false,
            };
            (portal, MessageStream::from(peer))
        });

        std::thread::spawn(move || drop(portal)).join().expect("dropping the portal panicked");

        let close = runtime.block_on(async {
            let close = async {
                while let Some(message) = poll_fn(|cx| Pin::new(&mut calls).poll_next(cx)).await {
                    let message = message.unwrap();
                    let header = message.header();
                    if header.message_type() == Type::MethodCall
                        && header.member().is_some_and(|m| m.as_str() == "Close")
                    {
                        return header.path().map(|p| p.as_str().to_owned());
                    }
                }
                None
            };
            tokio::time::timeout(Duration::from_secs(5), close).await
        });
        assert_eq!(close.expect("the session was never closed"), Some(path.as_str().to_owned()));
    }

    #[test]
    fn sources_stay_in_portal_order_with_new_ids_for_each_grant() {
        fn streams() -> Vec<(u32, Response)> {
            vec![
                (
                    85,
                    Response::from([
                        ("source_type".into(), 1u32.into()),
                        ("size".into(), OwnedVariant::try_from(Variant::from((2560i32, 1440i32))).unwrap()),
                        ("pipewire-serial".into(), 26_946u64.into()),
                    ]),
                ),
                (12, Response::from([("source_type".into(), 2u32.into())])),
                (u32::MAX, Response::new()),
                (85, Response::new()),
                (92, Response::new()),
            ]
        }
        let (first, view_only) = screen_sources(streams());
        let (next, _) = screen_sources(streams());
        assert!(!view_only);
        assert_eq!(first.iter().map(|s| s.node_id).collect::<Vec<_>>(), [85, 92]);
        assert_eq!(first[0].size, Some((2560, 1440)));
        assert_eq!(first[0].serial, Some(26_946));
        assert_eq!((first[1].size, first[1].serial), (None, None));
        assert!(next.iter().all(|source| first.iter().all(|s| s.id != source.id)));
    }

    #[test]
    fn a_single_non_monitor_stream_is_view_only() {
        let window = |node| (node, Response::from([("source_type".into(), 2u32.into())]));
        let (sources, view_only) = screen_sources(vec![window(12)]);
        assert!(view_only);
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].node_id, 12);
        assert!(screen_sources(vec![window(0)]).0.is_empty());
        assert!(screen_sources(vec![window(12), window(13)]).0.is_empty());
    }

    #[test]
    fn a_new_virtual_screen_is_known_as_one() {
        let one = |kind: u32| (12, Response::from([("source_type".into(), kind.into())]));
        assert!(screen_sources(vec![one(SOURCE_VIRTUAL)]).0[0].made);
        assert!(!screen_sources(vec![one(SOURCE_MONITOR)]).0[0].made);
        assert!(!screen_sources(vec![(12, Response::new())]).0[0].made, "a portal that doesn't say");
    }

    #[test]
    fn only_a_viewers_monitor_is_offered_a_new_screen_and_only_where_there_are_any() {
        let monitor = Wanted::ExtraMonitor { size: (2560, 1600) };
        assert_eq!(monitor.source_types(1 | 2 | 4), 1 | 4);
        assert_eq!(monitor.source_types(1 | 2), 1, "a portal without them");
        assert_eq!(monitor.source_types(0), 1, "one that doesn't say");
        for input in [false, true] {
            assert_eq!(Wanted::Monitors { input }.source_types(1 | 2 | 4), 1);
        }
    }

    /// A phone that's a monitor never gets a screen the PC has (#1908).
    #[test]
    fn a_phones_monitor_is_a_new_screen_or_none() {
        for input in [false, true] {
            let monitor = Wanted::PhoneMonitor { size: (720, 1560), input };
            assert_eq!(monitor.source_types(1 | 2 | 4), SOURCE_VIRTUAL);
            assert_eq!(monitor.timeout(), MONITOR_TIMEOUT);
        }
        // The one that the app had made is a monitor like the PC's own.
        assert_eq!(Wanted::Output { global: 7 }.source_types(1 | 2 | 4), SOURCE_MONITOR);
        for desktop in ["GNOME", "ubuntu:GNOME", "KDE"] {
            assert!(makes_new_screens(desktop), "{desktop}");
        }
        for desktop in ["Hyprland", "sway", "niri", "COSMIC", "gamescope", ""] {
            assert!(!makes_new_screens(desktop), "{desktop}");
        }
    }

    /// What Hyprland's portal says from 1.4.0 on, and Sway's.
    #[test]
    fn a_shared_screen_says_which_monitor_it_is() {
        let pair = |a: i32, b: i32| OwnedVariant::try_from(Variant::from((a, b))).unwrap();
        let name = OwnedVariant::try_from(Variant::from("DP-2")).unwrap();
        let hyprland = Response::from([
            ("position".into(), pair(0, 0)),
            ("size".into(), pair(1920, 1080)),
            ("mapping_id".into(), name),
        ]);
        let sway = Response::from([("position".into(), pair(-1920, 0)), ("size".into(), pair(1920, 1080))]);
        let size = Some((1920, 1080));
        assert_eq!(
            shown(&[(85, hyprland), (92, sway), (93, Response::new())]),
            [
                (85, Shown { name: Some("DP-2".into()), place: Some((0, 0)), size }),
                (92, Shown { name: None, place: Some((-1920, 0)), size }),
                (93, Shown::default()),
            ]
        );
    }

    #[test]
    fn kwin_says_its_version() {
        let said = "KWin Support Information:\n\nVersion\n=======\nKWin version: 6.5.2\nQt Version: 6.10.1\n";
        assert_eq!(kwin_version(said), Some((6, 5)));
        assert!(kwin_version("KWin version: 6.10.0").unwrap() >= KWIN_CONTROLS_NEW_SCREENS);
        assert!(kwin_version("KWin version: 6.4.5").unwrap() < KWIN_CONTROLS_NEW_SCREENS);
        assert_eq!(kwin_version("KWin version: unknown"), None);
        assert_eq!(kwin_version("Qt Version: 6.10.1"), None);
    }

    #[test]
    fn a_new_screens_choice_counts_for_its_size_only() {
        let kept = sized_token((2560, 1600), "3f2a-11");
        assert_eq!(token_for((2560, 1600), &kept), Some("3f2a-11"));
        assert_eq!(token_for((1920, 1080), &kept), None, "asked again for another monitor");
        assert_eq!(token_for((256, 1600), &kept), None);
        assert_eq!(token_for((2560, 1600), "3f2a-11"), None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_TOKEN);
        save_restore_token(&path, &kept).unwrap();
        assert_eq!(read_restore_token(&path).as_deref(), Some(kept.as_str()));
        assert!(monitor_is_kept((2560, 1600), dir.path()));
        assert!(!monitor_is_kept((1920, 1080), dir.path()), "its dialog would open");
    }

    #[test]
    fn leaves_the_legacy_token_until_its_replacement_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("legacy");
        let other_mode = dir.path().join("other-mode");
        let replacement = dir.path().join("replacement");
        save_restore_token(&legacy, "old").unwrap();
        save_restore_token(&other_mode, "other").unwrap();
        let failed_save = save_restore_token(&dir.path().join("missing/new"), "new");
        remove_legacy_restore_token(&legacy, failed_save.is_ok());
        assert!(legacy.exists());
        remove_legacy_restore_token(&legacy, save_restore_token(&replacement, "new").is_ok());
        assert_eq!(read_restore_token(&replacement).as_deref(), Some("new"));
        assert!(!legacy.exists());
        assert_eq!(read_restore_token(&other_mode).as_deref(), Some("other"));
    }

    #[test]
    fn the_screen_choice_survives_a_restart_privately() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("token");
        assert_eq!(read_restore_token(&path), None);
        save_restore_token(&path, "first").unwrap();
        assert_eq!(read_restore_token(&path).as_deref(), Some("first"));
        save_restore_token(&path, "second").unwrap();
        assert_eq!(read_restore_token(&path).as_deref(), Some("second"));
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::write(&path, "  ").unwrap();
        assert_eq!(read_restore_token(&path), None);
    }
}
