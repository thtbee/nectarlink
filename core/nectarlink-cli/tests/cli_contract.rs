// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The `nectarlink` command line as people and scripts see it, pinned before
//! the CLI is split up and its `run()` is reworked.
//!
//! - Every `--help` page, found by walking the subcommands from the top, must
//!   match [`HELP`] exactly: a renamed, added or dropped subcommand, flag,
//!   value or default fails here. The top page lists the global options in
//!   full; every other page must list each of them with the same text, and
//!   one line stands for them there (naming any the page lacks).
//! - Bad input, exit statuses and the JSON errors of the agent commands must
//!   match [`ERRORS`] exactly.
//!
//! Nothing here starts a node or talks to a daemon or the app: each case
//! stops at argument parsing, at the agent commands' own checks, or at
//! `daemon --check`.
//!
//! To see what changed, set `CLI_CONTRACT_ACTUAL` to a file path: a failing
//! test writes what the CLI printed there.

use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_nectarlink");

/// Variables that change what the CLI prints or where it looks.
const CLEARED_ENV: &[&str] = &[
    "NECTARLINK_DATA_DIR",
    "NECTARLINK_AGENT",
    "NECTARLINK_AGENT_TOKEN",
    "NECTARLINK_APP_DIR",
    "NECTARLINK_CONFIG",
    "CLICOLOR",
    "CLICOLOR_FORCE",
    "NO_COLOR",
    "COLUMNS",
    "LINES",
    "RUST_BACKTRACE",
    "RUST_LIB_BACKTRACE",
    "RUST_LOG",
];

/// How long one run may take before it counts as hung.
const RUN_LIMIT: Duration = Duration::from_secs(60);

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Runs the CLI with `args` and `env` (after clearing [`CLEARED_ENV`]).
fn run(args: &[&str], env: &[(&str, &Path)]) -> Run {
    let mut cmd = Command::new(BIN);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for key in CLEARED_ENV {
        cmd.env_remove(key);
    }
    for (key, value) in env {
        cmd.env(key, value);
    }
    let mut child = cmd.spawn().expect("start nectarlink");
    let read_all = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).expect("read output");
            bytes
        })
    };
    let stdout = read_all(Box::new(child.stdout.take().expect("stdout")));
    let stderr = read_all(Box::new(child.stderr.take().expect("stderr")));
    let deadline = Instant::now() + RUN_LIMIT;
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait for nectarlink") {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("nectarlink {args:?} still running after {RUN_LIMIT:?}");
        }
        thread::sleep(Duration::from_millis(10));
    };
    let text = |bytes: Vec<u8>| normalize(&String::from_utf8(bytes).expect("UTF-8 output"));
    Run {
        code: status.code().expect("exit code"),
        stdout: text(stdout.join().expect("stdout reader")),
        stderr: text(stderr.join().expect("stderr reader")),
    }
}

/// The same text on every OS (Windows names the program `nectarlink.exe`),
/// without the spaces clap leaves at the end of some lines.
fn normalize(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace("nectarlink.exe", "nectarlink");
    let mut out: String = text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Compares a transcript with its golden copy, showing the first line that
/// differs (and writing the whole transcript when asked to).
fn assert_transcript(what: &str, expected: &str, actual: &str) {
    if expected == actual {
        return;
    }
    if let Some(path) = std::env::var_os("CLI_CONTRACT_ACTUAL") {
        let path = Path::new(&path).with_extension(format!("{what}.txt"));
        std::fs::write(&path, actual).expect("write the actual transcript");
        eprintln!("wrote the actual {what} transcript to {}", path.display());
    }
    let (expected_lines, actual_lines): (Vec<_>, Vec<_>) =
        (expected.lines().collect(), actual.lines().collect());
    let at = expected_lines
        .iter()
        .zip(&actual_lines)
        .position(|(e, a)| e != a)
        .unwrap_or_else(|| expected_lines.len().min(actual_lines.len()));
    let context = |lines: &[&str]| lines[at.saturating_sub(3)..(at + 3).min(lines.len())].join("\n");
    panic!(
        "the {what} transcript changed at line {}\n--- expected\n{}\n--- actual\n{}",
        at + 1,
        context(&expected_lines),
        context(&actual_lines)
    );
}

// ---- Help ----

/// The subcommands a help page lists, in order (without `help`).
fn subcommands(page: &str) -> Vec<String> {
    page.lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.strip_prefix("  "))
        .filter(|line| !line.starts_with(' '))
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(String::from)
        .collect()
}

/// The lines of a page's `Options:` section: up to the next line that isn't
/// indented (blank lines included).
fn options_section(page: &str) -> impl Iterator<Item = &str> {
    page.lines()
        .skip_while(|line| *line != "Options:")
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with(' '))
}

/// Whether a line of the `Options:` section starts an entry (a flag's line)
/// rather than continuing one (its description, or a blank line).
fn starts_entry(line: &str) -> bool {
    !line.is_empty() && !line.starts_with("          ")
}

/// The entries of a page's `Options:` section: each is a flag's line and
/// the lines under it.
fn option_entries(page: &str) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    for line in options_section(page) {
        match entries.last_mut() {
            Some(entry) if !starts_entry(line) => {
                entry.push('\n');
                entry.push_str(line);
            }
            _ => entries.push(line.to_owned()),
        }
    }
    entries
}

/// The options every subcommand takes: the top page's, less `--help` and
/// `--version`.
fn global_options(top: &str) -> Vec<String> {
    option_entries(top)
        .into_iter()
        .filter(|entry| !entry.starts_with("  -h, --help") && !entry.starts_with("  -V, --version"))
        .collect()
}

/// A subcommand's page with the global options taken out, once it is shown
/// to list each of them exactly as the top page does. One line marks where
/// they were, naming any the page lacks (a subcommand's own argument of the
/// same name hides a global one).
fn fold_global_options(args: &[&str], page: &str, globals: &[String]) -> String {
    let entries = option_entries(page);
    let mut missing = Vec::new();
    for global in globals {
        let found = entries.iter().filter(|entry| *entry == global).count();
        assert!(found <= 1, "nectarlink {}: global option listed {found} times:\n{global}", args.join(" "));
        if found == 0 {
            missing.push(global.lines().next().unwrap_or_default().trim());
        }
    }
    let mark = match missing.as_slice() {
        [] => GLOBAL_OPTIONS_MARK.to_owned(),
        missing => format!("{GLOBAL_OPTIONS_MARK} except: {}", missing.join(", ")),
    };
    let mut folded = String::new();
    let mut in_options = false;
    let mut skipping = false;
    for line in page.lines() {
        if in_options && !line.is_empty() && !line.starts_with(' ') {
            in_options = false;
        }
        if in_options {
            if starts_entry(line) {
                skipping = globals.iter().any(|global| global.lines().next() == Some(line));
            }
            if skipping {
                continue;
            }
        }
        folded.push_str(line);
        folded.push('\n');
        if line == "Options:" {
            in_options = true;
            folded.push_str(&mark);
            folded.push('\n');
        }
    }
    folded
}

/// Stands for the global options on every page but the top one.
const GLOBAL_OPTIONS_MARK: &str = "  [the global options, as on the top page]";

/// `--help` of `path` and of every subcommand under it, depth first.
fn walk_help(path: &[String], globals: &[String], out: &mut String) {
    let mut args: Vec<&str> = path.iter().map(String::as_str).collect();
    args.push("--help");
    let page = run(&args, &[]);
    assert_eq!((page.code, page.stderr.as_str()), (0, ""), "nectarlink {}", args.join(" "));
    out.push_str(&format!("==> nectarlink {} <==\n", args.join(" ")));
    if path.is_empty() {
        out.push_str(&page.stdout);
    } else {
        out.push_str(&fold_global_options(&args, &page.stdout, globals));
    }
    out.push('\n');
    for sub in subcommands(&page.stdout) {
        let mut next = path.to_vec();
        next.push(sub);
        walk_help(&next, globals, out);
    }
}

#[test]
fn every_help_page_is_unchanged() {
    let globals = global_options(&run(&["--help"], &[]).stdout);
    assert!(globals.len() >= 19, "only {} global options", globals.len());
    let mut actual = String::new();
    walk_help(&[], &globals, &mut actual);
    assert_transcript("help", HELP, &actual);
}

#[test]
fn the_walk_reaches_nested_subcommands() {
    let top = run(&["--help"], &[]);
    let top_level = subcommands(&top.stdout);
    assert!(top_level.len() > 40, "only {} subcommands at the top: {top_level:?}", top_level.len());
    for nested in ["toggles", "photos", "storage", "deck", "remote", "sms"] {
        assert!(top_level.iter().any(|s| s == nested), "no {nested} subcommand");
        let page = run(&[nested, "--help"], &[]);
        assert!(!subcommands(&page.stdout).is_empty(), "{nested} lists no subcommands");
    }
}

