// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What each command does once `run()` dispatches it, pinned before `run()`
//! is split into one handler per command. `cli_contract.rs` pins the
//! arguments; this pins the results: what each command prints, and its exit
//! status, when it runs on a real node.
//!
//! Every test runs the real `nectarlink` binary on its own temporary data
//! folders, with `--no-lan` (no mDNS, so nothing on the network sees these
//! nodes) and without `--away` (no relays). Nodes that pair find each other
//! by the address in the pairing link, on a fixed port.
//!
//! - [`fresh_node`]: every command on a node with nothing paired: the
//!   "no paired device" error, or the check that comes before it.
//! - [`commands_from_a_pc_to_a_phone`] and [`phone_data_and_files_from_a_pc`]:
//!   a CLI node pairs with a CLI phone (`--as-phone demo`, with sample texts,
//!   calls, contacts, photos and storage) and drives it.
//! - [`commands_from_a_phone_to_a_pc`]: the other way round, against a CLI
//!   PC that plays a song (`play`).
//! - [`long_running_commands_start`]: the commands that stay online until
//!   Ctrl+C, up to their "Ctrl+C to stop" line.
//! - [`daemon_forwarding`]: the commands a running daemon answers.
//!
//! Volatile values (device IDs, temporary paths, addresses, times, speeds)
//! are replaced by `<…>` markers before comparing.
//!
//! Not on macOS: every node there keeps its key in the login Keychain, under
//! the same item as the app (see `identity.rs`), which these tests must not
//! touch.
//!
//! To see what changed, set `CLI_DISPATCH_ACTUAL` to a file path: a failing
//! test writes what the CLI printed there.

#![cfg(not(target_os = "macos"))]

