// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[derive(Parser, Debug)]
#[command(name = "nectarlink", version, about = "NectarLink command-line client")]
pub(crate) struct Cli {
    /// Where this client keeps its identity and paired devices.
    #[arg(long, global = true, env = "NECTARLINK_DATA_DIR")]
    pub(crate) data_dir: Option<PathBuf>,
    /// Where received files and recordings are saved.
    #[arg(long, global = true)]
    pub(crate) downloads_dir: Option<PathBuf>,
    /// Name announced to other devices (defaults to the computer name).
    #[arg(long, global = true)]
    pub(crate) name: Option<String>,
    /// Fixed UDP port to listen on (default: any).
    #[arg(long, global = true, default_value_t = 0)]
    pub(crate) port: u16,
    /// Disable discovery on the local network (mDNS).
    #[arg(long, global = true)]
    pub(crate) no_lan: bool,
    /// Allow connections through relay servers when away from home.
    #[arg(long, global = true)]
    pub(crate) away: bool,
    /// Announce this client as an Android phone, to test a PC without one.
    #[arg(long, global = true)]
    pub(crate) as_phone: bool,
    /// Power level to announce with --as-phone.
    #[arg(long, global = true, value_enum, default_value_t = Power::Basic, requires = "as_phone")]
    pub(crate) power: Power,
    /// Front-screen geometry to announce with --as-phone.
    #[arg(long, global = true, value_enum, requires = "as_phone")]
    pub(crate) screen: Option<PhoneScreen>,
    /// Material You seed color (#RRGGBB or RRGGBB) to announce in DeviceInfo.
    #[arg(long, global = true, value_name = "HEX")]
    pub(crate) accent: Option<String>,
    /// Battery level (0 to 100) to report, to test a PC without a phone.
    #[arg(long, global = true, value_parser = clap::value_parser!(u8).range(0..=100))]
    pub(crate) battery: Option<u8>,
    /// Report the battery as charging (with --battery).
    #[arg(long, global = true, requires = "battery")]
    pub(crate) charging: bool,
    /// Estimated minutes until full when charging (with --charging).
    #[arg(long, global = true, requires = "charging")]
    pub(crate) full_in: Option<u16>,
    /// Extra capability to announce, e.g. clip.read.auto (repeatable).
    #[arg(long = "offer", global = true, value_name = "CAPABILITY")]
    pub(crate) offers: Vec<String>,
    /// Directory to serve as phone storage with --as-phone (defaults to a
    /// generated sample folder tree in the data directory).
    #[arg(long, global = true)]
    pub(crate) storage_root: Option<PathBuf>,
    /// Enable LocalSend v2.1 compatibility (UDP multicast 224.0.0.167:53317 and HTTP/HTTPS server).
    #[arg(long, global = true)]
    pub(crate) localsend: bool,
    /// TCP/UDP port for LocalSend v2.1 (default: 53317).
    #[arg(long, global = true, default_value_t = nectarlink_core::LOCALSEND_DEFAULT_PORT)]
    pub(crate) localsend_port: u16,
    /// Loopback TCP port (`127.0.0.1:<port>`) for the USB tunnel with --as-phone.
    #[arg(long, global = true)]
    pub(crate) usb_port: Option<u16>,
    /// ADB server address (`127.0.0.1:5037`) for automatic USB tunnel and pairing.
    #[arg(long, global = true)]
    pub(crate) adb_server: Option<SocketAddr>,
    /// Log verbosity (error, warn, info, debug, trace).
    #[arg(long, global = true, default_value = "warn")]
    pub(crate) log: String,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Command {
    /// Print this device's ID and addresses.
    Id,
    /// Show a pairing code and wait for a device to pair.
    Pair,
    /// Pair with a device using its pairing link.
    Join { link: String },
    /// Pair with a nearby device by comparing a 6-digit code.
    Nearby {
        /// Device ID to pair with (omit to list devices found on the network).
        device: Option<String>,
        /// Seconds to search for devices when listing.
        #[arg(long, default_value_t = 5)]
        wait: u64,
    },
    /// List paired devices and whether they're connected.
    Devices {
        /// Seconds to wait for connections before printing.
        #[arg(long, default_value_t = 3)]
        wait: u64,
    },
    /// Ring a paired device (find my device).
    Ring {
        device: String,
        /// Stop ringing instead.
        #[arg(long)]
        off: bool,
    },
    /// Measure the round trip and speed to a paired device on the way it's
    /// connected now (about 5 seconds, at most 128 MiB each way).
    LinkTest {
        /// Paired device (omit when only one is paired).
        device: Option<String>,
        /// Test the speed through a relay or straight over the internet too:
        /// that can use mobile data.
        #[arg(long)]
        over_relay: bool,
    },
    /// Tell a device where to reach this one (when discovery is blocked).
    Connect {
        device: String,
        /// Address like 192.168.1.20:41641 (repeatable).
        #[arg(required = true)]
        addrs: Vec<SocketAddr>,
    },
    /// Unpair a device.
    Unpair { device: String },
    /// Show which features work with a paired device, and how to unlock the rest.
    Caps {
        device: String,
        /// Seconds to wait for the device to connect (0: use what's known).
        #[arg(long, default_value_t = 3)]
        wait: u64,
    },
    /// Show or change what a paired device is allowed to do.
    Toggle {
        device: String,
        /// Toggle to change, e.g. "clipboard" (omit to list them).
        name: Option<String>,
        #[arg(requires = "name")]
        state: Option<OnOff>,
    },
    /// Show a paired phone's quick settings, or change one with `toggles <device> set <id> <value>`.
    Toggles {
        device: String,
        #[command(subcommand)]
        action: Option<TogglesArg>,
    },
    /// Stay online and print events until Ctrl+C.
    Run,
    /// Keep this computer online as a NectarLink server without a screen,
    /// until Ctrl+C or `nectarlink stop`. Other commands then go through it.
    Daemon {
        /// The config file (default: $NECTARLINK_CONFIG, then
        /// <config dir>/nectarlink/node.toml).
        #[arg(long)]
        config: Option<PathBuf>,
        /// Check the config, print the settings it gives and exit.
        #[arg(long)]
        check: bool,
    },
    /// Show the running daemon: its name, folders and paired devices.
    Status,
    /// Stop the running daemon.
    Stop,
    /// Send files to a paired device and wait until they've arrived.
    Send {
        device: String,
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Ask the receiving device to open the file with its default app once it arrives.
        #[arg(long)]
        open: bool,
    },
    /// Send a voice recording with optional markers to a paired PC (use with
    /// --as-phone) and wait until it has arrived.
    Record {
        device: String,
        /// Duration in seconds when generating a test recording.
        #[arg(long, default_value_t = 3)]
        duration: u32,
        /// Existing audio file (.m4a) to send instead of generating one.
        #[arg(long)]
        file: Option<PathBuf>,
        /// Timestamped marker in milliseconds, optionally with a label:
        /// `<ms>` or `<ms>:<label>` (repeatable, e.g. `--marker 1200:Intro`).
        #[arg(long = "marker", value_name = "MS[:LABEL]")]
        markers: Vec<String>,
    },
    /// Put text, or an image with --image, on a paired device's clipboard.
    Clip {
        device: String,
        #[arg(required_unless_present = "image", conflicts_with = "image")]
        text: Option<String>,
        /// A PNG or JPEG file to put on the clipboard instead of text.
        #[arg(long)]
        image: Option<PathBuf>,
    },
    /// Dismiss a phone's notification (`run` prints the keys).
    Dismiss { device: String, key: String },
    /// Run an action of a phone's notification, or reply to it.
    Act {
        device: String,
        key: String,
        /// The action's ID (`run` prints them).
        action: String,
        /// Text to send, for a reply action.
        #[arg(long)]
        reply: Option<String>,
    },
    /// Control what plays on a paired device: play, pause, next, previous,
    /// or seek with --position.
    Media {
        device: String,
        #[arg(value_enum)]
        action: MediaCommandArg,
        /// The player (`run` prints them); default: the device's first.
        #[arg(long)]
        player: Option<String>,
        /// Where to seek to, in seconds.
        #[arg(long, required_if_eq("action", "seek"))]
        position: Option<u64>,
    },
    /// Lock a paired PC, or put it to sleep.
    Power {
        device: String,
        #[arg(value_enum)]
        action: PowerArg,
    },
    /// Wake a paired PC using its stored Wake-on-LAN addresses.
    Wake { device: String },
    /// Open a web, video, or map (`geo:`) link on a paired device.
    Open {
        device: String,
        url: String,
        /// Attach or update a playback timestamp in seconds for a video link.
        #[arg(long = "at-seconds")]
        at_seconds: Option<u32>,
    },
    /// Browse a paired phone's gallery (albums, photos, thumbnails, download),
    /// or with no arguments watch for new photos from paired phones until Ctrl+C.
    Photos {
        /// Paired phone (omit to watch for new photos from any phone).
        device: Option<String>,
        #[command(subcommand)]
        action: Option<PhotosArg>,
    },
    /// Ask a paired phone for its screen and save the video (H.264, Annex B)
    /// for `seconds`; prints what arrived.
    Mirror {
        device: String,
        out: PathBuf,
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        /// Where to reach the phone, when discovery can't (e.g. an emulator
        /// with a forwarded port).
        #[arg(long)]
        at: Vec<std::net::SocketAddr>,
        /// Also ask for the phone's sound, and save it here (WAV).
        #[arg(long)]
        sound: Option<PathBuf>,
        /// An app (package name) to show in a window of its own instead of
        /// the screen (Elevated phones; `apps` lists them).
        #[arg(long)]
        app: Option<String>,
        /// Taps while recording, one every 2 s from the first frame, each
        /// "x,y" in fractions of the screen (repeatable).
        #[arg(long)]
        tap: Vec<String>,
        /// Resize the app window ("WxH", with --app) 2 s after the first frame.
        #[arg(long)]
        resize: Option<String>,
    },
    /// Play on phone, as a phone (add --as-phone): wait for the PC's offer
    /// (its media card's Play on phone), take it, and record the stream
    /// (Annex B) to OUT for SECONDS, with its sound to --sound (WAV).
    Watch {
        device: String,
        out: PathBuf,
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        #[arg(long)]
        sound: Option<PathBuf>,
        /// How long to wait for the offer, in seconds.
        #[arg(long, default_value_t = 120)]
        wait: u64,
    },
    /// Phone as microphone, as a phone (add --as-phone): wait for the PC to
    /// ask for the microphone, then stream SECONDS of sound to it: silence,
    /// or a 16-bit mono 48 kHz WAV given with --wav.
    Mic {
        device: String,
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        #[arg(long)]
        wav: Option<PathBuf>,
        /// How long to wait for the PC to ask, in seconds.
        #[arg(long, default_value_t = 120)]
        wait: u64,
    },
    /// List the apps a paired phone can open in windows of their own.
    Apps {
        device: String,
        /// Where to reach the phone, when discovery can't.
        #[arg(long)]
        at: Vec<std::net::SocketAddr>,
    },
    /// Use a paired phone's screen: tap at x,y (fractions of the screen),
    /// swipe, scroll, press a key (back, home, recents, enter...) or type.
    Input {
        device: String,
        /// The app window's session (from `mirror --app`), or 0 for the screen.
        #[arg(long, default_value_t = 0)]
        session: u32,
        #[command(subcommand)]
        action: InputArg,
    },
    /// Control a paired PC's mouse, keyboard or presentation (use with --as-phone).
    Remote {
        device: String,
        #[command(subcommand)]
        action: RemoteArg,
    },
    /// Show a paired PC's deck pages and tiles (with live states), or press a
    /// tile with `deck <device> press <tile>`.
    Deck {
        device: String,
        #[command(subcommand)]
        action: Option<DeckArg>,
    },
    /// Browse and edit a paired phone's shared storage (`ls`, `get`, `put`,
    /// `mkdir`, `rm`, `mv`).
    Storage {
        device: String,
        /// Where to reach the phone, when discovery can't.
        #[arg(long, global = true)]
        at: Vec<std::net::SocketAddr>,
        #[command(subcommand)]
        action: StorageArg,
    },
    /// Act as a phone sharing its screen (use with --as-phone): when a PC
    /// asks, streams an H.264 file (Annex B, with access unit delimiters) in
    /// a loop at `fps`. Stays online.
    Screen {
        video: PathBuf,
        #[arg(long)]
        width: u32,
        #[arg(long)]
        height: u32,
        #[arg(long, default_value_t = 60)]
        fps: u32,
        /// Sound to share too, in a loop, with PCs that ask for it (a WAV
        /// file of 16-bit PCM).
        #[arg(long)]
        sound: Option<PathBuf>,
        /// Also offer a few sample apps to open in windows (as an Elevated
        /// phone would), each streaming the same video.
        #[arg(long)]
        apps: bool,
    },
    /// Act as a phone streaming its camera as a webcam (use with --as-phone):
    /// streams an H.264 file (Annex B, with access unit delimiters) in a loop
    /// at `fps` when a PC asks (or right away with `--to <device>`). Stays online.
    Webcam {
        video: PathBuf,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
        #[arg(long, default_value_t = 30)]
        fps: u32,
        #[arg(long, default_value = "back")]
        camera: String,
        /// Start streaming to this paired PC immediately (without waiting for
        /// the PC to request it).
        #[arg(long)]
        to: Option<String>,
    },
    /// Act as a phone with a few sample conversations (use with --as-phone),
    /// so a PC can read them and text through this client; stays online.
    Texts,
    /// Act as a phone with sample content all at once (use with
    /// --as-phone): notifications, a song playing, conversations and,
    /// with --call, a call in progress. For screenshots and trying the PC
    /// app; stays online.
    Demo {
        /// Also a call in progress.
        #[arg(long)]
        call: bool,
        /// Artwork for the song (JPEG or PNG).
        #[arg(long)]
        art: Option<PathBuf>,
        /// Number of sample gallery items to generate.
        #[arg(long, default_value_t = 12)]
        photos: usize,
        /// Number of sample messages in the main conversation.
        #[arg(long, default_value_t = 3)]
        messages: usize,
    },
    /// Act as a phone with an incoming call (use with --as-phone): PCs can
    /// answer it, then mute, use the speaker, hold, press keys or hang up,
    /// as on a phone that controls its calls. Stays online.
    IncomingCall {
        /// The caller's number.
        #[arg(default_value = "+15550144")]
        number: String,
        /// The caller's name, as in contacts.
        #[arg(long)]
        caller: Option<String>,
        /// Without the in-call controls (`call.incall`): only answer and end.
        #[arg(long)]
        basic: bool,
        /// Already answered on the phone: the call is in progress.
        #[arg(long)]
        answered: bool,
        /// A call in this app (`WhatsApp`) rather than a phone call (#434):
        /// no number, no in-call controls, and the phone doesn't offer
        /// control of its own calls.
        #[arg(long)]
        app: Option<String>,
    },
    /// A paired phone's text messages: list conversations, show one, or send.
    Sms {
        device: String,
        #[command(subcommand)]
        action: SmsArg,
    },
    /// Show calls on paired phones as this PC would; with --auto, answer,
    /// decline or silence each ringing call. Stays online until Ctrl+C.
    Calls {
        #[arg(long, value_enum)]
        auto: Option<CallArg>,
        /// With the first ringing call, run these actions in order, comma
        /// separated: answer, decline, silence, mute, unmute, speaker,
        /// earpiece, hold, unhold, up, down, a keypad key (0-9, *, #), or
        /// wait:N (seconds).
        #[arg(long)]
        script: Option<String>,
    },
    /// List a paired phone's recent calls, or call a number with `call <device> <number>`.
    Call {
        device: String,
        /// Number to call (omit to list recent calls).
        number: Option<String>,
        /// Max recent calls to list when no number is given.
        #[arg(long, default_value_t = 30)]
        limit: u32,
    },
    /// List or search a paired phone's contacts.
    Contacts {
        device: String,
        /// Search by name or number.
        query: Option<String>,
        #[arg(long, default_value_t = 0)]
        offset: u32,
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// Announce a picture as a photo just taken on this phone (use with
    /// --as-phone), then stay online to send it to PCs that ask.
    Photo {
        path: PathBuf,
        /// A JPEG preview (at most 96 KB) to show with it.
        #[arg(long)]
        preview: Option<PathBuf>,
    },
    /// Pretend to play a song and share it with paired devices, which can
    /// control it; stays online until Ctrl+C.
    Play {
        title: String,
        #[arg(long, default_value = "Test Artist")]
        artist: String,
        /// App name shown with it.
        #[arg(long, default_value = "Music")]
        app: String,
        /// Length, in seconds.
        #[arg(long, default_value_t = 215)]
        length: u64,
        /// Artwork (JPEG or PNG).
        #[arg(long)]
        art: Option<PathBuf>,
    },
    /// Show a notification on paired PCs as if this were a phone (use with
    /// --as-phone), then stay online to show what the PC does with it.
    Notify {
        #[arg(required_unless_present = "remove")]
        title: Option<String>,
        #[arg(required_unless_present = "remove")]
        text: Option<String>,
        /// App name shown with it.
        #[arg(long, default_value = "Messages")]
        app: String,
        /// Notification key (defaults to `cli|<when>`, or `cli|live` when live flags are set).
        #[arg(long)]
        key: Option<String>,
        /// Offer an inline reply.
        #[arg(long)]
        reply: bool,
        /// Don't alert (like a silent notification on the phone).
        #[arg(long)]
        silent: bool,
        /// One the phone won't let be dismissed (ongoing, or no-clear).
        #[arg(long)]
        ongoing: bool,
        /// A picture it shows (JPEG, at most 160 KiB).
        #[arg(long)]
        image: Option<PathBuf>,
        /// More notifications shown with it, each "App|Title|Text"
        /// (repeatable).
        #[arg(long)]
        also: Vec<String>,
        /// Determinate progress as `<cur>/<max>` (e.g. `42/100`).
        #[arg(long)]
        progress: Option<String>,
        /// Indeterminate progress bar.
        #[arg(long)]
        indeterminate: bool,
        /// Short status chip (up to 14 characters, e.g. `4 min`).
        #[arg(long)]
        chip: Option<String>,
        /// Multi-segment progress bar: `<l1[:#RRGGBB],l2,...>`.
        #[arg(long)]
        segments: Option<String>,
        /// Milestone points along the progress bar: `<p1[:#RRGGBB],p2,...>`.
        #[arg(long)]
        points: Option<String>,
        /// Show a live elapsed or countdown chronometer timer.
        #[arg(long)]
        chronometer: bool,
        /// Count down for `<seconds>` (sets `when = now + seconds * 1000`, `chronometer = true`, `countdown = true`).
        #[arg(long)]
        countdown: Option<u64>,
        /// Schedule in-place progress updates: `<delay-ms>:<progress>` (repeatable or comma-separated).
        #[arg(long = "update", value_delimiter = ',')]
        updates: Vec<String>,
        /// Remove the notification by `--key`, or after the last `--update`.
        #[arg(long)]
        remove: bool,
    },
    /// Watch a process by PID or run a command after `--`, show an ongoing
    /// timer on the paired phone while it runs, and alert the phone when it
    /// finishes.
    NotifyWhen {
        /// Title shown on the phone (defaults to the executable or command name).
        #[arg(long)]
        title: Option<String>,
        /// Paired phone to notify (omit to notify all paired phones).
        #[arg(long)]
        device: Option<String>,
        /// Process ID to watch, or command and arguments after `--`.
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        target: Vec<String>,
    },
    /// For AI agents: serve NectarLink over MCP on stdin and stdout, through
    /// the running app (Settings > AI agents).
    Mcp {
        /// The agent's name, as added in NectarLink.
        #[arg(long, env = "NECTARLINK_AGENT")]
        agent: String,
        /// Only three tools (search, describe, run), for clients with a tool limit.
        #[arg(long)]
        dispatch: bool,
        /// Only these toolsets (comma separated), e.g. core,messages.
        #[arg(long, value_delimiter = ',')]
        toolsets: Vec<String>,
    },
    /// For AI agents and scripts: run one action through the running app and
    /// print its JSON answer.
    Do {
        /// The action, e.g. devices.list or sms.send.
        action: String,
        /// The agent's name, as added in NectarLink.
        #[arg(long, env = "NECTARLINK_AGENT")]
        agent: String,
        /// The arguments as a JSON object.
        #[arg(long)]
        args: Option<String>,
        /// The device, by id or name.
        #[arg(long)]
        device: Option<String>,
        /// Indented output.
        #[arg(long)]
        pretty: bool,
    },
    /// For AI agents and scripts: print events as they happen, one JSON object
    /// per line, until stopped.
    Events {
        #[arg(long, env = "NECTARLINK_AGENT")]
        agent: String,
        /// Only these kinds (comma separated), e.g. notification.posted,sms.changed.
        #[arg(long, value_delimiter = ',')]
        kinds: Vec<String>,
        /// Start after this event number instead of now.
        #[arg(long)]
        since: Option<u64>,
        /// Print what's there and stop instead of following.
        #[arg(long)]
        once: bool,
    },
    /// For AI agents and scripts: list the actions this agent may use.
    Actions {
        #[arg(long, env = "NECTARLINK_AGENT")]
        agent: String,
        #[arg(long)]
        pretty: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Power {
    Basic,
    Assist,
    Elevated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum PhoneScreen {
    CenterHole,
    CornerHole,
    Notch,
    Pill,
    Plain,
}

impl PhoneScreen {
    pub(crate) fn to_shape(self) -> ScreenShape {
        match self {
            PhoneScreen::CenterHole => ScreenShape {
                v: 1,
                aspect: 0.45,
                corners: Some(ScreenCorners { tl: 0.088, tr: 0.088, br: 0.088, bl: 0.088 }),
                cutouts: vec![ScreenRect { x: 0.462, y: 0.018, w: 0.076, h: 0.0342 }],
                cutout_path: Some(
                    "M 0.5 0.018 A 0.038 0.0171 0 1 0 0.5 0.0522 A 0.038 0.0171 0 1 0 0.5 0.018 Z".into(),
                ),
            },
            PhoneScreen::CornerHole => ScreenShape {
                v: 1,
                aspect: 0.45,
                corners: Some(ScreenCorners { tl: 0.082, tr: 0.082, br: 0.082, bl: 0.082 }),
                cutouts: vec![ScreenRect { x: 0.068, y: 0.018, w: 0.076, h: 0.0342 }],
                cutout_path: Some(
                    "M 0.106 0.018 A 0.038 0.0171 0 1 0 0.106 0.0522 A 0.038 0.0171 0 1 0 0.106 0.018 Z"
                        .into(),
                ),
            },
            PhoneScreen::Notch => ScreenShape {
                v: 1,
                aspect: 0.46,
                corners: Some(ScreenCorners { tl: 0.095, tr: 0.095, br: 0.095, bl: 0.095 }),
                cutouts: vec![ScreenRect { x: 0.28, y: 0.0, w: 0.44, h: 0.038 }],
                cutout_path: Some(
                    "M 0.28 0.0 L 0.72 0.0 L 0.72 0.022 Q 0.72 0.038 0.685 0.038 L 0.315 0.038 Q 0.28 0.038 0.28 0.022 Z"
                        .into(),
                ),
            },
            PhoneScreen::Pill => ScreenShape {
                v: 1,
                aspect: 0.46,
                corners: Some(ScreenCorners { tl: 0.105, tr: 0.105, br: 0.105, bl: 0.105 }),
                cutouts: vec![ScreenRect { x: 0.36, y: 0.016, w: 0.28, h: 0.034 }],
                cutout_path: Some(
                    "M 0.397 0.016 L 0.603 0.016 A 0.037 0.017 0 0 1 0.603 0.05 L 0.397 0.05 A 0.037 0.017 0 0 1 0.397 0.016 Z"
                        .into(),
                ),
            },
            PhoneScreen::Plain => ScreenShape {
                v: 1,
                aspect: 0.45,
                corners: Some(ScreenCorners { tl: 0.072, tr: 0.072, br: 0.072, bl: 0.072 }),
                cutouts: Vec::new(),
                cutout_path: None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum PowerArg {
    Lock,
    Sleep,
    Hibernate,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum MediaCommandArg {
    Play,
    Pause,
    Next,
    Previous,
    Seek,
}

impl From<MediaCommandArg> for MediaAction {
    fn from(a: MediaCommandArg) -> Self {
        match a {
            MediaCommandArg::Play => MediaAction::Play,
            MediaCommandArg::Pause => MediaAction::Pause,
            MediaCommandArg::Next => MediaAction::Next,
            MediaCommandArg::Previous => MediaAction::Previous,
            MediaCommandArg::Seek => MediaAction::Seek,
        }
    }
}

/// Media commands from paired devices, for `play`.
pub(crate) static MEDIA_COMMANDS: std::sync::OnceLock<
    tokio::sync::mpsc::UnboundedSender<(MediaAction, Option<u64>)>,
> = std::sync::OnceLock::new();

#[derive(Debug, Subcommand)]
pub(crate) enum InputArg {
    Tap { x: f32, y: f32 },
    Swipe { x1: f32, y1: f32, x2: f32, y2: f32 },
    Scroll { x: f32, y: f32, notches: f32 },
    Key { key: String },
    Type { text: String },
}

#[derive(Debug, Subcommand)]
pub(crate) enum RemoteArg {
    /// Move the PC's mouse cursor by (dx, dy) pixels.
    Move {
        #[arg(allow_hyphen_values = true)]
        dx: f32,
        #[arg(allow_hyphen_values = true)]
        dy: f32,
    },
    /// Click, press (--down) or release (--up) a mouse button.
    Click {
        #[arg(value_enum, default_value_t = MouseButtonArg::Left)]
        button: MouseButtonArg,
        /// Press and hold the button down.
        #[arg(long, conflicts_with = "up")]
        down: bool,
        /// Release the button.
        #[arg(long, conflicts_with = "down")]
        up: bool,
    },
    /// Scroll the mouse wheel by (dx, dy) notches (positive dy scrolls down).
    Scroll {
        #[arg(allow_hyphen_values = true)]
        dx: f32,
        #[arg(allow_hyphen_values = true)]
        dy: f32,
    },
    /// Type Unicode text on the PC.
    Type { text: String },
    /// Press a named key or shortcut (enter, backspace, tab, escape, space,
    /// up, down, left, right, copy, paste, undo, ...) with optional modifiers.
    Key {
        key: String,
        #[arg(long)]
        ctrl: bool,
        #[arg(long)]
        alt: bool,
        #[arg(long)]
        shift: bool,
        #[arg(long)]
        win: bool,
    },
    /// Control a presentation on the PC (next, previous, start, stop, black).
    Slide {
        #[arg(value_enum)]
        action: SlideArg,
    },
    /// Show the laser pointer at normalized (x, y) in 0..=1, or hide it with --off.
    Laser {
        #[arg(required_unless_present = "off")]
        x: Option<f32>,
        #[arg(required_unless_present = "off")]
        y: Option<f32>,
        /// Hide the laser pointer overlay.
        #[arg(long)]
        off: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum MouseButtonArg {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum SlideArg {
    Next,
    #[value(alias = "prev")]
    Previous,
    Start,
    Stop,
    Black,
}

#[derive(Debug, Subcommand)]
pub(crate) enum SmsArg {
    /// The latest conversations.
    Threads {
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// A conversation's latest messages.
    Show {
        thread: String,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Send a text or MMS (with --image).
    Send {
        to: String,
        #[arg(default_value = "")]
        body: String,
        /// JPEG or PNG image attachment to send as MMS (repeatable, up to 3).
        #[arg(long = "image", value_name = "PATH")]
        images: Vec<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum PhotosArg {
    /// List photo and video albums on the phone.
    Albums,
    /// List photos and videos on the phone (newest first).
    List {
        /// Only items in this album ID.
        #[arg(long, allow_hyphen_values = true)]
        album: Option<String>,
        /// Only items after this one (the previous page's last), given as
        /// `<date ms>:<id>`, or `<date ms>` for items older than that.
        #[arg(long, value_parser = parse_photo_cursor)]
        before: Option<(i64, String)>,
        /// Maximum number of items to list.
        #[arg(long, default_value_t = 30)]
        limit: u32,
    },
    /// Fetch thumbnails for one or more item IDs.
    Thumbs {
        #[arg(required = true)]
        ids: Vec<String>,
        /// Directory to save `<id>.jpg` files into (default: current directory).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Download one or more full-size photos or videos into Downloads\Nectarlink.
    Get {
        #[arg(required = true)]
        ids: Vec<String>,
    },
}

/// `--before <date ms>[:<id>]` for `photos list`.
fn parse_photo_cursor(s: &str) -> std::result::Result<(i64, String), String> {
    let (date, id) = s.split_once(':').unwrap_or((s, ""));
    let date = date.parse().map_err(|_| format!("not a date in ms: {date}"))?;
    Ok((date, id.to_owned()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum CallArg {
    Answer,
    Decline,
    Silence,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum OnOff {
    On,
    Off,
}

#[derive(Debug, Subcommand)]
pub(crate) enum TogglesArg {
    /// Change one of the phone's quick settings (`dnd`, `ringer`, `flashlight`,
    /// `volume`, `brightness`, `wifi`, `bluetooth`).
    Set { id: String, value: String },
}

#[derive(Debug, Subcommand)]
pub(crate) enum DeckArg {
    /// Press a tile on the PC's deck by its ID.
    Press { tile: String },
    /// Set the PC's master speaker volume (`0..=100`).
    Volume { level: u8 },
    /// Mute (`on`) or unmute (`off`) the PC's speakers.
    Mute { state: OnOff },
}

#[derive(Debug, Subcommand)]
pub(crate) enum StorageArg {
    /// List a folder on the phone's shared storage (omit `path` for the root).
    Ls {
        #[arg(default_value = "")]
        path: String,
    },
    /// Download a file (or a byte range of a file) from the phone's storage.
    Get {
        /// Relative path on the phone (e.g. `Documents/notes.txt`).
        remote: String,
        /// Local file to write (defaults to the file's name in the current directory).
        local: Option<PathBuf>,
        /// Start byte offset (0-based).
        #[arg(long, default_value_t = 0)]
        offset: u64,
        /// Number of bytes to read (omit for until end of file).
        #[arg(long)]
        length: Option<u64>,
    },
    /// Upload a local file into the phone's shared storage.
    Put {
        /// Local file to upload.
        local: PathBuf,
        /// Destination relative path on the phone (e.g. `Download/hello.txt`).
        remote: String,
        /// Replace the file the phone has there.
        #[arg(long)]
        force: bool,
    },
    /// Create a folder (and any missing parents) on the phone's storage.
    Mkdir {
        /// Relative folder path to create.
        path: String,
    },
    /// Delete a file or folder on the phone's storage.
    Rm {
        /// Relative path to delete.
        path: String,
        /// Ask the phone to use its trash without PC confirmation (fails with
        /// `confirm_required` for non-trashed items).
        #[arg(long)]
        unconfirmed: bool,
    },
    /// Rename or move a file or folder on the phone's storage.
    #[command(visible_alias = "rename")]
    Mv {
        /// Existing relative path on the phone.
        from: String,
        /// New relative path on the phone.
        to: String,
    },
}