#[test]
fn version_is_the_package_version() {
    let out = run(&["--version"], &[]);
    assert_eq!((out.code, out.stderr.as_str()), (0, ""));
    assert_eq!(out.stdout, format!("nectarlink {}\n", env!("CARGO_PKG_VERSION")));
}

// ---- Bad input, exit statuses and JSON errors ----

/// What an agent command's app folder holds.
#[derive(Clone, Copy)]
enum App {
    /// Nothing: the app isn't running.
    None,
    /// `agents/server.json` with this content.
    Server(&'static str),
    /// A listening app and a token for the agent `tester`.
    Listening,
}

struct Case {
    args: &'static [&'static str],
    app: Option<App>,
    /// A `daemon --check` config file with this content, named by `--config`.
    config: Option<&'static str>,
}

const fn parse(args: &'static [&'static str]) -> Case {
    Case { args, app: None, config: None }
}

const fn agent(args: &'static [&'static str], app: App) -> Case {
    Case { args, app: Some(app), config: None }
}

const CASES: &[Case] = &[
    // Argument parsing (clap): exit status 2, a message on stderr.
    parse(&[]),
    parse(&["frobnicate"]),
    parse(&["--port", "notanumber", "id"]),
    parse(&["--battery", "101", "id"]),
    parse(&["--power", "assist", "id"]),
    parse(&["--as-phone", "--power", "superuser", "id"]),
    parse(&["--charging", "id"]),
    parse(&["--adb-server", "localhost", "id"]),
    parse(&["id", "extra"]),
    parse(&["join"]),
    parse(&["connect", "phone"]),
    parse(&["connect", "phone", "not-an-address"]),
    parse(&["send", "phone"]),
    parse(&["clip", "phone"]),
    parse(&["clip", "phone", "hello", "--image", "picture.png"]),
    parse(&["media", "phone", "seek"]),
    parse(&["media", "phone", "rewind"]),
    parse(&["power", "pc", "reboot"]),
    parse(&["toggle", "phone", "clipboard", "maybe"]),
    parse(&["toggles"]),
    parse(&["nearby", "--wait", "-1"]),
    parse(&["do", "devices.list"]),
    parse(&["actions"]),
    parse(&["mcp"]),
    // `help` and `--help` succeed.
    parse(&["help", "send"]),
    // The agent commands: one JSON answer on stdout, its code in the exit status.
    agent(&["do", "devices.list", "--agent", "tester"], App::None),
    agent(&["do", "devices.list", "--agent", "tester", "--pretty"], App::None),
    agent(&["actions", "--agent", "tester"], App::None),
    agent(&["do", "devices.list", "--agent", "tester"], App::Server(r#"{"access":"off"}"#)),
    agent(&["do", "devices.list", "--agent", "tester"], App::Server(r#"{"error":"port in use"}"#)),
    agent(&["do", "devices.list", "--agent", "nobody"], App::Server(r#"{"port":9}"#)),
    agent(&["do", "devices.list", "--agent", "bad name!"], App::Server(r#"{"port":9}"#)),
    agent(&["do", "devices.list", "--agent", "tester", "--args", "[1]"], App::Listening),
    agent(&["do", "devices.list", "--agent", "tester", "--args", "not json"], App::Listening),
    // A config error before the daemon starts: exit status 1, `Error: ...`.
    Case { args: &["daemon", "--check"], app: None, config: Some("name = \"\"\n") },
    Case { args: &["daemon", "--check"], app: None, config: Some("[clipboard]\nreceive = \"command\"\n") },
];

/// The JSON error every agent command prints when it fails.
fn assert_error_shape(case: &[&str], reply: &Value, code: i32) {
    let top: Vec<&str> = reply.as_object().expect("an object").keys().map(String::as_str).collect();
    assert_eq!(top, ["error", "ok"], "{case:?}");
    assert_eq!(reply["ok"], Value::Bool(false), "{case:?}");
    let error = reply["error"].as_object().expect("error is an object");
    for key in error.keys() {
        assert!(["code", "message", "retryable", "user_action"].contains(&key.as_str()), "{case:?}: {key}");
    }
    let name = error["code"].as_str().expect("error.code is a string");
    assert!(error.get("message").is_some_and(Value::is_string), "{case:?}: error.message");
    let expected_code = match name {
        "INVALID_ARGUMENTS" => 2,
        "APP_NOT_RUNNING" | "AGENT_ACCESS_OFF" | "APP_NOT_READY" => 3,
        "UNAUTHENTICATED" => 4,
        other => panic!("{case:?}: unexpected error code {other}"),
    };
    assert_eq!(code, expected_code, "{case:?}: exit status for {name}");
    if name != "INVALID_ARGUMENTS" {
        assert!(error.get("retryable").is_some_and(Value::is_boolean), "{case:?}: error.retryable");
    }
}

fn run_case(case: &Case, out: &mut String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut args: Vec<&str> = case.args.to_vec();
    let config = dir.path().join("node.toml");
    if let Some(text) = case.config {
        std::fs::write(&config, text).expect("write config");
        args.extend(["--config", config.to_str().expect("UTF-8 temp path")]);
    }
    let app_dir = dir.path().join("app");
    let mut env: Vec<(&str, &Path)> = Vec::new();
    if let Some(app) = case.app {
        let agents = app_dir.join("agents");
        std::fs::create_dir_all(&agents).expect("agents dir");
        let server = match app {
            App::None => None,
            App::Server(json) => Some(json),
            App::Listening => {
                std::fs::write(agents.join("tester.token"), "fixture-token\n").expect("token");
                Some(r#"{"port":9}"#)
            }
        };
        if let Some(json) = server {
            std::fs::write(agents.join("server.json"), json).expect("server.json");
        }
        env.push(("NECTARLINK_APP_DIR", &app_dir));
    }
    let result = run(&args, &env);
    if case.app.is_some() {
        let reply: Value = serde_json::from_str(&result.stdout).expect("one JSON answer");
        assert_error_shape(case.args, &reply, result.code);
        assert_eq!(result.stderr, "", "{:?}", case.args);
    }
    let shown: Vec<&str> =
        case.args.iter().copied().chain(case.config.map(|_| "--config <node.toml>")).collect();
    out.push_str(&format!("==> nectarlink {} <==\n", shown.join(" ")));
    if let Some(text) = case.config {
        out.push_str(&format!("[node.toml]\n{text}"));
    }
    if let Some(app) = case.app {
        out.push_str(&match app {
            App::None => "[app folder: empty]\n".to_owned(),
            App::Server(json) => format!("[app folder: agents/server.json = {json}]\n"),
            App::Listening => "[app folder: listening, token for tester]\n".to_owned(),
        });
    }
    out.push_str(&format!(
        "[exit {}]\n--- stdout\n{}--- stderr\n{}\n",
        result.code, result.stdout, result.stderr
    ));
}

#[test]
fn bad_input_exit_statuses_and_json_errors_are_unchanged() {
    let mut actual = String::new();
    for case in CASES {
        run_case(case, &mut actual);
    }
    assert_transcript("errors", ERRORS, &actual);
}

// ---- Golden transcripts ----

const HELP: &str = r##"==> nectarlink --help <==
NectarLink command-line client

Usage: nectarlink [OPTIONS] <COMMAND>

Commands:
  id             Print this device's ID and addresses
  pair           Show a pairing code and wait for a device to pair
  join           Pair with a device using its pairing link
  nearby         Pair with a nearby device by comparing a 6-digit code
  devices        List paired devices and whether they're connected
  ring           Ring a paired device (find my device)
  link-test      Measure the round trip and speed to a paired device on the way it's connected now (about 5 seconds, at most 128 MiB each way)
  connect        Tell a device where to reach this one (when discovery is blocked)
  unpair         Unpair a device
  caps           Show which features work with a paired device, and how to unlock the rest
  toggle         Show or change what a paired device is allowed to do
  toggles        Show a paired phone's quick settings, or change one with `toggles <device> set <id> <value>`
  run            Stay online and print events until Ctrl+C
  daemon         Keep this computer online as a NectarLink server without a screen, until Ctrl+C or `nectarlink stop`. Other commands then go through it
  status         Show the running daemon: its name, folders and paired devices
  stop           Stop the running daemon
  send           Send files to a paired device and wait until they've arrived
  record         Send a voice recording with optional markers to a paired PC (use with --as-phone) and wait until it has arrived
  clip           Put text, or an image with --image, on a paired device's clipboard
  dismiss        Dismiss a phone's notification (`run` prints the keys)
  act            Run an action of a phone's notification, or reply to it
  media          Control what plays on a paired device: play, pause, next, previous, or seek with --position
  power          Lock a paired PC, or put it to sleep
  wake           Wake a paired PC using its stored Wake-on-LAN addresses
  open           Open a web, video, or map (`geo:`) link on a paired device
  photos         Browse a paired phone's gallery (albums, photos, thumbnails, download), or with no arguments watch for new photos from paired phones until Ctrl+C
  mirror         Ask a paired phone for its screen and save the video (H.264, Annex B) for `seconds`; prints what arrived
  watch          Play on phone, as a phone (add --as-phone): wait for the PC's offer (its media card's Play on phone), take it, and record the stream (Annex B) to OUT for SECONDS, with its sound to --sound (WAV)
  mic            Phone as microphone, as a phone (add --as-phone): wait for the PC to ask for the microphone, then stream SECONDS of sound to it: silence, or a 16-bit mono 48 kHz WAV given with --wav
  apps           List the apps a paired phone can open in windows of their own
  input          Use a paired phone's screen: tap at x,y (fractions of the screen), swipe, scroll, press a key (back, home, recents, enter...) or type
  remote         Control a paired PC's mouse, keyboard or presentation (use with --as-phone)
  deck           Show a paired PC's deck pages and tiles (with live states), or press a tile with `deck <device> press <tile>`
  storage        Browse and edit a paired phone's shared storage (`ls`, `get`, `put`, `mkdir`, `rm`, `mv`)
  screen         Act as a phone sharing its screen (use with --as-phone): when a PC asks, streams an H.264 file (Annex B, with access unit delimiters) in a loop at `fps`. Stays online
  webcam         Act as a phone streaming its camera as a webcam (use with --as-phone): streams an H.264 file (Annex B, with access unit delimiters) in a loop at `fps` when a PC asks (or right away with `--to <device>`). Stays online
  texts          Act as a phone with a few sample conversations (use with --as-phone), so a PC can read them and text through this client; stays online
  demo           Act as a phone with sample content all at once (use with --as-phone): notifications, a song playing, conversations and, with --call, a call in progress. For screenshots and trying the PC app; stays online
  incoming-call  Act as a phone with an incoming call (use with --as-phone): PCs can answer it, then mute, use the speaker, hold, press keys or hang up, as on a phone that controls its calls. Stays online
  sms            A paired phone's text messages: list conversations, show one, or send
  calls          Show calls on paired phones as this PC would; with --auto, answer, decline or silence each ringing call. Stays online until Ctrl+C
  call           List a paired phone's recent calls, or call a number with `call <device> <number>`
  contacts       List or search a paired phone's contacts
  photo          Announce a picture as a photo just taken on this phone (use with --as-phone), then stay online to send it to PCs that ask
  play           Pretend to play a song and share it with paired devices, which can control it; stays online until Ctrl+C
  notify         Show a notification on paired PCs as if this were a phone (use with --as-phone), then stay online to show what the PC does with it
  notify-when    Watch a process by PID or run a command after `--`, show an ongoing timer on the paired phone while it runs, and alert the phone when it finishes
  mcp            For AI agents: serve NectarLink over MCP on stdin and stdout, through the running app (Settings > AI agents)
  do             For AI agents and scripts: run one action through the running app and print its JSON answer
  events         For AI agents and scripts: print events as they happen, one JSON object per line, until stopped
  actions        For AI agents and scripts: list the actions this agent may use
  help           Print this message or the help of the given subcommand(s)

Options:
      --data-dir <DATA_DIR>
          Where this client keeps its identity and paired devices [env: NECTARLINK_DATA_DIR=]
      --downloads-dir <DOWNLOADS_DIR>
          Where received files and recordings are saved
      --name <NAME>
          Name announced to other devices (defaults to the computer name)
      --port <PORT>
          Fixed UDP port to listen on (default: any) [default: 0]
      --no-lan
          Disable discovery on the local network (mDNS)
      --away
          Allow connections through relay servers when away from home
      --as-phone
          Announce this client as an Android phone, to test a PC without one
      --power <POWER>
          Power level to announce with --as-phone [default: basic] [possible values: basic, assist, elevated]
      --screen <SCREEN>
          Front-screen geometry to announce with --as-phone [possible values: center-hole, corner-hole, notch, pill, plain]
      --accent <HEX>
          Material You seed color (#RRGGBB or RRGGBB) to announce in DeviceInfo
      --battery <BATTERY>
          Battery level (0 to 100) to report, to test a PC without a phone
      --charging
          Report the battery as charging (with --battery)
      --full-in <FULL_IN>
          Estimated minutes until full when charging (with --charging)
      --offer <CAPABILITY>
          Extra capability to announce, e.g. clip.read.auto (repeatable)
      --storage-root <STORAGE_ROOT>
          Directory to serve as phone storage with --as-phone (defaults to a generated sample folder tree in the data directory)
      --localsend
          Enable LocalSend v2.1 compatibility (UDP multicast 224.0.0.167:53317 and HTTP/HTTPS server)
      --localsend-port <LOCALSEND_PORT>
          TCP/UDP port for LocalSend v2.1 (default: 53317) [default: 53317]
      --usb-port <USB_PORT>
          Loopback TCP port (`127.0.0.1:<port>`) for the USB tunnel with --as-phone
      --adb-server <ADB_SERVER>
          ADB server address (`127.0.0.1:5037`) for automatic USB tunnel and pairing
      --log <LOG>
          Log verbosity (error, warn, info, debug, trace) [default: warn]
  -h, --help
          Print help
  -V, --version
          Print version

==> nectarlink id --help <==
Print this device's ID and addresses

Usage: nectarlink id [OPTIONS]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink pair --help <==
Show a pairing code and wait for a device to pair

Usage: nectarlink pair [OPTIONS]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink join --help <==
Pair with a device using its pairing link

Usage: nectarlink join [OPTIONS] <LINK>

Arguments:
  <LINK>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink nearby --help <==
Pair with a nearby device by comparing a 6-digit code

Usage: nectarlink nearby [OPTIONS] [DEVICE]

Arguments:
  [DEVICE]  Device ID to pair with (omit to list devices found on the network)

Options:
  [the global options, as on the top page]
      --wait <WAIT>
          Seconds to search for devices when listing [default: 5]
  -h, --help
          Print help

==> nectarlink devices --help <==
List paired devices and whether they're connected

Usage: nectarlink devices [OPTIONS]

Options:
  [the global options, as on the top page]
      --wait <WAIT>
          Seconds to wait for connections before printing [default: 3]
  -h, --help
          Print help

==> nectarlink ring --help <==
Ring a paired device (find my device)

Usage: nectarlink ring [OPTIONS] <DEVICE>

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
      --off
          Stop ringing instead
  -h, --help
          Print help

==> nectarlink link-test --help <==
Measure the round trip and speed to a paired device on the way it's connected now (about 5 seconds, at most 128 MiB each way)

Usage: nectarlink link-test [OPTIONS] [DEVICE]

Arguments:
  [DEVICE]  Paired device (omit when only one is paired)

Options:
  [the global options, as on the top page]
      --over-relay
          Test the speed through a relay or straight over the internet too: that can use mobile data
  -h, --help
          Print help

==> nectarlink connect --help <==
Tell a device where to reach this one (when discovery is blocked)

Usage: nectarlink connect [OPTIONS] <DEVICE> <ADDRS>...

Arguments:
  <DEVICE>
  <ADDRS>...  Address like 192.168.1.20:41641 (repeatable)

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink unpair --help <==
Unpair a device

Usage: nectarlink unpair [OPTIONS] <DEVICE>

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink caps --help <==
Show which features work with a paired device, and how to unlock the rest

Usage: nectarlink caps [OPTIONS] <DEVICE>

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
      --wait <WAIT>
          Seconds to wait for the device to connect (0: use what's known) [default: 3]
  -h, --help
          Print help

==> nectarlink toggle --help <==
Show or change what a paired device is allowed to do

Usage: nectarlink toggle [OPTIONS] <DEVICE> [NAME] [STATE]

Arguments:
  <DEVICE>
  [NAME]    Toggle to change, e.g. "clipboard" (omit to list them)
  [STATE]   [possible values: on, off]

Options:
  [the global options, as on the top page] except: --name <NAME>
  -h, --help
          Print help

==> nectarlink toggles --help <==
Show a paired phone's quick settings, or change one with `toggles <device> set <id> <value>`

Usage: nectarlink toggles [OPTIONS] <DEVICE> [COMMAND]

Commands:
  set   Change one of the phone's quick settings (`dnd`, `ringer`, `flashlight`, `volume`, `brightness`, `wifi`, `bluetooth`)
  help  Print this message or the help of the given subcommand(s)

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink toggles set --help <==
Change one of the phone's quick settings (`dnd`, `ringer`, `flashlight`, `volume`, `brightness`, `wifi`, `bluetooth`)

Usage: nectarlink toggles <DEVICE> set [OPTIONS] <ID> <VALUE>

Arguments:
  <ID>
  <VALUE>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink run --help <==
Stay online and print events until Ctrl+C

Usage: nectarlink run [OPTIONS]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink daemon --help <==
Keep this computer online as a NectarLink server without a screen, until Ctrl+C or `nectarlink stop`. Other commands then go through it

Usage: nectarlink daemon [OPTIONS]

Options:
  [the global options, as on the top page]
      --config <CONFIG>
          The config file (default: $NECTARLINK_CONFIG, then <config dir>/nectarlink/node.toml)
      --check
          Check the config, print the settings it gives and exit
  -h, --help
          Print help

==> nectarlink status --help <==
Show the running daemon: its name, folders and paired devices

Usage: nectarlink status [OPTIONS]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink stop --help <==
Stop the running daemon

Usage: nectarlink stop [OPTIONS]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink send --help <==
Send files to a paired device and wait until they've arrived

Usage: nectarlink send [OPTIONS] <DEVICE> <FILES>...

Arguments:
  <DEVICE>
  <FILES>...

Options:
  [the global options, as on the top page]
      --open
          Ask the receiving device to open the file with its default app once it arrives
  -h, --help
          Print help

==> nectarlink record --help <==
Send a voice recording with optional markers to a paired PC (use with --as-phone) and wait until it has arrived

Usage: nectarlink record [OPTIONS] <DEVICE>

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
      --duration <DURATION>
          Duration in seconds when generating a test recording [default: 3]
      --file <FILE>
          Existing audio file (.m4a) to send instead of generating one
      --marker <MS[:LABEL]>
          Timestamped marker in milliseconds, optionally with a label: `<ms>` or `<ms>:<label>` (repeatable, e.g. `--marker 1200:Intro`)
  -h, --help
          Print help

==> nectarlink clip --help <==
Put text, or an image with --image, on a paired device's clipboard

Usage: nectarlink clip [OPTIONS] <DEVICE> [TEXT]

Arguments:
  <DEVICE>
  [TEXT]

Options:
  [the global options, as on the top page]
      --image <IMAGE>
          A PNG or JPEG file to put on the clipboard instead of text
  -h, --help
          Print help

==> nectarlink dismiss --help <==
Dismiss a phone's notification (`run` prints the keys)

Usage: nectarlink dismiss [OPTIONS] <DEVICE> <KEY>

Arguments:
  <DEVICE>
  <KEY>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink act --help <==
Run an action of a phone's notification, or reply to it

Usage: nectarlink act [OPTIONS] <DEVICE> <KEY> <ACTION>

Arguments:
  <DEVICE>
  <KEY>
  <ACTION>  The action's ID (`run` prints them)

Options:
  [the global options, as on the top page]
      --reply <REPLY>
          Text to send, for a reply action
  -h, --help
          Print help

==> nectarlink media --help <==
Control what plays on a paired device: play, pause, next, previous, or seek with --position

Usage: nectarlink media [OPTIONS] <DEVICE> <ACTION>

Arguments:
  <DEVICE>
  <ACTION>  [possible values: play, pause, next, previous, seek]

Options:
  [the global options, as on the top page]
      --player <PLAYER>
          The player (`run` prints them); default: the device's first
      --position <POSITION>
          Where to seek to, in seconds
  -h, --help
          Print help

==> nectarlink power --help <==
Lock a paired PC, or put it to sleep

Usage: nectarlink power [OPTIONS] <DEVICE> <ACTION>

Arguments:
  <DEVICE>
  <ACTION>  [possible values: lock, sleep, hibernate, shutdown]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink wake --help <==
Wake a paired PC using its stored Wake-on-LAN addresses

Usage: nectarlink wake [OPTIONS] <DEVICE>

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink open --help <==
Open a web, video, or map (`geo:`) link on a paired device

Usage: nectarlink open [OPTIONS] <DEVICE> <URL>

Arguments:
  <DEVICE>
  <URL>

Options:
  [the global options, as on the top page]
      --at-seconds <AT_SECONDS>
          Attach or update a playback timestamp in seconds for a video link
  -h, --help
          Print help

==> nectarlink photos --help <==
Browse a paired phone's gallery (albums, photos, thumbnails, download), or with no arguments watch for new photos from paired phones until Ctrl+C

Usage: nectarlink photos [OPTIONS] [DEVICE] [COMMAND]

Commands:
  albums  List photo and video albums on the phone
  list    List photos and videos on the phone (newest first)
  thumbs  Fetch thumbnails for one or more item IDs
  get     Download one or more full-size photos or videos into Downloads\Nectarlink
  help    Print this message or the help of the given subcommand(s)

Arguments:
  [DEVICE]  Paired phone (omit to watch for new photos from any phone)

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink photos albums --help <==
List photo and video albums on the phone

Usage: nectarlink photos albums [OPTIONS]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink photos list --help <==
List photos and videos on the phone (newest first)

Usage: nectarlink photos list [OPTIONS]

Options:
  [the global options, as on the top page]
      --album <ALBUM>
          Only items in this album ID
      --before <BEFORE>
          Only items after this one (the previous page's last), given as `<date ms>:<id>`, or `<date ms>` for items older than that
      --limit <LIMIT>
          Maximum number of items to list [default: 30]
  -h, --help
          Print help

==> nectarlink photos thumbs --help <==
Fetch thumbnails for one or more item IDs

Usage: nectarlink photos thumbs [OPTIONS] <IDS>...

Arguments:
  <IDS>...

Options:
  [the global options, as on the top page]
      --out <OUT>
          Directory to save `<id>.jpg` files into (default: current directory)
  -h, --help
          Print help

==> nectarlink photos get --help <==
Download one or more full-size photos or videos into Downloads\Nectarlink

Usage: nectarlink photos get [OPTIONS] <IDS>...

Arguments:
  <IDS>...

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink mirror --help <==
Ask a paired phone for its screen and save the video (H.264, Annex B) for `seconds`; prints what arrived

Usage: nectarlink mirror [OPTIONS] <DEVICE> <OUT>

Arguments:
  <DEVICE>
  <OUT>

Options:
  [the global options, as on the top page]
      --seconds <SECONDS>
          [default: 10]
      --at <AT>
          Where to reach the phone, when discovery can't (e.g. an emulator with a forwarded port)
      --sound <SOUND>
          Also ask for the phone's sound, and save it here (WAV)
      --app <APP>
          An app (package name) to show in a window of its own instead of the screen (Elevated phones; `apps` lists them)
      --tap <TAP>
          Taps while recording, one every 2 s from the first frame, each "x,y" in fractions of the screen (repeatable)
      --resize <RESIZE>
          Resize the app window ("WxH", with --app) 2 s after the first frame
  -h, --help
          Print help

==> nectarlink watch --help <==
Play on phone, as a phone (add --as-phone): wait for the PC's offer (its media card's Play on phone), take it, and record the stream (Annex B) to OUT for SECONDS, with its sound to --sound (WAV)

Usage: nectarlink watch [OPTIONS] <DEVICE> <OUT>

Arguments:
  <DEVICE>
  <OUT>

Options:
  [the global options, as on the top page]
      --seconds <SECONDS>
          [default: 10]
      --sound <SOUND>

      --wait <WAIT>
          How long to wait for the offer, in seconds [default: 120]
  -h, --help
          Print help

==> nectarlink mic --help <==
Phone as microphone, as a phone (add --as-phone): wait for the PC to ask for the microphone, then stream SECONDS of sound to it: silence, or a 16-bit mono 48 kHz WAV given with --wav

Usage: nectarlink mic [OPTIONS] <DEVICE>

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
      --seconds <SECONDS>
          [default: 10]
      --wav <WAV>

      --wait <WAIT>
          How long to wait for the PC to ask, in seconds [default: 120]
  -h, --help
          Print help

==> nectarlink apps --help <==
List the apps a paired phone can open in windows of their own

Usage: nectarlink apps [OPTIONS] <DEVICE>

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
      --at <AT>
          Where to reach the phone, when discovery can't
  -h, --help
          Print help

==> nectarlink input --help <==
Use a paired phone's screen: tap at x,y (fractions of the screen), swipe, scroll, press a key (back, home, recents, enter...) or type

Usage: nectarlink input [OPTIONS] <DEVICE> <COMMAND>

Commands:
  tap
  swipe
  scroll
  key
  type
  help    Print this message or the help of the given subcommand(s)

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
      --session <SESSION>
          The app window's session (from `mirror --app`), or 0 for the screen [default: 0]
  -h, --help
          Print help

==> nectarlink input tap --help <==
Usage: nectarlink input <DEVICE> tap [OPTIONS] <X> <Y>

Arguments:
  <X>
  <Y>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink input swipe --help <==
Usage: nectarlink input <DEVICE> swipe [OPTIONS] <X1> <Y1> <X2> <Y2>

Arguments:
  <X1>
  <Y1>
  <X2>
  <Y2>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink input scroll --help <==
Usage: nectarlink input <DEVICE> scroll [OPTIONS] <X> <Y> <NOTCHES>

Arguments:
  <X>
  <Y>
  <NOTCHES>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink input key --help <==
Usage: nectarlink input <DEVICE> key [OPTIONS] <KEY>

Arguments:
  <KEY>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink input type --help <==
Usage: nectarlink input <DEVICE> type [OPTIONS] <TEXT>

Arguments:
  <TEXT>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink remote --help <==
Control a paired PC's mouse, keyboard or presentation (use with --as-phone)

Usage: nectarlink remote [OPTIONS] <DEVICE> <COMMAND>

Commands:
  move    Move the PC's mouse cursor by (dx, dy) pixels
  click   Click, press (--down) or release (--up) a mouse button
  scroll  Scroll the mouse wheel by (dx, dy) notches (positive dy scrolls down)
  type    Type Unicode text on the PC
  key     Press a named key or shortcut (enter, backspace, tab, escape, space, up, down, left, right, copy, paste, undo, ...) with optional modifiers
  slide   Control a presentation on the PC (next, previous, start, stop, black)
  laser   Show the laser pointer at normalized (x, y) in 0..=1, or hide it with --off
  help    Print this message or the help of the given subcommand(s)

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink remote move --help <==
Move the PC's mouse cursor by (dx, dy) pixels

Usage: nectarlink remote <DEVICE> move [OPTIONS] <DX> <DY>

Arguments:
  <DX>
  <DY>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink remote click --help <==
Click, press (--down) or release (--up) a mouse button

Usage: nectarlink remote <DEVICE> click [OPTIONS] [BUTTON]

Arguments:
  [BUTTON]  [default: left] [possible values: left, right, middle]

Options:
  [the global options, as on the top page]
      --down
          Press and hold the button down
      --up
          Release the button
  -h, --help
          Print help

==> nectarlink remote scroll --help <==
Scroll the mouse wheel by (dx, dy) notches (positive dy scrolls down)

Usage: nectarlink remote <DEVICE> scroll [OPTIONS] <DX> <DY>

Arguments:
  <DX>
  <DY>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink remote type --help <==
Type Unicode text on the PC

Usage: nectarlink remote <DEVICE> type [OPTIONS] <TEXT>

Arguments:
  <TEXT>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink remote key --help <==
Press a named key or shortcut (enter, backspace, tab, escape, space, up, down, left, right, copy, paste, undo, ...) with optional modifiers

Usage: nectarlink remote <DEVICE> key [OPTIONS] <KEY>

Arguments:
  <KEY>

Options:
  [the global options, as on the top page]
      --ctrl

      --alt

      --shift

      --win

  -h, --help
          Print help

==> nectarlink remote slide --help <==
Control a presentation on the PC (next, previous, start, stop, black)

Usage: nectarlink remote <DEVICE> slide [OPTIONS] <ACTION>

Arguments:
  <ACTION>  [possible values: next, previous, start, stop, black]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink remote laser --help <==
Show the laser pointer at normalized (x, y) in 0..=1, or hide it with --off

Usage: nectarlink remote <DEVICE> laser [OPTIONS] [X] [Y]

Arguments:
  [X]
  [Y]

Options:
  [the global options, as on the top page]
      --off
          Hide the laser pointer overlay
  -h, --help
          Print help

==> nectarlink deck --help <==
Show a paired PC's deck pages and tiles (with live states), or press a tile with `deck <device> press <tile>`

Usage: nectarlink deck [OPTIONS] <DEVICE> [COMMAND]

Commands:
  press   Press a tile on the PC's deck by its ID
  volume  Set the PC's master speaker volume (`0..=100`)
  mute    Mute (`on`) or unmute (`off`) the PC's speakers
  help    Print this message or the help of the given subcommand(s)

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink deck press --help <==
Press a tile on the PC's deck by its ID

Usage: nectarlink deck <DEVICE> press [OPTIONS] <TILE>

Arguments:
  <TILE>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink deck volume --help <==
Set the PC's master speaker volume (`0..=100`)

Usage: nectarlink deck <DEVICE> volume [OPTIONS] <LEVEL>

Arguments:
  <LEVEL>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink deck mute --help <==
Mute (`on`) or unmute (`off`) the PC's speakers

Usage: nectarlink deck <DEVICE> mute [OPTIONS] <STATE>

Arguments:
  <STATE>  [possible values: on, off]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink storage --help <==
Browse and edit a paired phone's shared storage (`ls`, `get`, `put`, `mkdir`, `rm`, `mv`)

Usage: nectarlink storage [OPTIONS] <DEVICE> <COMMAND>

Commands:
  ls     List a folder on the phone's shared storage (omit `path` for the root)
  get    Download a file (or a byte range of a file) from the phone's storage
  put    Upload a local file into the phone's shared storage
  mkdir  Create a folder (and any missing parents) on the phone's storage
  rm     Delete a file or folder on the phone's storage
  mv     Rename or move a file or folder on the phone's storage [alias: rename]
  help   Print this message or the help of the given subcommand(s)

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
      --at <AT>
          Where to reach the phone, when discovery can't
  -h, --help
          Print help

==> nectarlink storage ls --help <==
List a folder on the phone's shared storage (omit `path` for the root)

Usage: nectarlink storage <DEVICE> ls [OPTIONS] [PATH]

Arguments:
  [PATH]  [default: ""]

Options:
  [the global options, as on the top page]
      --at <AT>
          Where to reach the phone, when discovery can't
  -h, --help
          Print help

==> nectarlink storage get --help <==
Download a file (or a byte range of a file) from the phone's storage

Usage: nectarlink storage <DEVICE> get [OPTIONS] <REMOTE> [LOCAL]

Arguments:
  <REMOTE>  Relative path on the phone (e.g. `Documents/notes.txt`)
  [LOCAL]   Local file to write (defaults to the file's name in the current directory)

Options:
  [the global options, as on the top page]
      --at <AT>
          Where to reach the phone, when discovery can't
      --offset <OFFSET>
          Start byte offset (0-based) [default: 0]
      --length <LENGTH>
          Number of bytes to read (omit for until end of file)
  -h, --help
          Print help

==> nectarlink storage put --help <==
Upload a local file into the phone's shared storage

Usage: nectarlink storage <DEVICE> put [OPTIONS] <LOCAL> <REMOTE>

Arguments:
  <LOCAL>   Local file to upload
  <REMOTE>  Destination relative path on the phone (e.g. `Download/hello.txt`)

Options:
  [the global options, as on the top page]
      --at <AT>
          Where to reach the phone, when discovery can't
      --force
          Replace the file the phone has there
  -h, --help
          Print help

==> nectarlink storage mkdir --help <==
Create a folder (and any missing parents) on the phone's storage

Usage: nectarlink storage <DEVICE> mkdir [OPTIONS] <PATH>

Arguments:
  <PATH>  Relative folder path to create

Options:
  [the global options, as on the top page]
      --at <AT>
          Where to reach the phone, when discovery can't
  -h, --help
          Print help

==> nectarlink storage rm --help <==
Delete a file or folder on the phone's storage

Usage: nectarlink storage <DEVICE> rm [OPTIONS] <PATH>

Arguments:
  <PATH>  Relative path to delete

Options:
  [the global options, as on the top page]
      --at <AT>
          Where to reach the phone, when discovery can't
      --unconfirmed
          Ask the phone to use its trash without PC confirmation (fails with `confirm_required` for non-trashed items)
  -h, --help
          Print help

==> nectarlink storage mv --help <==
Rename or move a file or folder on the phone's storage

Usage: nectarlink storage <DEVICE> mv [OPTIONS] <FROM> <TO>

Arguments:
  <FROM>  Existing relative path on the phone
  <TO>    New relative path on the phone

Options:
  [the global options, as on the top page]
      --at <AT>
          Where to reach the phone, when discovery can't
  -h, --help
          Print help

==> nectarlink screen --help <==
Act as a phone sharing its screen (use with --as-phone): when a PC asks, streams an H.264 file (Annex B, with access unit delimiters) in a loop at `fps`. Stays online

Usage: nectarlink screen [OPTIONS] --width <WIDTH> --height <HEIGHT> <VIDEO>

Arguments:
  <VIDEO>

Options:
  [the global options, as on the top page]
      --width <WIDTH>

      --height <HEIGHT>

      --fps <FPS>
          [default: 60]
      --sound <SOUND>
          Sound to share too, in a loop, with PCs that ask for it (a WAV file of 16-bit PCM)
      --apps
          Also offer a few sample apps to open in windows (as an Elevated phone would), each streaming the same video
  -h, --help
          Print help

==> nectarlink webcam --help <==
Act as a phone streaming its camera as a webcam (use with --as-phone): streams an H.264 file (Annex B, with access unit delimiters) in a loop at `fps` when a PC asks (or right away with `--to <device>`). Stays online

Usage: nectarlink webcam [OPTIONS] <VIDEO>

Arguments:
  <VIDEO>

Options:
  [the global options, as on the top page]
      --width <WIDTH>
          [default: 1280]
      --height <HEIGHT>
          [default: 720]
      --fps <FPS>
          [default: 30]
      --camera <CAMERA>
          [default: back]
      --to <TO>
          Start streaming to this paired PC immediately (without waiting for the PC to request it)
  -h, --help
          Print help

==> nectarlink texts --help <==
Act as a phone with a few sample conversations (use with --as-phone), so a PC can read them and text through this client; stays online

Usage: nectarlink texts [OPTIONS]

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink demo --help <==
Act as a phone with sample content all at once (use with --as-phone): notifications, a song playing, conversations and, with --call, a call in progress. For screenshots and trying the PC app; stays online

Usage: nectarlink demo [OPTIONS]

Options:
  [the global options, as on the top page]
      --call
          Also a call in progress
      --art <ART>
          Artwork for the song (JPEG or PNG)
      --photos <PHOTOS>
          Number of sample gallery items to generate [default: 12]
      --messages <MESSAGES>
          Number of sample messages in the main conversation [default: 3]
  -h, --help
          Print help

==> nectarlink incoming-call --help <==
Act as a phone with an incoming call (use with --as-phone): PCs can answer it, then mute, use the speaker, hold, press keys or hang up, as on a phone that controls its calls. Stays online

Usage: nectarlink incoming-call [OPTIONS] [NUMBER]

Arguments:
  [NUMBER]  The caller's number [default: +15550144]

Options:
  [the global options, as on the top page]
      --caller <CALLER>
          The caller's name, as in contacts
      --basic
          Without the in-call controls (`call.incall`): only answer and end
      --answered
          Already answered on the phone: the call is in progress
      --app <APP>
          A call in this app (`WhatsApp`) rather than a phone call (#434): no number, no in-call controls, and the phone doesn't offer control of its own calls
  -h, --help
          Print help

==> nectarlink sms --help <==
A paired phone's text messages: list conversations, show one, or send

Usage: nectarlink sms [OPTIONS] <DEVICE> <COMMAND>

Commands:
  threads  The latest conversations
  show     A conversation's latest messages
  send     Send a text or MMS (with --image)
  help     Print this message or the help of the given subcommand(s)

Arguments:
  <DEVICE>

Options:
  [the global options, as on the top page]
  -h, --help
          Print help

==> nectarlink sms threads --help <==
The latest conversations

Usage: nectarlink sms <DEVICE> threads [OPTIONS]

Options:
  [the global options, as on the top page]
      --limit <LIMIT>
          [default: 20]
  -h, --help
          Print help

==> nectarlink sms show --help <==
A conversation's latest messages

Usage: nectarlink sms <DEVICE> show [OPTIONS] <THREAD>

Arguments:
  <THREAD>

Options:
  [the global options, as on the top page]
      --limit <LIMIT>
          [default: 20]
  -h, --help
          Print help

==> nectarlink sms send --help <==
Send a text or MMS (with --image)

Usage: nectarlink sms <DEVICE> send [OPTIONS] <TO> [BODY]

Arguments:
  <TO>
  [BODY]  [default: ""]

Options:
  [the global options, as on the top page]
      --image <PATH>
          JPEG or PNG image attachment to send as MMS (repeatable, up to 3)
  -h, --help
          Print help

==> nectarlink calls --help <==
Show calls on paired phones as this PC would; with --auto, answer, decline or silence each ringing call. Stays online until Ctrl+C

Usage: nectarlink calls [OPTIONS]

Options:
  [the global options, as on the top page]
      --auto <AUTO>
          [possible values: answer, decline, silence]
      --script <SCRIPT>
          With the first ringing call, run these actions in order, comma separated: answer, decline, silence, mute, unmute, speaker, earpiece, hold, unhold, up, down, a keypad key (0-9, *, #), or wait:N (seconds)
  -h, --help
          Print help

==> nectarlink call --help <==
List a paired phone's recent calls, or call a number with `call <device> <number>`

Usage: nectarlink call [OPTIONS] <DEVICE> [NUMBER]

Arguments:
  <DEVICE>
  [NUMBER]  Number to call (omit to list recent calls)

Options:
  [the global options, as on the top page]
      --limit <LIMIT>
          Max recent calls to list when no number is given [default: 30]
  -h, --help
          Print help

==> nectarlink contacts --help <==
List or search a paired phone's contacts

Usage: nectarlink contacts [OPTIONS] <DEVICE> [QUERY]

Arguments:
  <DEVICE>
  [QUERY]   Search by name or number

Options:
  [the global options, as on the top page]
      --offset <OFFSET>
          [default: 0]
      --limit <LIMIT>
          [default: 50]
  -h, --help
          Print help

==> nectarlink photo --help <==
Announce a picture as a photo just taken on this phone (use with --as-phone), then stay online to send it to PCs that ask

Usage: nectarlink photo [OPTIONS] <PATH>

Arguments:
  <PATH>

Options:
  [the global options, as on the top page]
      --preview <PREVIEW>
          A JPEG preview (at most 96 KB) to show with it
  -h, --help
          Print help

==> nectarlink play --help <==
Pretend to play a song and share it with paired devices, which can control it; stays online until Ctrl+C

Usage: nectarlink play [OPTIONS] <TITLE>

Arguments:
  <TITLE>

Options:
  [the global options, as on the top page]
      --artist <ARTIST>
          [default: "Test Artist"]
      --app <APP>
          App name shown with it [default: Music]
      --length <LENGTH>
          Length, in seconds [default: 215]
      --art <ART>
          Artwork (JPEG or PNG)
  -h, --help
          Print help

==> nectarlink notify --help <==
Show a notification on paired PCs as if this were a phone (use with --as-phone), then stay online to show what the PC does with it

Usage: nectarlink notify [OPTIONS] [TITLE] [TEXT]

Arguments:
  [TITLE]
  [TEXT]

Options:
  [the global options, as on the top page]
      --app <APP>
          App name shown with it [default: Messages]
      --key <KEY>
          Notification key (defaults to `cli|<when>`, or `cli|live` when live flags are set)
      --reply
          Offer an inline reply
      --silent
          Don't alert (like a silent notification on the phone)
      --ongoing
          One the phone won't let be dismissed (ongoing, or no-clear)
      --image <IMAGE>
          A picture it shows (JPEG, at most 160 KiB)
      --also <ALSO>
          More notifications shown with it, each "App|Title|Text" (repeatable)
      --progress <PROGRESS>
          Determinate progress as `<cur>/<max>` (e.g. `42/100`)
      --indeterminate
          Indeterminate progress bar
      --chip <CHIP>
          Short status chip (up to 14 characters, e.g. `4 min`)
      --segments <SEGMENTS>
          Multi-segment progress bar: `<l1[:#RRGGBB],l2,...>`
      --points <POINTS>
          Milestone points along the progress bar: `<p1[:#RRGGBB],p2,...>`
      --chronometer
          Show a live elapsed or countdown chronometer timer
      --countdown <COUNTDOWN>
          Count down for `<seconds>` (sets `when = now + seconds * 1000`, `chronometer = true`, `countdown = true`)
      --update <UPDATES>
          Schedule in-place progress updates: `<delay-ms>:<progress>` (repeatable or comma-separated)
      --remove
          Remove the notification by `--key`, or after the last `--update`
  -h, --help
          Print help

==> nectarlink notify-when --help <==
Watch a process by PID or run a command after `--`, show an ongoing timer on the paired phone while it runs, and alert the phone when it finishes

Usage: nectarlink notify-when [OPTIONS] <TARGET>...

Arguments:
  <TARGET>...  Process ID to watch, or command and arguments after `--`

Options:
  [the global options, as on the top page]
      --title <TITLE>
          Title shown on the phone (defaults to the executable or command name)
      --device <DEVICE>
          Paired phone to notify (omit to notify all paired phones)
  -h, --help
          Print help

==> nectarlink mcp --help <==
For AI agents: serve NectarLink over MCP on stdin and stdout, through the running app (Settings > AI agents)

Usage: nectarlink mcp [OPTIONS] --agent <AGENT>

Options:
  [the global options, as on the top page]
      --agent <AGENT>
          The agent's name, as added in NectarLink [env: NECTARLINK_AGENT=]
      --dispatch
          Only three tools (search, describe, run), for clients with a tool limit
      --toolsets <TOOLSETS>
          Only these toolsets (comma separated), e.g. core,messages
  -h, --help
          Print help

==> nectarlink do --help <==
For AI agents and scripts: run one action through the running app and print its JSON answer

Usage: nectarlink do [OPTIONS] --agent <AGENT> <ACTION>

Arguments:
  <ACTION>  The action, e.g. devices.list or sms.send

Options:
  [the global options, as on the top page]
      --agent <AGENT>
          The agent's name, as added in NectarLink [env: NECTARLINK_AGENT=]
      --args <ARGS>
          The arguments as a JSON object
      --device <DEVICE>
          The device, by id or name
      --pretty
          Indented output
  -h, --help
          Print help

==> nectarlink events --help <==
For AI agents and scripts: print events as they happen, one JSON object per line, until stopped

Usage: nectarlink events [OPTIONS] --agent <AGENT>

Options:
  [the global options, as on the top page]
      --agent <AGENT>
          [env: NECTARLINK_AGENT=]
      --kinds <KINDS>
          Only these kinds (comma separated), e.g. notification.posted,sms.changed
      --since <SINCE>
          Start after this event number instead of now
      --once
          Print what's there and stop instead of following
  -h, --help
          Print help

==> nectarlink actions --help <==
For AI agents and scripts: list the actions this agent may use

Usage: nectarlink actions [OPTIONS] --agent <AGENT>

Options:
  [the global options, as on the top page]
      --agent <AGENT>
          [env: NECTARLINK_AGENT=]
      --pretty

  -h, --help
          Print help

"##;

const ERRORS: &str = r##"==> nectarlink  <==
[exit 2]
--- stdout
--- stderr
NectarLink command-line client

Usage: nectarlink [OPTIONS] <COMMAND>

Commands:
  id             Print this device's ID and addresses
  pair           Show a pairing code and wait for a device to pair
  join           Pair with a device using its pairing link
  nearby         Pair with a nearby device by comparing a 6-digit code
  devices        List paired devices and whether they're connected
  ring           Ring a paired device (find my device)
  link-test      Measure the round trip and speed to a paired device on the way it's connected now (about 5 seconds, at most 128 MiB each way)
  connect        Tell a device where to reach this one (when discovery is blocked)
  unpair         Unpair a device
  caps           Show which features work with a paired device, and how to unlock the rest
  toggle         Show or change what a paired device is allowed to do
  toggles        Show a paired phone's quick settings, or change one with `toggles <device> set <id> <value>`
  run            Stay online and print events until Ctrl+C
  daemon         Keep this computer online as a NectarLink server without a screen, until Ctrl+C or `nectarlink stop`. Other commands then go through it
  status         Show the running daemon: its name, folders and paired devices
  stop           Stop the running daemon
  send           Send files to a paired device and wait until they've arrived
  record         Send a voice recording with optional markers to a paired PC (use with --as-phone) and wait until it has arrived
  clip           Put text, or an image with --image, on a paired device's clipboard
  dismiss        Dismiss a phone's notification (`run` prints the keys)
  act            Run an action of a phone's notification, or reply to it
  media          Control what plays on a paired device: play, pause, next, previous, or seek with --position
  power          Lock a paired PC, or put it to sleep
  wake           Wake a paired PC using its stored Wake-on-LAN addresses
  open           Open a web, video, or map (`geo:`) link on a paired device
  photos         Browse a paired phone's gallery (albums, photos, thumbnails, download), or with no arguments watch for new photos from paired phones until Ctrl+C
  mirror         Ask a paired phone for its screen and save the video (H.264, Annex B) for `seconds`; prints what arrived
  watch          Play on phone, as a phone (add --as-phone): wait for the PC's offer (its media card's Play on phone), take it, and record the stream (Annex B) to OUT for SECONDS, with its sound to --sound (WAV)
  mic            Phone as microphone, as a phone (add --as-phone): wait for the PC to ask for the microphone, then stream SECONDS of sound to it: silence, or a 16-bit mono 48 kHz WAV given with --wav
  apps           List the apps a paired phone can open in windows of their own
  input          Use a paired phone's screen: tap at x,y (fractions of the screen), swipe, scroll, press a key (back, home, recents, enter...) or type
  remote         Control a paired PC's mouse, keyboard or presentation (use with --as-phone)
  deck           Show a paired PC's deck pages and tiles (with live states), or press a tile with `deck <device> press <tile>`
  storage        Browse and edit a paired phone's shared storage (`ls`, `get`, `put`, `mkdir`, `rm`, `mv`)
  screen         Act as a phone sharing its screen (use with --as-phone): when a PC asks, streams an H.264 file (Annex B, with access unit delimiters) in a loop at `fps`. Stays online
  webcam         Act as a phone streaming its camera as a webcam (use with --as-phone): streams an H.264 file (Annex B, with access unit delimiters) in a loop at `fps` when a PC asks (or right away with `--to <device>`). Stays online
  texts          Act as a phone with a few sample conversations (use with --as-phone), so a PC can read them and text through this client; stays online
  demo           Act as a phone with sample content all at once (use with --as-phone): notifications, a song playing, conversations and, with --call, a call in progress. For screenshots and trying the PC app; stays online
  incoming-call  Act as a phone with an incoming call (use with --as-phone): PCs can answer it, then mute, use the speaker, hold, press keys or hang up, as on a phone that controls its calls. Stays online
  sms            A paired phone's text messages: list conversations, show one, or send
  calls          Show calls on paired phones as this PC would; with --auto, answer, decline or silence each ringing call. Stays online until Ctrl+C
  call           List a paired phone's recent calls, or call a number with `call <device> <number>`
  contacts       List or search a paired phone's contacts
  photo          Announce a picture as a photo just taken on this phone (use with --as-phone), then stay online to send it to PCs that ask
  play           Pretend to play a song and share it with paired devices, which can control it; stays online until Ctrl+C
  notify         Show a notification on paired PCs as if this were a phone (use with --as-phone), then stay online to show what the PC does with it
  notify-when    Watch a process by PID or run a command after `--`, show an ongoing timer on the paired phone while it runs, and alert the phone when it finishes
  mcp            For AI agents: serve NectarLink over MCP on stdin and stdout, through the running app (Settings > AI agents)
  do             For AI agents and scripts: run one action through the running app and print its JSON answer
  events         For AI agents and scripts: print events as they happen, one JSON object per line, until stopped
  actions        For AI agents and scripts: list the actions this agent may use
  help           Print this message or the help of the given subcommand(s)

Options:
      --data-dir <DATA_DIR>
          Where this client keeps its identity and paired devices [env: NECTARLINK_DATA_DIR=]
      --downloads-dir <DOWNLOADS_DIR>
          Where received files and recordings are saved
      --name <NAME>
          Name announced to other devices (defaults to the computer name)
      --port <PORT>
          Fixed UDP port to listen on (default: any) [default: 0]
      --no-lan
          Disable discovery on the local network (mDNS)
      --away
          Allow connections through relay servers when away from home
      --as-phone
          Announce this client as an Android phone, to test a PC without one
      --power <POWER>
          Power level to announce with --as-phone [default: basic] [possible values: basic, assist, elevated]
      --screen <SCREEN>
          Front-screen geometry to announce with --as-phone [possible values: center-hole, corner-hole, notch, pill, plain]
      --accent <HEX>
          Material You seed color (#RRGGBB or RRGGBB) to announce in DeviceInfo
      --battery <BATTERY>
          Battery level (0 to 100) to report, to test a PC without a phone
      --charging
          Report the battery as charging (with --battery)
      --full-in <FULL_IN>
          Estimated minutes until full when charging (with --charging)
      --offer <CAPABILITY>
          Extra capability to announce, e.g. clip.read.auto (repeatable)
      --storage-root <STORAGE_ROOT>
          Directory to serve as phone storage with --as-phone (defaults to a generated sample folder tree in the data directory)
      --localsend
          Enable LocalSend v2.1 compatibility (UDP multicast 224.0.0.167:53317 and HTTP/HTTPS server)
      --localsend-port <LOCALSEND_PORT>
          TCP/UDP port for LocalSend v2.1 (default: 53317) [default: 53317]
      --usb-port <USB_PORT>
          Loopback TCP port (`127.0.0.1:<port>`) for the USB tunnel with --as-phone
      --adb-server <ADB_SERVER>
          ADB server address (`127.0.0.1:5037`) for automatic USB tunnel and pairing
      --log <LOG>
          Log verbosity (error, warn, info, debug, trace) [default: warn]
  -h, --help
          Print help
  -V, --version
          Print version

==> nectarlink frobnicate <==
[exit 2]
--- stdout
--- stderr
error: unrecognized subcommand 'frobnicate'

Usage: nectarlink [OPTIONS] <COMMAND>

For more information, try '--help'.

==> nectarlink --port notanumber id <==
[exit 2]
--- stdout
--- stderr
error: invalid value 'notanumber' for '--port <PORT>': invalid digit found in string

For more information, try '--help'.

==> nectarlink --battery 101 id <==
[exit 2]
--- stdout
--- stderr
error: invalid value '101' for '--battery <BATTERY>': 101 is not in 0..=100

For more information, try '--help'.

==> nectarlink --power assist id <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  --as-phone

Usage: nectarlink --as-phone --power <POWER> <COMMAND>

For more information, try '--help'.

==> nectarlink --as-phone --power superuser id <==
[exit 2]
--- stdout
--- stderr
error: invalid value 'superuser' for '--power <POWER>'
  [possible values: basic, assist, elevated]

For more information, try '--help'.

==> nectarlink --charging id <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  --battery <BATTERY>

Usage: nectarlink --battery <BATTERY> --charging <COMMAND>

For more information, try '--help'.

==> nectarlink --adb-server localhost id <==
[exit 2]
--- stdout
--- stderr
error: invalid value 'localhost' for '--adb-server <ADB_SERVER>': invalid socket address syntax

For more information, try '--help'.

==> nectarlink id extra <==
[exit 2]
--- stdout
--- stderr
error: unexpected argument 'extra' found

Usage: nectarlink id [OPTIONS]

For more information, try '--help'.

==> nectarlink join <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  <LINK>

Usage: nectarlink join <LINK>

For more information, try '--help'.

==> nectarlink connect phone <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  <ADDRS>...

Usage: nectarlink connect <DEVICE> <ADDRS>...

For more information, try '--help'.

==> nectarlink connect phone not-an-address <==
[exit 2]
--- stdout
--- stderr
error: invalid value 'not-an-address' for '<ADDRS>...': invalid socket address syntax

For more information, try '--help'.

==> nectarlink send phone <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  <FILES>...

Usage: nectarlink send <DEVICE> <FILES>...

For more information, try '--help'.

==> nectarlink clip phone <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  <TEXT>

Usage: nectarlink clip <DEVICE> <TEXT>

For more information, try '--help'.

==> nectarlink clip phone hello --image picture.png <==
[exit 2]
--- stdout
--- stderr
error: the argument '[TEXT]' cannot be used with '--image <IMAGE>'

Usage: nectarlink clip <DEVICE> <TEXT>

For more information, try '--help'.

==> nectarlink media phone seek <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  --position <POSITION>

Usage: nectarlink media --position <POSITION> <DEVICE> <ACTION>

For more information, try '--help'.

==> nectarlink media phone rewind <==
[exit 2]
--- stdout
--- stderr
error: invalid value 'rewind' for '<ACTION>'
  [possible values: play, pause, next, previous, seek]

For more information, try '--help'.

==> nectarlink power pc reboot <==
[exit 2]
--- stdout
--- stderr
error: invalid value 'reboot' for '<ACTION>'
  [possible values: lock, sleep, hibernate, shutdown]

For more information, try '--help'.

==> nectarlink toggle phone clipboard maybe <==
[exit 2]
--- stdout
--- stderr
error: invalid value 'maybe' for '[STATE]'
  [possible values: on, off]

For more information, try '--help'.

==> nectarlink toggles <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  <DEVICE>

Usage: nectarlink toggles <DEVICE>

For more information, try '--help'.

==> nectarlink nearby --wait -1 <==
[exit 2]
--- stdout
--- stderr
error: unexpected argument '-1' found

  tip: to pass '-1' as a value, use '-- -1'

Usage: nectarlink nearby [OPTIONS] [DEVICE]

For more information, try '--help'.

==> nectarlink do devices.list <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  --agent <AGENT>

Usage: nectarlink do --agent <AGENT> <ACTION>

For more information, try '--help'.

==> nectarlink actions <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  --agent <AGENT>

Usage: nectarlink actions --agent <AGENT>

For more information, try '--help'.

==> nectarlink mcp <==
[exit 2]
--- stdout
--- stderr
error: the following required arguments were not provided:
  --agent <AGENT>

Usage: nectarlink mcp --agent <AGENT>

For more information, try '--help'.

==> nectarlink help send <==
[exit 0]
--- stdout
Send files to a paired device and wait until they've arrived

Usage: nectarlink send [OPTIONS] <DEVICE> <FILES>...

Arguments:
  <DEVICE>
  <FILES>...

Options:
      --data-dir <DATA_DIR>
          Where this client keeps its identity and paired devices [env: NECTARLINK_DATA_DIR=]
      --open
          Ask the receiving device to open the file with its default app once it arrives
      --downloads-dir <DOWNLOADS_DIR>
          Where received files and recordings are saved
      --name <NAME>
          Name announced to other devices (defaults to the computer name)
      --port <PORT>
          Fixed UDP port to listen on (default: any) [default: 0]
      --no-lan
          Disable discovery on the local network (mDNS)
      --away
          Allow connections through relay servers when away from home
      --as-phone
          Announce this client as an Android phone, to test a PC without one
      --power <POWER>
          Power level to announce with --as-phone [default: basic] [possible values: basic, assist, elevated]
      --screen <SCREEN>
          Front-screen geometry to announce with --as-phone [possible values: center-hole, corner-hole, notch, pill, plain]
      --accent <HEX>
          Material You seed color (#RRGGBB or RRGGBB) to announce in DeviceInfo
      --battery <BATTERY>
          Battery level (0 to 100) to report, to test a PC without a phone
      --charging
          Report the battery as charging (with --battery)
      --full-in <FULL_IN>
          Estimated minutes until full when charging (with --charging)
      --offer <CAPABILITY>
          Extra capability to announce, e.g. clip.read.auto (repeatable)
      --storage-root <STORAGE_ROOT>
          Directory to serve as phone storage with --as-phone (defaults to a generated sample folder tree in the data directory)
      --localsend
          Enable LocalSend v2.1 compatibility (UDP multicast 224.0.0.167:53317 and HTTP/HTTPS server)
      --localsend-port <LOCALSEND_PORT>
          TCP/UDP port for LocalSend v2.1 (default: 53317) [default: 53317]
      --usb-port <USB_PORT>
          Loopback TCP port (`127.0.0.1:<port>`) for the USB tunnel with --as-phone
      --adb-server <ADB_SERVER>
          ADB server address (`127.0.0.1:5037`) for automatic USB tunnel and pairing
      --log <LOG>
          Log verbosity (error, warn, info, debug, trace) [default: warn]
  -h, --help
          Print help
--- stderr

==> nectarlink do devices.list --agent tester <==
[app folder: empty]
[exit 3]
--- stdout
{"error":{"code":"APP_NOT_RUNNING","message":"NectarLink isn't running on this PC.","retryable":true,"user_action":"Open NectarLink on this PC."},"ok":false}
--- stderr

==> nectarlink do devices.list --agent tester --pretty <==
[app folder: empty]
[exit 3]
--- stdout
{
  "error": {
    "code": "APP_NOT_RUNNING",
    "message": "NectarLink isn't running on this PC.",
    "retryable": true,
    "user_action": "Open NectarLink on this PC."
  },
  "ok": false
}
--- stderr

==> nectarlink actions --agent tester <==
[app folder: empty]
[exit 3]
--- stdout
{"error":{"code":"APP_NOT_RUNNING","message":"NectarLink isn't running on this PC.","retryable":true,"user_action":"Open NectarLink on this PC."},"ok":false}
--- stderr

==> nectarlink do devices.list --agent tester <==
[app folder: agents/server.json = {"access":"off"}]
[exit 3]
--- stdout
{"error":{"code":"AGENT_ACCESS_OFF","message":"AI agent access is turned off in NectarLink.","retryable":false,"user_action":"Turn it on in NectarLink: Settings > AI agents."},"ok":false}
--- stderr

==> nectarlink do devices.list --agent tester <==
[app folder: agents/server.json = {"error":"port in use"}]
[exit 3]
--- stdout
{"error":{"code":"APP_NOT_READY","message":"NectarLink is running, but agent access couldn't start: port in use","retryable":true,"user_action":"Turn AI agent access off and on again in NectarLink (Settings > AI agents), or restart NectarLink."},"ok":false}
--- stderr

==> nectarlink do devices.list --agent nobody <==
[app folder: agents/server.json = {"port":9}]
[exit 4]
--- stdout
{"error":{"code":"UNAUTHENTICATED","message":"There's no agent named \"nobody\" in NectarLink. Add it in NectarLink: Settings > AI agents.","retryable":false},"ok":false}
--- stderr

==> nectarlink do devices.list --agent bad name! <==
[app folder: agents/server.json = {"port":9}]
[exit 4]
--- stdout
{"error":{"code":"UNAUTHENTICATED","message":"There's no agent named \"bad name!\" in NectarLink. Add it in NectarLink: Settings > AI agents.","retryable":false},"ok":false}
--- stderr

==> nectarlink do devices.list --agent tester --args [1] <==
[app folder: listening, token for tester]
[exit 2]
--- stdout
{"error":{"code":"INVALID_ARGUMENTS","message":"--args must be a JSON object."},"ok":false}
--- stderr

==> nectarlink do devices.list --agent tester --args not json <==
[app folder: listening, token for tester]
[exit 2]
--- stdout
{"error":{"code":"INVALID_ARGUMENTS","message":"--args must be a JSON object."},"ok":false}
--- stderr

==> nectarlink daemon --check --config <node.toml> <==
[node.toml]
name = ""
[exit 1]
--- stdout
--- stderr
Error: name is empty

==> nectarlink daemon --check --config <node.toml> <==
[node.toml]
[clipboard]
receive = "command"
[exit 1]
--- stdout
--- stderr
Error: clipboard.receive is "command" but clipboard.command is empty

"##;