use std::{
    io::Read,
    net::{SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const BIN: &str = env!("CARGO_BIN_EXE_nectarlink");

/// Variables that change what the CLI prints, where it looks, or how it
/// connects.
const CLEARED_ENV: &[&str] = &[
    "NECTARLINK_DATA_DIR",
    "NECTARLINK_AGENT",
    "NECTARLINK_AGENT_TOKEN",
    "NECTARLINK_APP_DIR",
    "NECTARLINK_CONFIG",
    "NECTARLINK_LOCALSEND_PORT",
    "NECTARLINK_CONGESTION",
    "NECTARLINK_WINDOW_MB",
    "CLICOLOR",
    "CLICOLOR_FORCE",
    "NO_COLOR",
    "COLUMNS",
    "LINES",
    "RUST_BACKTRACE",
    "RUST_LIB_BACKTRACE",
    "RUST_LOG",
];

/// How long one command may take before it counts as hung.
const RUN_LIMIT: Duration = Duration::from_secs(60);

/// How long a long-running command may take to say it's ready.
const READY_LIMIT: Duration = Duration::from_secs(30);

const PHONE: &str = "Test Phone";
const PC: &str = "Test PC";

// ---- Running the CLI ----

/// `nectarlink --data-dir <dir> --no-lan --log off <args>`, with nothing
/// from this environment that changes it.
fn command(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(BIN);
    cmd.arg("--data-dir")
        .arg(dir)
        .args(["--no-lan", "--log", "off"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in CLEARED_ENV {
        cmd.env_remove(key);
    }
    // Nothing listens on the network, so Windows Firewall has nothing to ask about.
    cmd.env("NECTARLINK_LOOPBACK_ONLY", "1");
    cmd
}

/// A running command whose output is read as it comes. Dropping it kills it.
struct Running {
    child: Child,
    what: String,
    stdout: Arc<Mutex<Vec<u8>>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    readers: Vec<thread::JoinHandle<()>>,
}

impl Running {
    fn start(dir: &Path, args: &[&str]) -> Running {
        let mut child = command(dir, args).spawn().expect("start nectarlink");
        let stdout = Arc::new(Mutex::new(Vec::new()));
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let read_into = |mut pipe: Box<dyn Read + Send>, into: Arc<Mutex<Vec<u8>>>| {
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match pipe.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => into.lock().unwrap().extend_from_slice(&buf[..n]),
                    }
                }
            })
        };
        let readers = vec![
            read_into(Box::new(child.stdout.take().expect("stdout")), stdout.clone()),
            read_into(Box::new(child.stderr.take().expect("stderr")), stderr.clone()),
        ];
        Running { child, what: format!("nectarlink {args:?}"), stdout, stderr, readers }
    }

    fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.stdout.lock().unwrap()).into_owned()
    }

    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.stderr.lock().unwrap()).into_owned()
    }

    /// Waits until stdout holds `needle`, and returns stdout.
    fn wait_for(&mut self, needle: &str) -> String {
        let deadline = Instant::now() + READY_LIMIT;
        loop {
            let out = self.stdout();
            if out.contains(needle) {
                return out;
            }
            let exited = self.child.try_wait().expect("poll nectarlink");
            if exited.is_some() || Instant::now() > deadline {
                // Let the readers catch up before showing what came.
                thread::sleep(Duration::from_millis(200));
                panic!(
                    "{} never printed {needle:?} ({})\n--- stdout\n{}\n--- stderr\n{}",
                    self.what,
                    exited.map_or("still running".to_owned(), |s| format!("exited: {s}")),
                    self.stdout(),
                    self.stderr()
                );
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits for it to exit by itself, and returns everything it printed.
    fn finish(mut self) -> Ran {
        let deadline = Instant::now() + RUN_LIMIT;
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("wait for nectarlink") {
                break status;
            }
            if Instant::now() > deadline {
                panic!("{} still running after {RUN_LIMIT:?}\n--- stdout\n{}", self.what, self.stdout());
            }
            thread::sleep(Duration::from_millis(10));
        };
        for reader in self.readers.drain(..) {
            reader.join().expect("output reader");
        }
        Ran { code: status.code().expect("exit code"), stdout: self.stdout(), stderr: self.stderr() }
    }

    /// Stops it and returns what it printed.
    fn kill(mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        for reader in self.readers.drain(..) {
            reader.join().expect("output reader");
        }
        self.stdout()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(dir: &Path, args: &[&str]) -> Ran {
    Running::start(dir, args).finish()
}

/// A UDP port nothing uses right now, for a node that has to be found again
/// at the same address after it restarts.
fn free_port() -> u16 {
    UdpSocket::bind(("127.0.0.1", 0)).expect("bind a UDP port").local_addr().expect("local addr").port()
}

// ---- Transcripts ----

/// What a test's commands printed, with volatile values replaced.
struct Transcript {
    out: String,
    /// Raw text and its stand-in, longest first when applied.
    names: Vec<(String, String)>,
    /// Whether each command gets a port of its own (see [`Transcript::run`]).
    paired: bool,
}

impl Transcript {
    fn new(tmp: &Path) -> Transcript {
        let mut t = Transcript { out: String::new(), names: Vec::new(), paired: false };
        let raw = tmp.to_str().expect("UTF-8 temp path").to_owned();
        t.name(&raw.replace('\\', "/"), "<tmp>");
        t.name(&raw, "<tmp>");
        t
    }

    fn name(&mut self, raw: &str, shown: &str) {
        self.names.push((raw.to_owned(), shown.to_owned()));
        self.names.sort_by_key(|(raw, _)| std::cmp::Reverse(raw.len()));
    }

    fn normalize(&self, text: &str) -> String {
        normalize(text, &self.names)
    }

    /// Runs `args` on the node in `dir` (called `node` in the transcript).
    ///
    /// Between paired nodes each command listens on a new port. A node keeps
    /// its last port otherwise, so the node that stays online would know where
    /// the command's node is and dial it while it dials back: two connections
    /// at once, one of which the core closes, sometimes under a command. With
    /// a new port only the command's node dials.
    fn run(&mut self, node: &str, dir: &Path, args: &[&str]) -> Ran {
        let ran = if self.paired {
            let port = free_port().to_string();
            run(dir, &[&["--port", port.as_str()][..], args].concat())
        } else {
            run(dir, args)
        };
        self.record(node, args, &ran);
        ran
    }

    fn record(&mut self, node: &str, args: &[&str], ran: &Ran) {
        let shown: Vec<String> =
            args.iter().map(|a| if a.contains(' ') { format!("{a:?}") } else { (*a).to_owned() }).collect();
        let header = self.normalize(&format!("==> [{node}] nectarlink {} <==\n", shown.join(" ")));
        let body = format!(
            "[exit {}]\n--- stdout\n{}--- stderr\n{}\n",
            ran.code,
            self.normalize(&ran.stdout),
            self.normalize(&ran.stderr)
        );
        self.out.push_str(&header);
        self.out.push_str(&body);
    }

    /// Adds a note, normalized like command output.
    fn note(&mut self, text: &str) {
        let text = self.normalize(text);
        self.out.push_str(&text);
    }
}

/// The same text on every OS and every run.
fn normalize(text: &str, names: &[(String, String)]) -> String {
    // A ringing phone rings the terminal's bell too.
    let text = text.replace("\r\n", "\n").replace("nectarlink.exe", "nectarlink").replace('\x07', "<bell>");
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        // Progress redraws its line with `\r`: only the last one stays.
        let line = line.rsplit('\r').find(|part| !part.trim().is_empty()).unwrap_or("");
        let mut line = line.trim_end().to_owned();
        for (raw, shown) in names {
            line = line.replace(raw.as_str(), shown);
        }
        if line.contains("<tmp>") {
            line = line.replace('\\', "/");
        }
        let line = mask_line(&line);
        // A node lists one address per network interface.
        if line.starts_with("Address:   ") {
            if lines.last().is_some_and(|l| l == "Address:   <addr>") {
                continue;
            }
            lines.push("Address:   <addr>".to_owned());
            continue;
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// Masks what changes between runs in one line of output.
fn mask_line(line: &str) -> String {
    // The OS's words for an I/O error differ; its number doesn't.
    if let Some(at) = line.find(" (os error ") {
        let indent = line.len() - line.trim_start().len();
        return format!("{}<{}", &line[..indent], &line[at + 2..]).replace(")", ">");
    }
    // A link test's times; its speed test can break off on a busy machine.
    if let Some(rest) = line.strip_prefix("local network, round trip ") {
        let end = rest.find(" ms)").map_or(rest.len(), |at| at + " ms)".len());
        let times = mask_numbers(&rest[..end]).replace("(p<n> ", "(p95 ");
        return format!("local network, round trip {times}<speed>");
    }
    let mut line = mask_allow(line);
    line = mask_after(&line, "(Lan, ", " ms)");
    line = mask_after(&line, "pts ", " us)");
    // Photo dates in ms, relative to now.
    line = mask_long_numbers(&line);
    // Device IDs not named in the test (52 characters of z-base-32).
    mask_ids(&line)
}

/// `caps` says who has to allow a feature the phone must allow: this device
/// (`nectarlink toggle`) until the phone's answer about what it allows
/// arrives on the connection, then the phone. Whether it has arrived when
/// `caps` prints is timing, so both read `allow <toggle> <here or on the phone>`.
fn mask_allow(line: &str) -> String {
    let Some(at) = line.find("🔒 allow ").map(|i| i + "🔒 allow ".len()) else { return line.to_owned() };
    let toggle = line[at..].split(' ').next().unwrap_or_default();
    for said in [
        format!("{toggle} (nectarlink toggle <device> {toggle} on)"),
        format!("{toggle} for this PC on the phone"),
    ] {
        if let Some(rest) = line[at..].strip_prefix(&said) {
            return format!("{}{toggle} <here or on the phone>{rest}", &line[..at]);
        }
    }
    line.to_owned()
}

/// Replaces the number between `prefix` and `suffix` with `<n>`.
fn mask_after(line: &str, prefix: &str, suffix: &str) -> String {
    let Some(start) = line.find(prefix).map(|i| i + prefix.len()) else { return line.to_owned() };
    let Some(len) = line[start..].find(suffix) else { return line.to_owned() };
    if line[start..start + len].chars().all(|c| c.is_ascii_digit()) && len > 0 {
        format!("{}<n>{}", &line[..start], &line[start + len..])
    } else {
        line.to_owned()
    }
}

/// Replaces every number (with its decimals) with `<n>`.
fn mask_numbers(line: &str) -> String {
    let mut out = String::new();
    let mut in_number = false;
    for c in line.chars() {
        if c.is_ascii_digit() || (in_number && c == '.') {
            if !in_number {
                out.push_str("<n>");
                in_number = true;
            }
        } else {
            in_number = false;
            out.push(c);
        }
    }
    out
}

/// Replaces runs of 12 or more digits (times in ms) with `<ms>`.
fn mask_long_numbers(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let run = chars[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if run >= 12 {
            out.push_str("<ms>");
            i += run;
        } else if run > 0 {
            out.extend(&chars[i..i + run]);
            i += run;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Replaces words of exactly 52 lowercase letters and digits with `<id>`.
fn mask_ids(line: &str) -> String {
    let is_id_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let run = chars[i..].iter().take_while(|c| is_id_char(**c)).count();
        let starts_word = i == 0 || !chars[i - 1].is_ascii_alphanumeric();
        let ends_word = chars.get(i + run).is_none_or(|c| !c.is_ascii_alphanumeric());
        if run == 52 && starts_word && ends_word {
            out.push_str("<id>");
            i += run;
        } else if run > 0 {
            out.extend(&chars[i..i + run]);
            i += run;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Compares a transcript with its golden copy, showing the first line that
/// differs (and writing the whole transcript when asked to).
fn assert_transcript(what: &str, expected: &str, actual: &str) {
    if expected == actual {
        return;
    }
    if let Some(path) = std::env::var_os("CLI_DISPATCH_ACTUAL") {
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

// ---- Pairing ----

/// One of a [`Pair`]'s nodes.
#[derive(Clone, Copy)]
enum Side {
    Phone,
    Pc,
}

/// Two paired nodes: a phone (`--as-phone`) and a PC, each in its own folder.
struct Pair {
    tmp: tempfile::TempDir,
    phone: PathBuf,
    pc: PathBuf,
    /// The phone's address on this machine, at `port`.
    phone_addr: SocketAddr,
    /// The port the phone keeps across restarts.
    port: u16,
}

/// Pairs a new phone and a new PC: the phone shows a pairing link (`pair`)
/// and the PC joins it (`join`). The transcript starts with the pairing.
///
/// `commanding`, the side the test runs its commands on, gets the lower ID.
/// The higher one waits before it dials (`DEFER_DIAL`), so every command
/// would take 0.75 s longer, or not, as the random IDs fall.
fn pair(test: &str, commanding: Side) -> (Pair, Transcript) {
    let tmp = tempfile::Builder::new().prefix(&format!("nl-{test}-")).tempdir().expect("temp dir");
    let phone = tmp.path().join("phone");
    let pc = tmp.path().join("pc");
    let mut t = Transcript::new(tmp.path());
    t.paired = true;
    let port = free_port();
    let port_arg = port.to_string();
    loop {
        let (phone_id, pc_id) = (device_id_of(&phone), device_id_of(&pc));
        let (low, high) = match commanding {
            Side::Phone => (phone_id, pc_id),
            Side::Pc => (pc_id, phone_id),
        };
        if low < high {
            break;
        }
        // Both again: each try has an even chance, whatever the IDs were.
        for dir in [&phone, &pc] {
            std::fs::remove_dir_all(dir).expect("remove an unused node's folder");
        }
    }

    let mut hosting = Running::start(&phone, &["--as-phone", "--name", PHONE, "--port", &port_arg, "pair"]);
    let shown = hosting.wait_for("Waiting for a device");
    let link = shown
        .lines()
        .find_map(|l| l.trim().strip_prefix("nectarlink join \""))
        .and_then(|l| l.strip_suffix('"'))
        .expect("a join line")
        .to_owned();
    let phone_id = query_values(&link, "id").into_iter().next().expect("the phone's ID in the link");
    // `a` holds a comma-separated list when the machine has more than one address.
    let phone_addr = query_values(&link, "a")
        .iter()
        .flat_map(|a| a.split(','))
        .filter_map(|a| a.parse::<SocketAddr>().ok())
        .find(SocketAddr::is_ipv4)
        .unwrap_or_else(|| panic!("no IPv4 address in the pairing link {link}"));
    assert_eq!(phone_addr.port(), port, "the link names the phone's fixed port");
    t.name(&phone_id, "<phone-id>");
    t.name(&phone_id[..8], "<phone-short>");
    // Not the port or address alone: a port's digits can turn up in a phone
    // number. They're only ever printed as part of these.
    t.name(&link, "<link>");

    let joined = run(&pc, &["--name", PC, "join", &link]);
    let pc_id = id_of(&pc);
    t.name(&pc_id, "<pc-id>");
    t.name(&pc_id[..8], "<pc-short>");
    t.record("pc", &["--name", PC, "join", "<link>"], &joined);
    let hosted = hosting.finish();
    // The QR code is drawn from the link; the words after it are the pin.
    let after_qr = hosted.stdout.find("Scan this code").map_or("", |at| &hosted.stdout[at..]);
    t.record(
        "phone",
        &["--as-phone", "--name", PHONE, "--port", "<port>", "pair"],
        &Ran { code: hosted.code, stdout: format!("<QR code>\n\n{after_qr}"), stderr: hosted.stderr },
    );
    (Pair { tmp, phone, pc, phone_addr, port }, t)
}

/// The values of `key` in a pairing link's query, percent-decoded.
fn query_values(link: &str, key: &str) -> Vec<String> {
    let query = link.split_once('?').map_or("", |(_, q)| q);
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .filter(|(k, _)| *k == key)
        .map(|(_, v)| percent_decode(v))
        .collect()
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).expect("percent escape");
                out.push(u8::from_str_radix(hex, 16).expect("hex escape"));
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).expect("UTF-8 link value")
}

/// A node's device ID, from `nectarlink id`.
fn id_of(dir: &Path) -> String {
    let ran = run(dir, &["id"]);
    assert_eq!(ran.code, 0, "id: {}", ran.stderr);
    ran.stdout
        .lines()
        .find_map(|l| l.strip_prefix("Device ID: "))
        .expect("a Device ID line")
        .trim()
        .to_owned()
}

/// The same, to compare as the core does: the text sorts differently.
fn device_id_of(dir: &Path) -> nectarlink_core::DeviceId {
    id_of(dir).parse().expect("a device ID")
}

/// Starts the paired phone's `demo` (sample texts, calls, contacts, photos,
/// quick settings, storage and a playing song) on its fixed port.
fn start_demo_phone(pair: &Pair) -> Running {
    let port = pair.port.to_string();
    let mut phone = Running::start(&pair.phone, &["--as-phone", "--name", PHONE, "--port", &port, "demo"]);
    phone.wait_for("Paired devices can control it");
    phone
}

// ---- Tests ----

#[test]
fn fresh_node() {
    let tmp = tempfile::Builder::new().prefix("nl-fresh-").tempdir().expect("temp dir");
    let node = tmp.path().join("node");
    let mut t = Transcript::new(tmp.path());
    let hello = tmp.path().join("hello.txt");
    std::fs::write(&hello, "hello\n").expect("write hello.txt");
    let not_media = tmp.path().join("not-media.bin");
    std::fs::write(&not_media, "not a video, a WAV or a picture").expect("write not-media.bin");
    let missing = tmp.path().join("missing.bin");
    let out = tmp.path().join("out.bin");
    let (hello, not_media, missing, out) = (
        hello.to_str().unwrap(),
        not_media.to_str().unwrap(),
        missing.to_str().unwrap(),
        out.to_str().unwrap(),
    );

    let id = id_of(&node);
    t.name(&id, "<node-id>");
    let cases: &[&[&str]] = &[
        &["id"],
        &["devices", "--wait", "0"],
        &["status"],
        &["stop"],
        &["nearby", "--wait", "0"],
        &["nearby", "nope"],
        &["join", "bad"],
        &["join", "nectarlink://pair?v=0"],
        &["ring", "nope"],
        &["ring", "nope", "--off"],
        &["send", "nope", hello],
        &["record", "nope"],
        &["--as-phone", "record", "nope", "--marker", "bad"],
        &["--as-phone", "record", "nope"],
        &["clip", "nope", "hi"],
        &["clip", "nope", "--image", not_media],
        &["dismiss", "nope", "k1"],
        &["act", "nope", "k1", "read"],
        &["connect", "nope", "192.0.2.1:1"],
        &["unpair", "nope"],
        &["link-test"],
        &["link-test", "nope"],
        &["caps", "nope"],
        &["toggle", "nope"],
        &["toggle", "nope", "clipboard", "on"],
        &["toggles", "nope"],
        &["toggles", "nope", "set", "flashlight", "maybe"],
        &["toggles", "nope", "set", "dnd", "on"],
        &["photos", "nope", "albums"],
        &["photos", "nope"],
        &["input", "nope", "tap", "1", "1"],
        &["remote", "nope", "move", "1", "1"],
        &["--as-phone", "remote", "nope", "move", "1", "1"],
        &["deck", "nope"],
        &["deck", "nope", "press", "play_pause"],
        &["deck", "nope", "volume", "10"],
        &["deck", "nope", "mute", "on"],
        &["storage", "nope", "ls"],
        &["apps", "nope"],
        &["mirror", "nope", out],
        &["mic", "nope"],
        &["--as-phone", "mic", "nope", "--wav", not_media],
        &["--as-phone", "mic", "nope", "--wait", "1"],
        &["watch", "nope", out],
        &["--as-phone", "watch", "nope", out],
        &["screen", not_media, "--width", "2", "--height", "2"],
        &["--as-phone", "screen", missing, "--width", "2", "--height", "2"],
        &["--as-phone", "screen", not_media, "--width", "2", "--height", "2"],
        &["webcam", not_media],
        &["--as-phone", "webcam", missing],
        &["--as-phone", "webcam", not_media],
        &["texts"],
        &["incoming-call"],
        &["demo"],
        &["sms", "nope", "threads"],
        &["call", "nope"],
        &["contacts", "nope"],
        &["power", "nope", "lock"],
        &["wake", "nope"],
        &["open", "nope", "https://example.com"],
        &["media", "nope", "play"],
        &["photo", hello],
        &["--as-phone", "photo", missing],
        &["--as-phone", "photo", hello],
        &["notify", "Title", "Text"],
        &["--as-phone", "notify", "Title", "Text", "--also", "bad"],
        &["--as-phone", "notify", "Title", "Text", "--progress", "zz"],
        &["--as-phone", "notify", "--remove", "--key", "k1"],
        &["--as-phone", "notify", "--remove"],
    ];
    for args in cases {
        t.run("node", &node, args);
    }
    assert_transcript("fresh", FRESH, &t.out);
}

#[test]
fn commands_from_a_pc_to_a_phone() {
    let (pair, mut t) = pair("pc-to-phone", Side::Pc);
    let phone = start_demo_phone(&pair);
    let pc = &pair.pc;
    let addr = pair.phone_addr.to_string();
    t.name(&addr, "<phone-addr>");
    let hello = pair.tmp.path().join("hello.txt");
    std::fs::write(&hello, "hello\n").expect("write hello.txt");
    let hello = hello.to_str().unwrap();
    let out = pair.tmp.path().join("mirror.h264");
    let out = out.to_str().unwrap();

    let cases: &[&[&str]] = &[
        &["connect", PHONE, &addr],
        &["devices"],
        &["caps", PHONE],
        &["toggle", PHONE],
        &["toggle", PHONE, "storage", "on"],
        &["toggle", PHONE, "storage"],
        &["toggle", PHONE, "nope"],
        &["toggles", PHONE],
        &["toggles", PHONE, "set", "flashlight", "on"],
        &["toggles", PHONE, "set", "flashlight", "maybe"],
        &["ring", PHONE],
        &["ring", PHONE, "--off"],
        &["clip", PHONE, "hello from the PC"],
        &["clip", PHONE, "--image", hello],
        &["act", PHONE, "chat|whatsapp|maya", "read"],
        &["dismiss", PHONE, "chat|whatsapp|maya"],
        &["act", PHONE, "chat|signal|weekend", "reply", "--reply", "On my way"],
        &["open", PHONE, "https://example.com/page"],
        &["open", PHONE, "https://www.youtube.com/watch?v=abc", "--at-seconds", "42"],
        &["media", PHONE, "pause"],
        &["media", PHONE, "seek", "--position", "5"],
        &["input", PHONE, "tap", "0.5", "0.5"],
        &["input", PHONE, "swipe", "0.1", "0.1", "0.9", "0.9"],
        &["input", PHONE, "scroll", "0.5", "0.5", "1"],
        &["input", PHONE, "type", "hi"],
        &["input", PHONE, "key", "NOPE"],
        &["apps", PHONE],
        &["mirror", PHONE, out, "--seconds", "1"],
        &["power", PHONE, "lock"],
        &["record", PHONE],
        &["remote", PHONE, "move", "1", "1"],
    ];
    for args in cases {
        t.run("pc", pc, args);
    }
    let shown = phone.kill();
    t.note(&format!("==> what the phone printed <==\n{shown}\n"));
    assert_transcript("pc-to-phone", PC_TO_PHONE, &t.out);
}

#[test]
fn phone_data_and_files_from_a_pc() {
    let (pair, mut t) = pair("phone-data", Side::Pc);
    // The phone lets this PC into its storage before it starts.
    t.run("phone", &pair.phone, &["toggle", PC, "storage", "on"]);
    let phone = start_demo_phone(&pair);
    let pc = &pair.pc;
    let addr = pair.phone_addr.to_string();
    t.name(&addr, "<phone-addr>");
    let hello = pair.tmp.path().join("hello.txt");
    std::fs::write(&hello, "hello\n").expect("write hello.txt");
    let hello = hello.to_str().unwrap();
    // One is there already, in a folder of its own.
    let got = pair.tmp.path().join("got").join("got.txt");
    std::fs::create_dir(got.parent().unwrap()).expect("make a folder for it");
    std::fs::write(&got, "older and longer\n").expect("write got.txt");
    let got_arg = got.to_str().unwrap();
    let thumbs = pair.tmp.path().join("thumbs");
    let thumbs = thumbs.to_str().unwrap();

    let cases: &[&[&str]] = &[
        &["connect", PHONE, &addr],
        &["sms", PHONE, "threads"],
        &["sms", PHONE, "threads", "--limit", "2"],
        &["sms", PHONE, "show", "1"],
        &["sms", PHONE, "send", "+15550100", "See you there"],
        &["call", PHONE],
        &["call", PHONE, "+15550100"],
        &["contacts", PHONE],
        &["contacts", PHONE, "sam"],
        &["photos", PHONE, "albums"],
        &["photos", PHONE, "list", "--limit", "3"],
        &["photos", PHONE, "list", "--album", "bucket:trips"],
        &["photos", PHONE],
        &["photos", PHONE, "thumbs", "media:demo-1", "--out", thumbs],
        &["photos", PHONE, "get", "media:demo-1"],
        &["storage", PHONE, "ls"],
        &["storage", PHONE, "ls", "DCIM"],
        &["storage", PHONE, "mkdir", "Notes"],
        &["storage", PHONE, "put", hello, "Notes/hello.txt"],
        &["storage", PHONE, "get", "Notes/hello.txt", got_arg],
        &["storage", PHONE, "mv", "Notes/hello.txt", "Notes/hi.txt"],
        &["storage", PHONE, "ls", "Notes"],
        &["storage", PHONE, "rm", "Notes/hi.txt"],
        &["storage", PHONE, "ls", "Notes"],
        &["send", PHONE, hello],
        &["link-test"],
        &["unpair", PHONE],
        &["devices", "--wait", "0"],
    ];
    for args in cases {
        t.run("pc", pc, args);
    }
    assert_eq!(std::fs::read_to_string(&got).expect("the file from the phone"), "hello\n");
    let beside = std::fs::read_dir(got.parent().unwrap()).unwrap().count();
    assert_eq!(beside, 1, "nothing is left beside it");
    let shown = phone.kill();
    t.note(&format!("==> what the phone printed <==\n{shown}\n"));
    assert_transcript("phone-data", PHONE_DATA, &t.out);
}

#[test]
fn commands_from_a_phone_to_a_pc() {
    let (pair, mut t) = pair("phone-to-pc", Side::Phone);
    // The PC lets the phone send remote input, then plays a song on a fixed port.
    t.run("pc", &pair.pc, &["toggle", PHONE, "remote_input", "on"]);
    let pc_port = free_port();
    let pc_port_arg = pc_port.to_string();
    let mut pc = Running::start(&pair.pc, &["--name", PC, "--port", &pc_port_arg, "play", "Test Song"]);
    pc.wait_for("Ctrl+C to stop");
    let pc_addr = SocketAddr::new(pair.phone_addr.ip(), pc_port).to_string();
    t.name(&pc_addr, "<pc-addr>");
    let phone = &pair.phone;
    let picture = pair.tmp.path().join("IMG_0001.jpg");
    std::fs::write(&picture, [0xff, 0xd8, 0xff, 0xd9]).expect("write the picture");
    let picture = picture.to_str().unwrap();
    let video = pair.tmp.path().join("one-frame.h264");
    std::fs::write(&video, ONE_FRAME).expect("write the video");
    let video = video.to_str().unwrap();
    let out = pair.tmp.path().join("watch.h264");
    let out = out.to_str().unwrap();

    let cases: &[&[&str]] = &[
        &["connect", PC, &pc_addr],
        &["deck", PC],
        &["deck", PC, "press", "play_pause"],
        &["deck", PC, "press", "nope"],
        &["deck", PC, "volume", "40"],
        &["deck", PC, "mute", "on"],
        &["media", PC, "next"],
        &["media", PC, "play", "--player", "cli.player"],
        &["open", PC, "https://example.com/from-phone"],
        &["power", PC, "lock"],
        &["wake", PC],
        &["--as-phone", "remote", PC, "move", "5", "-5"],
        &["--as-phone", "remote", PC, "click", "right"],
        &["--as-phone", "remote", PC, "scroll", "0", "1"],
        &["--as-phone", "remote", PC, "type", "hi"],
        &["--as-phone", "remote", PC, "key", "a", "--ctrl", "--shift"],
        &["--as-phone", "remote", PC, "slide", "next"],
        &["--as-phone", "remote", PC, "laser", "0.5", "0.5"],
        &["--as-phone", "remote", PC, "laser", "--off"],
        &["--as-phone", "record", PC, "--duration", "1", "--marker", "500:Start"],
        &["--as-phone", "mic", PC, "--wait", "1"],
        &["--as-phone", "watch", PC, out, "--wait", "1"],
    ];
    for args in cases {
        t.run("phone", phone, args);
    }

    // Two that stay online: they're pinned up to the line that says they're
    // ready. The webcam runs until its first frame reaches the PC.
    let args = &["--as-phone", "photo", picture];
    let mut running = Running::start(phone, args);
    let shown = until_line(&running.wait_for("Ctrl+C to stop"), "Ctrl+C to stop");
    drop(running.kill());
    t.record("phone", args, &Ran { code: 0, stdout: shown, stderr: String::new() });
    let args = &["--as-phone", "webcam", video, "--to", PC];
    let mut running = Running::start(phone, args);
    let shown = until_line(&running.wait_for("Ctrl+C to stop"), "Ctrl+C to stop");
    pc.wait_for("Webcam frame #1 ");
    drop(running.kill());
    t.record("phone", args, &Ran { code: 0, stdout: shown, stderr: String::new() });
    t.note("(both stopped)\n");

    // The PC printed each frame it got; the first one is the pin.
    let shown = until_line(&pc.kill(), "Webcam frame #1 ");
    t.note(&format!("==> what the PC printed <==\n{shown}\n"));
    assert_transcript("phone-to-pc", PHONE_TO_PC, &t.out);
}

/// One H.264 access unit: a delimiter and an IDR slice header.
const ONE_FRAME: &[u8] = &[0, 0, 0, 1, 9, 0x10, 0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00];

/// `text` up to the end of the first line holding `needle`.
fn until_line(text: &str, needle: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        out.push_str(line);
        out.push('\n');
        if line.contains(needle) {
            break;
        }
    }
    out
}

#[test]
fn long_running_commands_start() {
    let tmp = tempfile::Builder::new().prefix("nl-long-").tempdir().expect("temp dir");
    let video = tmp.path().join("one-frame.h264");
    std::fs::write(&video, ONE_FRAME).expect("write the video");
    let video = video.to_str().unwrap().to_owned();
    let cases: Vec<Vec<String>> = [
        &["run"][..],
        &["photos"],
        &["calls"],
        &["calls", "--auto", "answer"],
        &["play", "Test Song", "--artist", "Test Band", "--length", "90"],
        &["--as-phone", "texts"],
        &["--as-phone", "demo", "--photos", "2", "--messages", "1"],
        &["--as-phone", "incoming-call", "+15550123", "--caller", "Sam"],
        &["--as-phone", "notify", "Title", "Text", "--reply", "--also", "Mail|Inbox|2 new"],
        &["--as-phone", "notify", "Upload", "Halfway", "--progress", "50/100", "--chip", "50%"],
        &["--as-phone", "screen", &video, "--width", "2", "--height", "2"],
        &["--as-phone", "webcam", &video],
    ]
    .iter()
    .map(|args| args.iter().map(|a| (*a).to_owned()).collect())
    .collect();

    // Each on a node of its own, all at once.
    let shown: Vec<(Vec<String>, String)> = thread::scope(|scope| {
        let handles: Vec<_> = cases
            .iter()
            .enumerate()
            .map(|(n, args)| {
                let dir = tmp.path().join(format!("node{n}"));
                scope.spawn(move || {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    let mut running = Running::start(&dir, &args);
                    let shown = until_line(&running.wait_for("Ctrl+C to stop"), "Ctrl+C to stop");
                    drop(running.kill());
                    shown
                })
            })
            .collect();
        cases.iter().cloned().zip(handles.into_iter().map(|h| h.join().expect("case thread"))).collect()
    });

    let mut t = Transcript::new(tmp.path());
    for (args, out) in &shown {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        t.record("node", &args, &Ran { code: 0, stdout: out.clone(), stderr: String::new() });
    }
    assert_transcript("long-running", LONG_RUNNING, &t.out);
}

#[test]
fn daemon_forwarding() {
    let tmp = tempfile::Builder::new().prefix("nl-daemon-").tempdir().expect("temp dir");
    let dir = tmp.path().join("server");
    let config = tmp.path().join("node.toml");
    let inbox = tmp.path().join("inbox");
    std::fs::write(
        &config,
        format!(
            "name = \"Test Server\"\nlan = false\n\n[files]\nfolder = {:?}\n",
            inbox.to_str().unwrap().replace('\\', "/")
        ),
    )
    .expect("write node.toml");
    let hello = tmp.path().join("hello.txt");
    std::fs::write(&hello, "hello\n").expect("write hello.txt");
    let hello = hello.to_str().unwrap();
    let mut t = Transcript::new(tmp.path());

    let daemon = Running::start(&dir, &["daemon", "--config", config.to_str().unwrap()]);
    // It says it's running on stderr; then it answers on its control channel.
    let deadline = Instant::now() + READY_LIMIT;
    let id = loop {
        // The whole line, which can come in pieces.
        let said = daemon.stderr();
        let id = said.split_once("NectarLink is running as Test Server (").and_then(|(_, rest)| {
            let (line, _) = rest.split_once('\n')?;
            Some(line.split_once(')')?.0.to_owned())
        });
        if let Some(id) = id {
            break id;
        }
        assert!(Instant::now() < deadline, "the daemon didn't start:\n{said}");
        thread::sleep(Duration::from_millis(20));
    };
    t.name(&id, "<server-id>");
    t.name(env!("CARGO_PKG_VERSION"), "<version>");

    let cases: &[&[&str]] = &[
        &["status"],
        &["id"],
        &["devices"],
        &["ring", "nope"],
        &["send", "nope", hello],
        &["clip", "nope", "hi"],
        &["toggle", "nope"],
        &["toggle", "nope", "clipboard", "off"],
        &["unpair", "nope"],
        &["caps", "nope"],
        &["run"],
        &["--as-phone", "status"],
        &["stop"],
    ];
    for args in cases {
        t.run("server", &dir, args);
    }
    let stopped = daemon.finish();
    t.note(&format!(
        "==> the daemon <==\n[exit {}]\n--- stderr\n{}\n",
        stopped.code,
        t.normalize(&stopped.stderr)
    ));
    t.run("server", &dir, &["status"]);
    assert_transcript("daemon", DAEMON, &t.out);
}

// ---- Golden transcripts ----

const FRESH: &str = r##"==> [node] nectarlink id <==
[exit 0]
--- stdout
Device ID: <node-id>
Address:   <addr>
--- stderr

==> [node] nectarlink devices --wait 0 <==
[exit 0]
--- stdout
No paired devices. Run `nectarlink pair` to pair one.
--- stderr

==> [node] nectarlink status <==
[exit 1]
--- stdout
No NectarLink daemon is running. Start one with `nectarlink daemon`.
--- stderr

==> [node] nectarlink stop <==
[exit 1]
--- stdout
No NectarLink daemon is running. Start one with `nectarlink daemon`.
--- stderr

==> [node] nectarlink nearby --wait 0 <==
[exit 0]
--- stdout
Looking for devices on this network for 0s…
No devices found. Make sure the other device is showing its pairing screen.
--- stderr

==> [node] nectarlink nearby nope <==
[exit 1]
--- stdout
--- stderr
Error: "nope" is not a device ID

Caused by:
    invalid device ID

==> [node] nectarlink join bad <==
[exit 1]
--- stdout
Pairing…
--- stderr
Error: pairing failed

Caused by:
    0: invalid pairing link: not a NectarLink pairing link
    1: not a NectarLink pairing link

==> [node] nectarlink join nectarlink://pair?v=0 <==
[exit 1]
--- stdout
Pairing…
--- stderr
Error: pairing failed

Caused by:
    0: invalid pairing link: pairing link is missing device ID
    1: pairing link is missing device ID

==> [node] nectarlink ring nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink ring nope --off <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink send nope <tmp>/hello.txt <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink record nope <==
[exit 1]
--- stdout
--- stderr
Error: voice recordings are sent by phones: add --as-phone

==> [node] nectarlink --as-phone record nope --marker bad <==
[exit 1]
--- stdout
--- stderr
Error: invalid marker timestamp in ms: "bad"

Caused by:
    invalid digit found in string

==> [node] nectarlink --as-phone record nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink clip nope hi <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink clip nope --image <tmp>/not-media.bin <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink dismiss nope k1 <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink act nope k1 read <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink connect nope 192.0.2.1:1 <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink unpair nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink link-test <==
[exit 1]
--- stdout
--- stderr
Error: no paired device; pair one first

==> [node] nectarlink link-test nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink caps nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink toggle nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink toggle nope clipboard on <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink toggles nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink toggles nope set flashlight maybe <==
[exit 1]
--- stdout
--- stderr
Error: flashlight takes `on` or `off`

==> [node] nectarlink toggles nope set dnd on <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink photos nope albums <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink photos nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink input nope tap 1 1 <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink remote nope move 1 1 <==
[exit 1]
--- stdout
--- stderr
Error: remote input is sent by phones: add --as-phone

==> [node] nectarlink --as-phone remote nope move 1 1 <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink deck nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink deck nope press play_pause <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink deck nope volume 10 <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink deck nope mute on <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink storage nope ls <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink apps nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink mirror nope <tmp>/out.bin <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink mic nope <==
[exit 1]
--- stdout
--- stderr
Error: phones lend their microphone: add --as-phone

==> [node] nectarlink --as-phone mic nope --wav <tmp>/not-media.bin <==
[exit 1]
--- stdout
--- stderr
Error: the WAV must be 16-bit mono at 48 kHz

==> [node] nectarlink --as-phone mic nope --wait 1 <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink watch nope <tmp>/out.bin <==
[exit 1]
--- stdout
--- stderr
Error: phones watch what a PC plays: add --as-phone

==> [node] nectarlink --as-phone watch nope <tmp>/out.bin <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink screen <tmp>/not-media.bin --width 2 --height 2 <==
[exit 1]
--- stdout
--- stderr
Error: screens are shared by phones: add --as-phone

==> [node] nectarlink --as-phone screen <tmp>/missing.bin --width 2 --height 2 <==
[exit 1]
--- stdout
--- stderr
Error: can't read the video

Caused by:
    <os error 2>

==> [node] nectarlink --as-phone screen <tmp>/not-media.bin --width 2 --height 2 <==
[exit 1]
--- stdout
--- stderr
Error: no access unit delimiters in the video

==> [node] nectarlink webcam <tmp>/not-media.bin <==
[exit 1]
--- stdout
--- stderr
Error: webcams are shared by phones: add --as-phone

==> [node] nectarlink --as-phone webcam <tmp>/missing.bin <==
[exit 1]
--- stdout
--- stderr
Error: can't read the video

Caused by:
    <os error 2>

==> [node] nectarlink --as-phone webcam <tmp>/not-media.bin <==
[exit 1]
--- stdout
--- stderr
Error: no access unit delimiters in the video

==> [node] nectarlink texts <==
[exit 1]
--- stdout
--- stderr
Error: texts are on phones: add --as-phone

==> [node] nectarlink incoming-call <==
[exit 1]
--- stdout
--- stderr
Error: calls are on phones: add --as-phone

==> [node] nectarlink demo <==
[exit 1]
--- stdout
--- stderr
Error: the demo is a phone: add --as-phone

==> [node] nectarlink sms nope threads <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink call nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink contacts nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink power nope lock <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink wake nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink open nope https://example.com <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink media nope play <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [node] nectarlink photo <tmp>/hello.txt <==
[exit 1]
--- stdout
--- stderr
Error: photos come from phones: add --as-phone

==> [node] nectarlink --as-phone photo <tmp>/missing.bin <==
[exit 1]
--- stdout
--- stderr
Error: can't read the picture

Caused by:
    <os error 2>

==> [node] nectarlink --as-phone photo <tmp>/hello.txt <==
[exit 1]
--- stdout
--- stderr
Error: pair with a PC first

==> [node] nectarlink notify Title Text <==
[exit 1]
--- stdout
--- stderr
Error: notifications come from phones: add --as-phone

==> [node] nectarlink --as-phone notify Title Text --also bad <==
[exit 1]
--- stdout
--- stderr
Error: --also takes "App|Title|Text"

==> [node] nectarlink --as-phone notify Title Text --progress zz <==
[exit 1]
--- stdout
--- stderr
Error: --progress takes <cur>/<max>, got "zz"

==> [node] nectarlink --as-phone notify --remove --key k1 <==
[exit 0]
--- stdout
Removed notification k1.
--- stderr

==> [node] nectarlink --as-phone notify --remove <==
[exit 0]
--- stdout
Removed notification cli|live.
--- stderr

"##;

const PC_TO_PHONE: &str = r##"==> [pc] nectarlink --name "Test PC" join <link> <==
[exit 0]
--- stdout
Pairing…
✓ Paired.
--- stderr

==> [phone] nectarlink --as-phone --name "Test Phone" --port <port> pair <==
[exit 0]
--- stdout
<QR code>

Scan this code in the NectarLink app, or run on another machine:
  nectarlink join "<link>"

Waiting for a device (pairing mode ends in 5 minutes)…
✓ Paired with Test PC.
--- stderr

==> [pc] nectarlink connect "Test Phone" <phone-addr> <==
[exit 0]
--- stdout
✓ Connected.
--- stderr

==> [pc] nectarlink devices <==
[exit 0]
--- stdout
Test Phone               Phone      online (Lan, <n> ms)  <phone-id>
--- stderr

==> [pc] nectarlink caps "Test Phone" <==
[exit 0]
--- stdout

Device
  device.find_phone              ✓ available
  device.battery                 ✓ available
  device.unlock                  🔒 allow unlock <here or on the phone>
  device.unlock_from_phone       🔒 allow unlock <here or on the phone>
  device.pc_actions              🔒 update the app on the PC · ~2 min
  device.pc_hibernate            🔒 update the app on the PC · ~2 min
  device.pc_shutdown             🔒 update the app on the PC · ~2 min
  device.pc_restart              🔒 update the app on the PC · ~2 min
  device.pc_screen_off           🔒 update the app on the PC · ~2 min
  device.pc_brightness           🔒 update the app on the PC · ~2 min
  device.links_to_pc             ✓ available
  device.links_to_phone          ✓ available
  device.wifi_share              🔒 update the app on the phone · ~2 min
  toggles.dnd                    ✓ available
  toggles.ringer                 ✓ available
  toggles.flashlight             ✓ available
  toggles.volume                 ✓ available
  toggles.volumes                ✓ available
  toggles.brightness             ✓ available
  toggles.auto_brightness        ✓ available
  toggles.wifi                   🔒 raise the phone to Elevated · ~2 min
  toggles.bluetooth              🔒 raise the phone to Elevated · ~2 min
  toggles.location               🔒 raise the phone to Elevated · ~2 min

Notifications
  notifications.mirror           ✓ available
  notifications.reply            ✓ available
  notifications.sensitive        🔒 raise the phone to Elevated · ~2 min

Messages
  messages.sms                   ✓ available
  messages.backup                🔒 allow backup <here or on the phone>
  contacts.backup                🔒 allow contacts_backup <here or on the phone>

Calls
  calls.alerts                   ✓ available
  calls.control                  ✓ available
  calls.log                      ✓ available
  calls.dial                     ✓ available
  calls.audio                    🔒 raise the phone to Elevated · ~2 min
  calls.audio_app                🔒 raise the phone to Elevated · ~2 min
  calls.audio_test               🔒 update the app on the phone · ~2 min
  contacts.read                  ✓ available

Clipboard
  clipboard.pc_to_phone          ✓ available
  clipboard.auto_phone_to_pc     ◐ partial (clipboard.limit.manual); unlock: raise the phone to Elevated · ~2 min

Files
  files.send                     ✓ available
  files.recent_photos            ✓ available
  files.recordings               ✓ available
  files.storage                  🔒 allow storage <here or on the phone>
  files.browse_phone             ✓ available

Mirroring
  mirroring.view                 🔒 update the app on the phone · ~2 min
  mirror.windows                 🔒 update the app on the PC · ~2 min
  mirror.camera                  🔒 update the app on the PC · ~2 min
  mirroring.control              🔒 raise the phone to Assist · ~1 min
  mirroring.app_windows          🔒 raise the phone to Elevated · ~2 min
  mirroring.audio                🔒 raise the phone to Elevated · ~2 min
  mirroring.app_uninstall        🔒 raise the phone to Elevated · ~2 min
  mirroring.app_manage           🔒 raise the phone to Elevated · ~2 min
  mirroring.app_list_all         🔒 raise the phone to Elevated · ~2 min
  mirroring.key_mapping          🔒 update the app on the phone · ~2 min
  mirroring.view_from_phone      🔒 update the app on the phone · ~2 min
  mirroring.sound_from_phone     🔒 update the app on the phone · ~2 min
  mirroring.sound                🔒 update the app on the phone · ~2 min

Media
  media.phone_control            ✓ available
  media.pc_control               🔒 update the app on the PC · ~2 min
  media.play_on_phone            🔒 update the app on the PC · ~2 min
  media.pc_audio                 ✓ available

Camera
  camera.webcam                  🔒 grant the camera permission on the phone
  camera.webcam_screen           🔒 update the app on the phone · ~2 min

Media
  media.phone_mic                🔒 update the app on the phone · ~2 min

Camera
  camera.continuity              ✓ available

Input
  input.remote                   🔒 update the app on the PC · ~2 min
  input.gamepad                  🔒 update the app on the PC · ~2 min
  input.gestures                 🔒 update the app on the PC · ~2 min
  input.hold                     🔒 update the app on the PC · ~2 min
  input.magnifier                🔒 update the app on the PC · ~2 min
  input.deck                     ✓ available
  input.pen                      🔒 update the app on the PC · ~2 min

Remote
  remote.pc_files                🔒 turn on Away mode
--- stderr

==> [pc] nectarlink toggle "Test Phone" <==
[exit 0]
--- stdout
notifications    on
messages         on
calls            on
call_audio       on
contacts         on
clipboard        on
clipboard_receive on
files            on
links            on
media            on
photos           on
recordings       on
toggles          on
pc_actions       on
mirroring        on
phone_screen     on
webcam           on
mic              on
storage          off
pc_mirror        off
pc_camera        off
pc_screen        off
remote_input     off
commands         off
remote_files     off
pc_folders       off
unlock           off
backup           off
contacts_backup  off
wifi_share       on
--- stderr

==> [pc] nectarlink toggle "Test Phone" storage on <==
[exit 0]
--- stdout
storage is now on
--- stderr

==> [pc] nectarlink toggle "Test Phone" storage <==
[exit 0]
--- stdout
storage is now off
--- stderr

==> [pc] nectarlink toggle "Test Phone" nope <==
[exit 1]
--- stdout
--- stderr
Error: unknown toggle "nope"; run without a name to list them

==> [pc] nectarlink toggles "Test Phone" <==
[exit 0]
--- stdout
dnd          off
ringer       ring
flashlight   off
volume       60%
brightness   70%
wifi         on          (🔒 raise the phone to Elevated · ~2 min)
bluetooth    on          (🔒 raise the phone to Elevated · ~2 min)
location     on          (🔒 raise the phone to Elevated · ~2 min)
--- stderr

==> [pc] nectarlink toggles "Test Phone" set flashlight on <==
[exit 0]
--- stdout
flashlight set to on.
--- stderr

==> [pc] nectarlink toggles "Test Phone" set flashlight maybe <==
[exit 1]
--- stdout
--- stderr
Error: flashlight takes `on` or `off`

==> [pc] nectarlink ring "Test Phone" <==
[exit 0]
--- stdout
Ringing…
--- stderr

==> [pc] nectarlink ring "Test Phone" --off <==
[exit 0]
--- stdout
Stopped ringing.
--- stderr

==> [pc] nectarlink clip "Test Phone" "hello from the PC" <==
[exit 0]
--- stdout
Sent.
--- stderr

==> [pc] nectarlink clip "Test Phone" --image <tmp>/hello.txt <==
[exit 1]
--- stdout
--- stderr
Error: only PNG and JPEG images can go on the clipboard

==> [pc] nectarlink act "Test Phone" chat|whatsapp|maya read <==
[exit 0]
--- stdout
Done.
--- stderr

==> [pc] nectarlink dismiss "Test Phone" chat|whatsapp|maya <==
[exit 0]
--- stdout
Dismissed.
--- stderr

==> [pc] nectarlink act "Test Phone" chat|signal|weekend reply --reply "On my way" <==
[exit 0]
--- stdout
Done.
--- stderr

==> [pc] nectarlink open "Test Phone" https://example.com/page <==
[exit 0]
--- stdout
Opened.
--- stderr

==> [pc] nectarlink open "Test Phone" https://www.youtube.com/watch?v=abc --at-seconds 42 <==
[exit 0]
--- stdout
Opened.
--- stderr

==> [pc] nectarlink media "Test Phone" pause <==
[exit 0]
--- stdout
Done (cli.player).
--- stderr

==> [pc] nectarlink media "Test Phone" seek --position 5 <==
[exit 0]
--- stdout
Done (cli.player).
--- stderr

==> [pc] nectarlink input "Test Phone" tap 0.5 0.5 <==
[exit 0]
--- stdout
Sent.
--- stderr

==> [pc] nectarlink input "Test Phone" swipe 0.1 0.1 0.9 0.9 <==
[exit 0]
--- stdout
Sent.
--- stderr

==> [pc] nectarlink input "Test Phone" scroll 0.5 0.5 1 <==
[exit 0]
--- stdout
Sent.
--- stderr

==> [pc] nectarlink input "Test Phone" type hi <==
[exit 0]
--- stdout
Sent.
--- stderr

==> [pc] nectarlink input "Test Phone" key NOPE <==
[exit 1]
--- stdout
--- stderr
Error: not sent

Caused by:
    protocol error: invalid input

==> [pc] nectarlink apps "Test Phone" <==
[exit 1]
--- stdout
--- stderr
Error: no apps

Caused by:
    not supported by the other device

==> [pc] nectarlink mirror "Test Phone" <tmp>/mirror.h264 --seconds 1 <==
[exit 1]
--- stdout
--- stderr
Error: the phone didn't ask its user

Caused by:
    not supported by the other device

==> [pc] nectarlink power "Test Phone" lock <==
[exit 1]
--- stdout
--- stderr
Error: the PC didn't do it

Caused by:
    not supported by the other device

==> [pc] nectarlink record "Test Phone" <==
[exit 1]
--- stdout
--- stderr
Error: voice recordings are sent by phones: add --as-phone

==> [pc] nectarlink remote "Test Phone" move 1 1 <==
[exit 1]
--- stdout
--- stderr
Error: remote input is sent by phones: add --as-phone

==> what the phone printed <==
Showing sample content to paired PCs.
Playing "Golden Hour Drive". Paired devices can control it; Ctrl+C to stop.
Phone flashlight is now on.
<bell>🔔 Ringing! (stop it from the other device)
🔕 Stopped ringing.
Clipboard from a paired device: hello from the PC
The PC ran action read of chat|whatsapp|maya
The PC dismissed chat|whatsapp|maya
The PC replied to chat|signal|weekend: On my way
A paired device sent a link: https://example.com/page
A paired device sent a link: https://www.youtube.com/watch?v=abc&t=42
A paired device asked cli.player to pause
A paired device asked cli.player to seek to 0:05

"##;

const PHONE_DATA: &str = r##"==> [pc] nectarlink --name "Test PC" join <link> <==
[exit 0]
--- stdout
Pairing…
✓ Paired.
--- stderr

==> [phone] nectarlink --as-phone --name "Test Phone" --port <port> pair <==
[exit 0]
--- stdout
<QR code>

Scan this code in the NectarLink app, or run on another machine:
  nectarlink join "<link>"

Waiting for a device (pairing mode ends in 5 minutes)…
✓ Paired with Test PC.
--- stderr

==> [phone] nectarlink toggle "Test PC" storage on <==
[exit 0]
--- stdout
storage is now on
--- stderr

==> [pc] nectarlink connect "Test Phone" <phone-addr> <==
[exit 0]
--- stdout
✓ Connected.
--- stderr

==> [pc] nectarlink sms "Test Phone" threads <==
[exit 0]
--- stdout
[4] JD-BANK · 1 unread: 243928 is your one time password (OTP). Do not share it.
[1] Sam Rivera (+15550100) · 2 unread: Perfect. I'll book a table 🍜
[2] +15550123 · 2 unread: Track it at https://example.com/track?id=42.
[3] Alex (+15550188) · 1 unread: Sure, uploading them now
--- stderr

==> [pc] nectarlink sms "Test Phone" threads --limit 2 <==
[exit 0]
--- stdout
[4] JD-BANK · 1 unread: 243928 is your one time password (OTP). Do not share it.
[1] Sam Rivera (+15550100) · 2 unread: Perfect. I'll book a table 🍜
--- stderr

==> [pc] nectarlink sms "Test Phone" show 1 <==
[exit 0]
--- stdout
← +15550100: Are we still on for dinner tonight?
→ +15550100: Yes! 7:30 at the usual place (sent)
← +15550100: Perfect. I'll book a table 🍜
--- stderr

==> [pc] nectarlink sms "Test Phone" send +15550100 "See you there" <==
[exit 0]
--- stdout
Sent.
--- stderr

==> [pc] nectarlink call "Test Phone" <==
[exit 0]
--- stdout
✕ missed Sam Rivera (+15550100)
↙ incoming Alex Chen (+15550188) · 4:14
↗ outgoing Mom (+15550199) · 10:12
✕ missed +15550123
↗ outgoing Jordan Patel (+15550155) · 1:35
⊘ rejected +15550190
↙ incoming Priya Nair (+15550172) · 3:00
SIMs: none listed
--- stderr

==> [pc] nectarlink call "Test Phone" +15550100 <==
[exit 0]
--- stdout
Calling +15550100…
--- stderr

==> [pc] nectarlink contacts "Test Phone" <==
[exit 0]
--- stdout
★ Alex Chen · +15550188 (Mobile)
★ Mom · +15550199 (Mobile)
★ Sam Rivera · +15550100 (Mobile), +15550144 (Work)
  City Bakery · +15550130 (Work)
  Jordan Patel · +15550155 (Mobile), +15550156 (Home)
  Priya Nair · +15550172 (Mobile)
--- stderr

==> [pc] nectarlink contacts "Test Phone" sam <==
[exit 0]
--- stdout
★ Sam Rivera · +15550100 (Mobile), +15550144 (Work)
--- stderr

==> [pc] nectarlink photos "Test Phone" albums <==
[exit 0]
--- stdout
bucket:camera                6  Camera (cover media:demo-1)
bucket:screenshots           2  Screenshots (cover media:demo-5)
bucket:trips                 4  Weekend Trip (cover media:demo-7)
--- stderr

==> [pc] nectarlink photos "Test Phone" list --limit 3 <==
[exit 0]
--- stdout
media:demo-1            9290 B  <ms>  IMG_20260406_184210.jpg 1920x1440 [bucket:camera]
media:demo-2            9306 B  <ms>  IMG_20260406_161504.jpg 1920x1440 [bucket:camera]
media:demo-5            9276 B  <ms>  Screenshot_20260406_142011.jpg 1080x2400 [bucket:screenshots]
--- stderr

==> [pc] nectarlink photos "Test Phone" list --album bucket:trips <==
[exit 0]
--- stdout
media:demo-7            9296 B  <ms>  IMG_20260405_093015.jpg 1920x1440 [bucket:trips]
media:demo-8            9270 B  <ms>  IMG_20260403_174500.jpg 1920x1440 [bucket:trips]
media:demo-9            9292 B  <ms>  IMG_20260403_141130.jpg 1920x1440 [bucket:trips]
media:demo-10           9304 B  <ms>  IMG_20260403_112045.jpg 1920x1440 [bucket:trips]
--- stderr

==> [pc] nectarlink photos "Test Phone" <==
[exit 0]
--- stdout
media:demo-1            9290 B  <ms>  IMG_20260406_184210.jpg 1920x1440 [bucket:camera]
media:demo-2            9306 B  <ms>  IMG_20260406_161504.jpg 1920x1440 [bucket:camera]
media:demo-5            9276 B  <ms>  Screenshot_20260406_142011.jpg 1080x2400 [bucket:screenshots]
video:demo-1            9293 B  <ms>  VID_20260406_123000.mp4 1920x1080 video 0:18 [bucket:camera]
media:demo-3            9293 B  <ms>  IMG_20260405_191200.jpg 1920x1440 [bucket:camera]
media:demo-4            9295 B  <ms>  IMG_20260405_154022.jpg 1920x1440 [bucket:camera]
media:demo-6            9287 B  <ms>  Screenshot_20260405_110509.jpg 1080x2400 [bucket:screenshots]
media:demo-7            9296 B  <ms>  IMG_20260405_093015.jpg 1920x1440 [bucket:trips]
media:demo-8            9270 B  <ms>  IMG_20260403_174500.jpg 1920x1440 [bucket:trips]
media:demo-9            9292 B  <ms>  IMG_20260403_141130.jpg 1920x1440 [bucket:trips]
media:demo-10           9304 B  <ms>  IMG_20260403_112045.jpg 1920x1440 [bucket:trips]
media:demo-11           9259 B  <ms>  IMG_20260403_085012.jpg 1920x1440 [bucket:camera]
--- stderr

==> [pc] nectarlink photos "Test Phone" thumbs media:demo-1 --out <tmp>/thumbs <==
[exit 0]
--- stdout
media:demo-1 (1467 B) -> <tmp>/thumbs/media-demo-1.jpg
--- stderr

==> [pc] nectarlink photos "Test Phone" get media:demo-1 <==
[exit 0]
--- stdout
<tmp>/pc/received/IMG_20260406_184210.jpg
--- stderr

==> [pc] nectarlink storage "Test Phone" ls <==
[exit 0]
--- stdout
dir                 -  DCIM/
dir                 -  Documents/
dir                 -  Download/
dir                 -  Music/
--- stderr

==> [pc] nectarlink storage "Test Phone" ls DCIM <==
[exit 0]
--- stdout
dir                 -  Camera/
--- stderr

==> [pc] nectarlink storage "Test Phone" mkdir Notes <==
[exit 0]
--- stdout
Created Notes/
--- stderr

==> [pc] nectarlink storage "Test Phone" put <tmp>/hello.txt Notes/hello.txt <==
[exit 0]
--- stdout
Uploaded Notes/hello.txt (6 bytes).
--- stderr

==> [pc] nectarlink storage "Test Phone" get Notes/hello.txt <tmp>/got/got.txt <==
[exit 0]
--- stdout
Saved <tmp>/got/got.txt (6 bytes).
--- stderr

==> [pc] nectarlink storage "Test Phone" mv Notes/hello.txt Notes/hi.txt <==
[exit 0]
--- stdout
Renamed Notes/hello.txt -> Notes/hi.txt
--- stderr

==> [pc] nectarlink storage "Test Phone" ls Notes <==
[exit 0]
--- stdout
file           6 B  hi.txt
--- stderr

==> [pc] nectarlink storage "Test Phone" rm Notes/hi.txt <==
[exit 0]
--- stdout
Deleted Notes/hi.txt
--- stderr

==> [pc] nectarlink storage "Test Phone" ls Notes <==
[exit 0]
--- stdout
(empty)
--- stderr

==> [pc] nectarlink send "Test Phone" <tmp>/hello.txt <==
[exit 0]
--- stdout
Sent 1 file(s), 6 bytes.
--- stderr

==> [pc] nectarlink link-test <==
[exit 0]
--- stdout
Testing…
local network, round trip <n> ms (p95 <n> ms)<speed>
--- stderr

==> [pc] nectarlink unpair "Test Phone" <==
[exit 0]
--- stdout
✓ Unpaired.
--- stderr

==> [pc] nectarlink devices --wait 0 <==
[exit 0]
--- stdout
No paired devices. Run `nectarlink pair` to pair one.
--- stderr

==> what the phone printed <==
Showing sample content to paired PCs.
Playing "Golden Hour Drive". Paired devices can control it; Ctrl+C to stop.
A PC sent a text to +15550100: See you there
A PC started a call to +15550100.
A PC asked for gallery item media:demo-1; sending it.
Created folder Notes in phone storage.
Saved Notes/hello.txt (6 bytes) to phone storage.
Renamed Notes/hello.txt -> Notes/hi.txt in phone storage.
Deleted Notes/hi.txt from phone storage.

"##;

const PHONE_TO_PC: &str = r##"==> [pc] nectarlink --name "Test PC" join <link> <==
[exit 0]
--- stdout
Pairing…
✓ Paired.
--- stderr

==> [phone] nectarlink --as-phone --name "Test Phone" --port <port> pair <==
[exit 0]
--- stdout
<QR code>

Scan this code in the NectarLink app, or run on another machine:
  nectarlink join "<link>"

Waiting for a device (pairing mode ends in 5 minutes)…
✓ Paired with Test PC.
--- stderr

==> [pc] nectarlink toggle "Test Phone" remote_input on <==
[exit 0]
--- stdout
remote_input is now on
--- stderr

==> [phone] nectarlink connect "Test PC" <pc-addr> <==
[exit 0]
--- stdout
✓ Connected.
--- stderr

==> [phone] nectarlink deck "Test PC" <==
[exit 0]
--- stdout
State: vol=0% mic=n/a media=paused
Page 1: Main [main]
  play_pause         Play / pause           [media_play_pause, play, amber]  (Paused)
  prev_track         Previous               [media_previous, skip_previous, slate]
  next_track         Next                   [media_next, skip_next, slate]
  vol_down           Volume down            [volume_down, volume_down, teal]  (0%)
  vol_up             Volume up              [volume_up, volume_up, teal]  (0%)
  vol_mute           Mute audio             [volume_mute, volume_off, teal]  (0%)
  mic_mute           Mic mute               [mic_mute, mic, coral]  (No mic)
  show_desktop       Show desktop           [show_desktop, desktop, blue]
  switch_window      Switch window          [switch_window, switch_window, blue]
  screenshot         Screenshot             [screenshot, screenshot, violet]
  lock_pc            Lock PC                [lock_pc, lock, red]
--- stderr

==> [phone] nectarlink deck "Test PC" press play_pause <==
[exit 0]
--- stdout
Pressed play_pause.
--- stderr

==> [phone] nectarlink deck "Test PC" press nope <==
[exit 1]
--- stdout
--- stderr
Error: the PC refused deck tile "nope"

Caused by:
    it no longer exists

==> [phone] nectarlink deck "Test PC" volume 40 <==
[exit 0]
--- stdout
PC volume set to 40%.
--- stderr

==> [phone] nectarlink deck "Test PC" mute on <==
[exit 0]
--- stdout
PC speakers muted.
--- stderr

==> [phone] nectarlink media "Test PC" next <==
[exit 0]
--- stdout
Done (cli.player).
--- stderr

==> [phone] nectarlink media "Test PC" play --player cli.player <==
[exit 0]
--- stdout
Done (cli.player).
--- stderr

==> [phone] nectarlink open "Test PC" https://example.com/from-phone <==
[exit 0]
--- stdout
Opened.
--- stderr

==> [phone] nectarlink power "Test PC" lock <==
[exit 1]
--- stdout
--- stderr
Error: the PC didn't do it

Caused by:
    not supported by the other device

==> [phone] nectarlink wake "Test PC" <==
[exit 1]
--- stdout
--- stderr
Error: no Wake-on-LAN addresses stored for this PC (connect to it once with `pc_actions` on)

==> [phone] nectarlink --as-phone remote "Test PC" move 5 -5 <==
[exit 1]
--- stdout
--- stderr
Error: move not sent

Caused by:
    not supported by the other device

==> [phone] nectarlink --as-phone remote "Test PC" click right <==
[exit 1]
--- stdout
--- stderr
Error: the PC refused remote input

Caused by:
    not supported by the other device

==> [phone] nectarlink --as-phone remote "Test PC" scroll 0 1 <==
[exit 1]
--- stdout
--- stderr
Error: the PC refused remote input

Caused by:
    not supported by the other device

==> [phone] nectarlink --as-phone remote "Test PC" type hi <==
[exit 1]
--- stdout
--- stderr
Error: the PC refused remote input

Caused by:
    not supported by the other device

==> [phone] nectarlink --as-phone remote "Test PC" key a --ctrl --shift <==
[exit 1]
--- stdout
--- stderr
Error: the PC refused remote input

Caused by:
    not supported by the other device

==> [phone] nectarlink --as-phone remote "Test PC" slide next <==
[exit 1]
--- stdout
--- stderr
Error: the PC refused remote input

Caused by:
    not supported by the other device

==> [phone] nectarlink --as-phone remote "Test PC" laser 0.5 0.5 <==
[exit 1]
--- stdout
--- stderr
Error: laser not sent

Caused by:
    not supported by the other device

==> [phone] nectarlink --as-phone remote "Test PC" laser --off <==
[exit 1]
--- stdout
--- stderr
Error: the PC refused remote input

Caused by:
    not supported by the other device

==> [phone] nectarlink --as-phone record "Test PC" --duration 1 --marker 500:Start <==
[exit 0]
--- stdout
Sent 1 file(s), 874 bytes.
Sent voice recording with 1 marker(s).
--- stderr

==> [phone] nectarlink --as-phone mic "Test PC" --wait 1 <==
[exit 1]
--- stdout
Waiting for the PC to ask for the microphone.
--- stderr
Error: the PC didn't ask

==> [phone] nectarlink --as-phone watch "Test PC" <tmp>/watch.h264 --wait 1 <==
[exit 1]
--- stdout
Waiting for the PC to offer something to watch (Play on phone on its media card).
--- stderr
Error: no offer came

==> [phone] nectarlink --as-phone photo <tmp>/IMG_0001.jpg <==
[exit 0]
--- stdout
Announced to connected PCs that show photos.
Online as <phone-id>. Press Ctrl+C to stop.
--- stderr

==> [phone] nectarlink --as-phone webcam <tmp>/one-frame.h264 --to "Test PC" <==
[exit 0]
--- stdout
Sharing a 1280x720 webcam (1 frames) with PCs.
Online as <phone-id>. Press Ctrl+C to stop.
--- stderr

(both stopped)
==> what the PC printed <==
Playing "Test Song". Paired devices can control it; Ctrl+C to stop.
A paired device pressed deck tile play_pause
A paired device set PC audio: volume=Some(40) muted=None
A paired device set PC audio: volume=None muted=Some(true)
A paired device asked cli.player to next
A paired device asked cli.player to play
A paired device sent a link: https://example.com/from-phone
Webcam stream from <phone-short>: 1280x720 @ 30 fps (back, h264)
Webcam frame #1 from <phone-short>: keyframe (14 B, pts <n> us)

"##;

const LONG_RUNNING: &str = r##"==> [node] nectarlink run <==
[exit 0]
--- stdout
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink photos <==
[exit 0]
--- stdout
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink calls <==
[exit 0]
--- stdout
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink calls --auto answer <==
[exit 0]
--- stdout
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink play "Test Song" --artist "Test Band" --length 90 <==
[exit 0]
--- stdout
Playing "Test Song". Paired devices can control it; Ctrl+C to stop.
--- stderr

==> [node] nectarlink --as-phone texts <==
[exit 0]
--- stdout
Sharing sample conversations, contacts, and calls with paired PCs.
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink --as-phone demo --photos 2 --messages 1 <==
[exit 0]
--- stdout
Showing sample content to paired PCs.
Playing "Golden Hour Drive". Paired devices can control it; Ctrl+C to stop.
--- stderr

==> [node] nectarlink --as-phone incoming-call +15550123 --caller Sam <==
[exit 0]
--- stdout
Ringing on connected PCs (and on others when they connect).
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink --as-phone notify Title Text --reply --also "Mail|Inbox|2 new" <==
[exit 0]
--- stdout
Notification sent to connected PCs (and to others when they connect).
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink --as-phone notify Upload Halfway --progress 50/100 --chip 50% <==
[exit 0]
--- stdout
Notification sent to connected PCs (and to others when they connect).
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink --as-phone screen <tmp>/one-frame.h264 --width 2 --height 2 <==
[exit 0]
--- stdout
Sharing a 2x2 screen (1 frames) with PCs that ask.
Online as <id>. Press Ctrl+C to stop.
--- stderr

==> [node] nectarlink --as-phone webcam <tmp>/one-frame.h264 <==
[exit 0]
--- stdout
Sharing a 1280x720 webcam (1 frames) with PCs.
Online as <id>. Press Ctrl+C to stop.
--- stderr

"##;

const DAEMON: &str = r##"==> [server] nectarlink status <==
[exit 0]
--- stdout
NectarLink daemon Test Server (<version>)
Device ID:      <server-id>
Data folder:    <tmp>/server
Received files: <tmp>/inbox
Clipboard text: not taken

No paired devices. Run `nectarlink pair` to pair one.
--- stderr

==> [server] nectarlink id <==
[exit 0]
--- stdout
Device ID: <server-id>
Address:   <addr>
--- stderr

==> [server] nectarlink devices <==
[exit 0]
--- stdout
No paired devices. Run `nectarlink pair` to pair one.
--- stderr

==> [server] nectarlink ring nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [server] nectarlink send nope <tmp>/hello.txt <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [server] nectarlink clip nope hi <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [server] nectarlink toggle nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [server] nectarlink toggle nope clipboard off <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [server] nectarlink unpair nope <==
[exit 1]
--- stdout
--- stderr
Error: no paired device matches "nope"

==> [server] nectarlink caps nope <==
[exit 1]
--- stdout
--- stderr
Error: `nectarlink daemon` is running, and `caps` doesn't go through it yet. Stop the daemon, or pass --data-dir to use another identity.

==> [server] nectarlink run <==
[exit 1]
--- stdout
--- stderr
Error: `nectarlink daemon` is running, and `run` doesn't go through it yet. Stop the daemon, or pass --data-dir to use another identity.

==> [server] nectarlink --as-phone status <==
[exit 0]
--- stdout
NectarLink daemon Test Server (<version>)
Device ID:      <server-id>
Data folder:    <tmp>/server
Received files: <tmp>/inbox
Clipboard text: not taken

No paired devices. Run `nectarlink pair` to pair one.
--- stderr

==> [server] nectarlink stop <==
[exit 0]
--- stdout
The daemon is stopping.
--- stderr

==> the daemon <==
[exit 0]
--- stderr
NectarLink is running as Test Server (<server-id>). Received files go to <tmp>/inbox.
Nothing is paired yet: run `nectarlink pair` to pair a phone or PC.
NectarLink is stopping.

==> [server] nectarlink status <==
[exit 1]
--- stdout
No NectarLink daemon is running. Start one with `nectarlink daemon`.
--- stderr

"##;
