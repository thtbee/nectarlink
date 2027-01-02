// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What's known of a crash Rust never saw (a crash in Qt, a graphics driver,
//! Windows itself or the app's own C++): Windows' "Application Error" event
//! (ID 1000) in the Application log, which names the module that crashed, the
//! offset into it and the exception code, and the note the crashing process
//! left (`win::crash_note`, #1099) with the stack as module plus offset and
//! the thread. Read once, at startup, and only after a run that ended badly
//! with no record of its own.

use std::path::Path;

use nectarlink_core::diag::crash::{self, CrashRecord};

/// The crashing process's note, in the diagnostics folder.
const NOTE_FILE: &str = "native-crash.txt";
/// The note's first line.
const NOTE_HEADER: &str = "nectarlink-native-crash 1";
/// The most frames a record keeps: all that a note has (`win::crash_note`).
const MAX_FRAMES: usize = 16;
/// What a note can say of the memory at an address outside every module
/// (`win::crash_note`'s `memory_at`).
pub const MEMORY: [&str; 5] = ["none", "free", "reserved", "protected", "held"];
/// The longest `cause` line kept on a native crash record.
const MAX_CAUSE: usize = 200;

/// Called from `qtLogMessageHandler` in `cpp/app_helpers.cpp` when Qt logs a
/// `QtFatalMsg`, right before Qt calls `qAbort()` (`c0000409` on Windows,
/// which bypasses `SetUnhandledExceptionFilter`) (#1354).
///
/// # Safety
/// If `ptr` is non-null and `len > 0`, `ptr` must point to at least `len`
/// readable bytes valid for the duration of this call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nectarlink_note_qt_fatal(ptr: *const u8, len: usize) {
    let text = if ptr.is_null() || len == 0 {
        ""
    } else {
        // SAFETY: C++ passes a live UTF-8 buffer of `len` bytes for this call.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len.min(4096)) };
        std::str::from_utf8(bytes).unwrap_or("")
    };
    let cause = sanitize_qt_fatal(text);
    #[cfg(windows)]
    crate::platform::crash_note::note_fatal(&cause);
    #[cfg(not(windows))]
    {
        let at =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut record = native_record("Qt6Core", "Qt6Core", "qfatal", at, &crash::version());
        if !cause.is_empty() {
            record.cause = Some(cause);
        }
        crash::record(&record);
    }
}

/// Called from `endWithoutDisplay` in `cpp/frame_log.cpp` when Qt found no way
/// to open a window, before it ends the app: `x11_refused` and
/// `wayland_refused` say which displays it couldn't connect to. With no display
/// at all the app ends here with a plain line and code 1; otherwise this
/// returns and it stays a crash, as something is wrong with the app's files.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nectarlink_end_without_display(x11_refused: bool, wayland_refused: bool) {
    use std::io::Write;
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if !no_display(set("DISPLAY"), x11_refused, set("WAYLAND_DISPLAY"), wayland_refused) {
        if set("DISPLAY") && !x11_refused {
            // The display never got asked: Qt's X11 plugin didn't load (#1595).
            let _ = writeln!(
                std::io::stderr(),
                "nectarlink: a library for opening a window on X11 is missing. Install \
                 libxcb-cursor0 and libxkbcommon-x11-0 (Debian, Ubuntu, Mint) or \
                 xcb-util-cursor and libxkbcommon-x11 (Fedora, Arch), then start NectarLink again."
            );
        }
        return;
    }
    tracing::warn!(x11_refused, wayland_refused, "no display to open a window on");
    let _ = writeln!(
        std::io::stderr(),
        "nectarlink: there's no display to open a window on. Start NectarLink from your desktop."
    );
    crash::end_run();
    // SAFETY: ends the process at once. Qt is half started, so nothing of it may
    // be taken down first.
    unsafe { libc::_exit(1) }
}

/// Whether there's nowhere to open a window: of X11 and Wayland, each is either
/// not there or refused the app.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn no_display(x11: bool, x11_refused: bool, wayland: bool, wayland_refused: bool) -> bool {
    (!x11 || x11_refused) && (!wayland || wayland_refused)
}

/// From now on a crash outside Rust leaves a note in `diag_dir` for the next
/// start (Windows; elsewhere nothing).
pub fn install(diag_dir: &Path) {
    #[cfg(windows)]
    crate::platform::crash_note::install(&diag_dir.join(NOTE_FILE));
    #[cfg(not(windows))]
    let _ = diag_dir;
}

/// The note the last run left when it crashed, if any. The file goes either
/// way, so a note is never read twice.
pub fn take_note(diag_dir: &Path) -> Option<FaultNote> {
    let path = diag_dir.join(NOTE_FILE);
    let bytes = std::fs::read(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    parse_note(&String::from_utf8_lossy(&bytes))
}

/// What's known of this app crashing since `started` (seconds since 1970),
/// as a crash record: Windows' record with the run's own `note` added, or
/// either alone. `None` when there's neither. `told_to_end`: Windows shut down and the
/// run ended with it, so without a note there's no crash to look for.
pub fn native_crash_since(
    started: u64,
    version: &str,
    note: Option<FaultNote>,
    told_to_end: bool,
) -> Option<CrashRecord> {
    let note = note.filter(|n| n.at >= started);
    if told_to_end && note.is_none() {
        return None;
    }
    let exe = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
    let event = exe.and_then(|exe| newest_crash(&query_events()?, &exe, started, version));
    let record = combine(event, note, version);
    // An update since has put other files in their place.
    #[cfg(windows)]
    if version == env!("CARGO_PKG_VERSION") {
        return record.map(|record| with_files(record, crate::platform::app_files::damaged()));
    }
    record
}

/// Adds to a crash's record whether the files it ran from are whole, as
/// `win::app_files` found them.
#[cfg(any(windows, test))]
fn with_files(mut record: CrashRecord, damaged: Option<Vec<String>>) -> CrashRecord {
    /// The most names said.
    const NAMES: usize = 3;
    let Some(damaged) = damaged else { return record };
    if damaged.is_empty() {
        record.message.push_str(", files whole");
        return record;
    }
    let names: Vec<&str> = damaged.iter().take(NAMES).map(|name| module_or_unknown(name)).collect();
    record.message.push_str(&format!(", files damaged: {}", names.join(" ")));
    if damaged.len() > NAMES {
        record.message.push_str(&format!(" +{} more", damaged.len() - NAMES));
    }
    record
}

/// What the crashing process noted (`win::crash_note`), checked: only the
/// shapes it writes are kept, anything else is dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaultNote {
    /// Seconds since 1970.
    at: u64,
    /// The exception code, 8 hex digits (`c0000005`).
    code: String,
    /// For an access violation: `read null+0x10`, `write Qt6Gui.dll+0x1a2b`,
    /// `execute elsewhere`.
    access: Option<String>,
    /// One of [`MEMORY`]: what was at that address, when it's `elsewhere`.
    memory: Option<&'static str>,
    /// Redacted single-line reason when known before termination (e.g. `qFatal`).
    cause: Option<String>,
    thread: Option<String>,
    /// Innermost first, each a module and offset (`Qt6Quick.dll+0x1a2b3c`),
    /// `null+0x…` or `elsewhere`, with an optional ` ×N` repeat count for
    /// collapsed recursive runs.
    frames: Vec<String>,
    /// How many frames of `frames` come before a gap, and how many are missing there.
    gap: Option<(usize, usize)>,
}

fn parse_note(text: &str) -> Option<FaultNote> {
    let mut lines = text.lines();
    if lines.next()?.trim() != NOTE_HEADER {
        return None;
    }
    let (mut at, mut code) = (None, None);
    let mut note = FaultNote {
        at: 0,
        code: String::new(),
        access: None,
        memory: None,
        cause: None,
        thread: None,
        frames: Vec::new(),
        gap: None,
    };
    for line in lines {
        let Some((key, value)) = line.trim_end().split_once(' ') else { continue };
        match key {
            "at" => at = value.parse::<u64>().ok(),
            "code" if value.len() == 8 && value.chars().all(|c| c.is_ascii_hexdigit()) => {
                code = Some(value.to_ascii_lowercase());
            }
            "access" => {
                note.access = value.split_once(' ').and_then(|(kind, place)| {
                    let kind = ["read", "write", "execute", "other"].into_iter().find(|k| *k == kind)?;
                    Some(format!("{kind} {}", checked_place(place)?))
                });
            }
            "memory" => note.memory = MEMORY.into_iter().find(|word| *word == value),
            "cause" => note.cause = checked_cause(value),
            "thread" if thread_name_ok(value) => note.thread = Some(value.to_owned()),
            "frame" if note.frames.len() < MAX_FRAMES => {
                note.frames.push(checked_frame(value).unwrap_or_else(|| "<unknown>".to_owned()));
            }
            "skipped" if value.len() <= 5 => {
                note.gap = value.parse().ok().map(|missing| (note.frames.len(), missing));
            }
            _ => {}
        }
    }
    note.at = at?;
    note.code = code?;
    Some(note)
}

/// A `frame` line's value: a [`checked_place`], optionally followed by a
/// collapsed repeat count (` x11` or ` ×11`, count >= 2).
fn checked_frame(value: &str) -> Option<String> {
    if let Some((place, suffix)) = value.rsplit_once(' ')
        && let Some(digits) = suffix.strip_prefix('x').or_else(|| suffix.strip_prefix('×'))
        && !digits.is_empty()
        && digits.len() <= 5
        && digits.chars().all(|c| c.is_ascii_digit())
        && let Ok(count) = digits.parse::<usize>()
        && count >= 2
    {
        return checked_place(place).map(|p| format!("{p} ×{count}"));
    }
    checked_place(value)
}

/// A place as the note writes it, with a module name that isn't one (or
/// had characters the note couldn't write) as `<unknown>`. `None` when it
/// isn't a place at all.
fn checked_place(place: &str) -> Option<String> {
    if place == "elsewhere" {
        return Some(place.to_owned());
    }
    let (module, offset) = place.rsplit_once("+0x")?;
    if offset.is_empty() || offset.len() > 16 || !offset.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let offset = offset.to_ascii_lowercase();
    if module == "null" {
        return (offset.len() <= 4).then(|| format!("null+0x{offset}"));
    }
    Some(format!("{}+0x{offset}", module_or_unknown(module)))
}

/// `module` if it's a plain file name (a DLL's or an exe's), else `<unknown>`:
/// nothing else is kept.
fn module_or_unknown(module: &str) -> &str {
    let plain = !module.is_empty()
        && module.len() <= 64
        && module.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if plain { module } else { "<unknown>" }
}

/// Redacts a Qt fatal message for a crash note: removes user paths, network
/// addresses and raw hex pointer addresses, collapses whitespace to one line,
/// and keeps only printable ASCII up to [`MAX_CAUSE`] characters.
fn sanitize_qt_fatal(text: &str) -> String {
    let redacted = nectarlink_core::diag::redact::text(text);
    let masked = mask_hex_pointers(&redacted);
    let mut out = String::with_capacity(masked.len().min(MAX_CAUSE));
    let mut prev_space = true;
    for ch in masked.chars() {
        if ch.is_ascii_whitespace() {
            if !prev_space && out.len() < MAX_CAUSE {
                out.push(' ');
                prev_space = true;
            }
        } else if ch.is_ascii_graphic() {
            if out.len() >= MAX_CAUSE {
                break;
            }
            out.push(ch);
            prev_space = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Replaces `0x<4+ hex digits>` (raw memory addresses in Qt object dumps such
/// as `QObject(0x1f2a3b40)`) with `0x?`.
fn mask_hex_pointers(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 2 < bytes.len()
            && bytes[i] == b'0'
            && matches!(bytes[i + 1], b'x' | b'X')
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            let hex_len = j - (i + 2);
            if hex_len >= 4 && (j == bytes.len() || !bytes[j].is_ascii_alphanumeric()) {
                out.push_str("0x?");
                i = j;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8().max(1);
    }
    out
}

fn checked_cause(text: &str) -> Option<String> {
    let cleaned = sanitize_qt_fatal(text);
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Thread names come from the code (Rust's and Qt's), but are checked like
/// anything read back from disk.
fn thread_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-' | ':' | '#' | '(' | ')' | '/')
        })
}

/// Windows OS and CRT "sink" modules where crashes originating in callers
/// (drivers, Qt, or our own code) commonly terminate. Skipped when choosing
/// the blame module for a crash signature so unrelated crashes that stop
/// inside e.g. `ntdll.dll` don't collide on one signature (#1449).
const SINK_MODULES: &[&str] = &[
    "ntdll.dll",
    "kernelbase.dll",
    "kernel32.dll",
    "ucrtbase.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "msvcp140.dll",
    "msvcp140_1.dll",
    "msvcp140_2.dll",
    "msvcrt.dll",
    "combase.dll",
    "rpcrt4.dll",
    "user32.dll",
    "win32u.dll",
];

fn is_sink_module(module: &str) -> bool {
    SINK_MODULES.iter().any(|sink| module.eq_ignore_ascii_case(sink))
}

/// A frame's place (`module+0xoffset`, `null+0x…`, `elsewhere` or `<unknown>`),
/// without any trailing ` ×N` repeat count.
fn frame_place(frame: &str) -> &str {
    frame.split_once(' ').map_or(frame, |(place, _)| place)
}

/// The module name in a frame or location (`Qt6Quick.dll` from
/// `Qt6Quick.dll+0x1a2b3c ×11`), or `"unknown"` for `null+0x…` and places
/// outside any module.
fn frame_module(frame: &str) -> &str {
    match frame_place(frame).rsplit_once("+0x") {
        // Windows calls a place outside any module "unknown".
        Some(("null", _)) | None => "unknown",
        Some((module, _)) => module,
    }
}

/// The first non-sink module in `frames`, if any.
fn first_non_sink_module(frames: &[String]) -> Option<&str> {
    frames.iter().map(|frame| frame_module(frame)).find(|module| !is_sink_module(module))
}

/// Programs that load a DLL of theirs into every program on the PC, by that DLL.
const INJECTED: &[(&str, &str)] = &[
    ("windhawk.dll", "Windhawk"),
    ("rtsshooks64.dll", "RivaTuner Statistics Server"),
    ("discordhook64.dll", "Discord"),
    ("gameoverlayrenderer64.dll", "Steam"),
];

/// The program whose own code crashed inside NectarLink's process (#1736), when
/// the stack holds nothing but its DLL and Windows. With any frame of
/// NectarLink's, Qt's or a driver's, or one that isn't known, it may be
/// NectarLink's to fix: `None`.
pub fn crashed_inside(record: &CrashRecord) -> Option<&'static str> {
    if record.kind != "native" {
        return None;
    }
    let mut inside = None;
    for frame in record.frames.as_deref()?.split(", ").filter(|frame| !frame.starts_with('+')) {
        let module = frame_module(frame);
        if is_sink_module(module) {
            continue;
        }
        let (_, program) = INJECTED.iter().find(|(dll, _)| module.eq_ignore_ascii_case(dll))?;
        if inside.is_some_and(|other| other != *program) {
            return None;
        }
        inside = Some(*program);
    }
    inside
}

/// One record from Windows' `event` and the run's `note`. The note adds the
/// stack, the thread and what was touched to Windows' record when both are
/// of the same crash (the same code); alone, it stands in for it. When the
/// faulting frame sits inside a Windows/CRT sink DLL, the signature blames
/// the first non-sink module on the stack while `location` keeps the real
/// top frame (#1449).
fn combine(event: Option<CrashRecord>, note: Option<FaultNote>, version: &str) -> Option<CrashRecord> {
    let note = match (&event, note) {
        (Some(event), Some(note)) if event.message != format!("exception {}", note.code) => None,
        (_, note) => note,
    };
    let Some(note) = note else { return event };
    let mut record = event.unwrap_or_else(|| {
        let top = note.frames.first().map_or("<unknown>", String::as_str);
        let top_place = frame_place(top);
        native_record(frame_module(top), top_place, &note.code, note.at, version)
    });
    if is_sink_module(frame_module(&record.location))
        // Past a gap are the frames the thread began with, whatever it did since.
        && let Some(blame) = first_non_sink_module(&note.frames[..note.gap.map_or(note.frames.len(), |gap| gap.0)])
    {
        record.sig = native_signature(blame, &note.code);
    }
    if let Some(access) = &note.access {
        let memory = note.memory.map(|memory| format!(", memory {memory}")).unwrap_or_default();
        record.message = format!("{} ({access}{memory})", record.message);
    }
    if !note.frames.is_empty() {
        let mut frames = note.frames;
        if let Some((at, missing)) = note.gap {
            frames.insert(at, format!("+{missing} more"));
        }
        record.frames = Some(frames.join(", "));
    }
    if note.cause.is_some() {
        record.cause = note.cause;
    }
    record.thread = note.thread;
    Some(record)
}

fn native_signature(module: &str, code: &str) -> String {
    crash::signature(&["native", &module.to_ascii_lowercase(), code])
}

/// A native crash's record: the blame module and exception code make its
/// signature (the same bug at any offset), while `location` keeps the real top
/// frame.
fn native_record(module: &str, location: &str, code: &str, at: u64, version: &str) -> CrashRecord {
    CrashRecord {
        sig: native_signature(module, code),
        kind: "native".to_owned(),
        location: location.to_owned(),
        message: format!("exception {code}"),
        thread: None,
        version: version.to_owned(),
        at,
        frames: None,
        cause: None,
        build: None,
        memory: None,
    }
}

#[cfg(windows)]
fn query_events() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let windows = crate::platform::admin_folder::windows_dir()?;
    let out = std::process::Command::new(windows.join(r"System32\wevtutil.exe"))
        .args([
            "qe",
            "Application",
            "/q:*[System[Provider[@Name='Application Error'] and (EventID=1000)]]",
            "/c:20",
            "/rd:true",
            "/f:xml",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(not(windows))]
fn query_events() -> Option<String> {
    None
}

/// The newest event in `xml` (wevtutil's output, newest first) for `exe`
/// at or after `started`.
fn newest_crash(xml: &str, exe: &str, started: u64, version: &str) -> Option<CrashRecord> {
    for event in xml.split("<Event ").skip(1) {
        let at = attr(event, "SystemTime").and_then(parse_time)?;
        if at < started {
            // Newest first: everything after is older still.
            return None;
        }
        if !data(event, "AppName").is_some_and(|name| name.eq_ignore_ascii_case(exe)) {
            continue;
        }
        let module = module_or_unknown(data(event, "ModuleName").unwrap_or(""));
        let code = data(event, "ExceptionCode").unwrap_or("<unknown>");
        let code = if code.chars().all(|c| c.is_ascii_hexdigit() || c == 'x') { code } else { "<unknown>" };
        // `FaultingOffset` in the event's data ("Fault offset" where Event
        // Viewer shows it as text); every native crash reported before #1099
        // read the wrong name and said +0.
        let offset = data(event, "FaultingOffset").or_else(|| data(event, "FaultOffset"));
        let offset = offset.and_then(|o| {
            let digits = o.strip_prefix("0x").unwrap_or(o).trim_start_matches('0');
            (o.len() <= 18 && digits.chars().all(|c| c.is_ascii_hexdigit()))
                .then(|| if digits.is_empty() { "0".to_owned() } else { digits.to_ascii_lowercase() })
        });
        let offset = offset.unwrap_or_else(|| "?".to_owned());
        return Some(native_record(module, &format!("{module}+0x{offset}"), code, at, version));
    }
    None
}

/// The value of `name='…'` in `xml`.
fn attr<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("{name}='"))? + name.len() + 2;
    let len = xml[start..].find('\'')?;
    Some(&xml[start..start + len])
}

/// The text of `<Data Name='name'>…</Data>` in `xml`.
fn data<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<Data Name='{name}'>");
    let start = xml.find(&open)? + open.len();
    let len = xml[start..].find("</Data>")?;
    Some(xml[start..start + len].trim())
}

/// `2026-11-20T10:01:02.1234567Z` as seconds since 1970.
fn parse_time(text: &str) -> Option<u64> {
    let date = text.get(..10)?;
    let time = text.get(11..19)?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, min, s) = (t.next()??, t.next()??, t.next()??);
    let days = days_from_civil(y, m, day);
    u64::try_from(days * 86_400 + h * 3600 + min * 60 + s).ok()
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_start_with_no_display_at_all_ends_plainly() {
        assert!(no_display(false, false, false, false), "over SSH, from a service");
        assert!(no_display(true, true, false, true), "a display that's gone");
        assert!(no_display(true, true, true, true));
        // A display Qt never got to: its plugin's libraries are missing (#1595).
        assert!(!no_display(true, false, false, true));
        assert!(!no_display(false, false, true, false));
    }

    fn event(time: &str, app: &str, module: &str) -> String {
        format!(
            "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>\
             <Provider Name='Application Error'/><EventID>1000</EventID>\
             <TimeCreated SystemTime='{time}'/></System><EventData>\
             <Data Name='AppName'>{app}</Data><Data Name='AppVersion'>0.1.6.0</Data>\
             <Data Name='AppTimeStamp'>69320f00</Data><Data Name='ModuleName'>{module}</Data>\
             <Data Name='ModuleVersion'>6.8.3.0</Data><Data Name='ModuleTimeStamp'>67d0a000</Data>\
             <Data Name='ExceptionCode'>c0000005</Data><Data Name='FaultingOffset'>00000000000a1b2c</Data>\
             <Data Name='ProcessId'>0x1f34</Data><Data Name='ProcessCreationTime'>0x1db65f0a8e7c2b1</Data>\
             <Data Name='AppPath'>C:\\Users\\Alice\\AppData\\Local\\Programs\\NectarLink\\{app}</Data>\
             <Data Name='ModulePath'>C:\\Users\\Alice\\{module}</Data></EventData></Event>"
        )
    }

    #[test]
    fn the_newest_crash_of_this_app_since_the_run_started() {
        let xml = event("2026-11-20T10:00:05.1234567Z", "other.exe", "x.dll")
            + &event("2026-11-20T10:00:03.0000000Z", "nectarlink-desktop.exe", "Qt6Gui.dll")
            + &event("2026-11-19T09:00:00.0000000Z", "nectarlink-desktop.exe", "old.dll");
        let started = parse_time("2026-11-20T09:59:00Z").unwrap();
        let record = newest_crash(&xml, "Nectarlink-Desktop.exe", started, "0.1.6").unwrap();
        assert_eq!(record.kind, "native");
        assert_eq!(record.location, "Qt6Gui.dll+0xa1b2c");
        assert_eq!(record.message, "exception c0000005");
        assert_eq!(record.at, parse_time("2026-11-20T10:00:03Z").unwrap());
        // The same module and code is the same bug at any offset.
        let again = newest_crash(
            &event("2026-11-20T10:00:03.0Z", "nectarlink-desktop.exe", "qt6gui.dll")
                .replace("a1b2c", "ffff0"),
            "nectarlink-desktop.exe",
            started,
            "0.1.7",
        )
        .unwrap();
        assert_eq!(record.sig, again.sig);
    }

    #[test]
    fn crashes_before_the_run_dont_count() {
        let xml = event("2026-11-19T09:00:00.0Z", "nectarlink-desktop.exe", "old.dll");
        let started = parse_time("2026-11-20T09:59:00Z").unwrap();
        assert_eq!(newest_crash(&xml, "nectarlink-desktop.exe", started, "0.1.6"), None);
    }

    #[test]
    fn odd_module_names_arent_kept() {
        let xml = event("2026-11-20T10:00:03.0Z", "nectarlink-desktop.exe", "C:\\Users\\Alice\\x.dll");
        let record = newest_crash(&xml, "nectarlink-desktop.exe", 0, "0.1.6").unwrap();
        assert_eq!(record.location, "<unknown>+0xa1b2c");
    }

    #[test]
    fn times_parse() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2000-02-29T00:00:00.5Z"), Some(951_782_400));
        assert_eq!(parse_time("nonsense"), None);
    }

    #[test]
    fn the_offset_is_read_from_where_windows_puts_it() {
        // #1099: every report said +0, from reading a name the event doesn't use.
        let xml = event("2026-12-05T05:09:12.0Z", "nectarlink-desktop.exe", "nectarlink-desktop.exe");
        let record = newest_crash(&xml, "nectarlink-desktop.exe", 0, "0.1.7-nightly.2").unwrap();
        assert_eq!(record.location, "nectarlink-desktop.exe+0xa1b2c");
        // The same bug keeps the signature it was reported under.
        assert_eq!(record.sig, "fb12b5e6490e");
        // Nothing from the paths is kept.
        assert!(!format!("{record:?}").contains("Alice"));
        // An offset that isn't one says so, rather than pointing at the module's start.
        let odd = xml.replace("00000000000a1b2c", "C:\\x");
        assert_eq!(
            newest_crash(&odd, "nectarlink-desktop.exe", 0, "v").unwrap().location,
            "nectarlink-desktop.exe+0x?"
        );
        let zero = xml.replace("00000000000a1b2c", "0x0000000000000000");
        assert_eq!(
            newest_crash(&zero, "nectarlink-desktop.exe", 0, "v").unwrap().location,
            "nectarlink-desktop.exe+0x0"
        );
    }

    const NOTE: &str = "nectarlink-native-crash 1\nat 1796447352\ncode c0000005\naccess read null+0x18\n\
                        frame nectarlink-desktop.exe+0x1a2b3c\nframe nectarlink-desktop.exe+0x44f0\n\
                        frame Qt6Core.dll+0x2b1c0\nthread QQuickPixmapReader\n";

    #[test]
    fn a_note_reads_back_as_it_was_written() {
        let note = parse_note(NOTE).unwrap();
        assert_eq!(note.at, 1_796_447_352);
        assert_eq!(note.code, "c0000005");
        assert_eq!(note.access.as_deref(), Some("read null+0x18"));
        assert_eq!(note.thread.as_deref(), Some("QQuickPixmapReader"));
        assert_eq!(
            note.frames,
            ["nectarlink-desktop.exe+0x1a2b3c", "nectarlink-desktop.exe+0x44f0", "Qt6Core.dll+0x2b1c0"]
        );
        // A note cut short by the crash still counts, as far as it got.
        let cut = parse_note("nectarlink-native-crash 1\nat 5\ncode c0000005\nframe Qt6Gui.dll+0x1").unwrap();
        assert_eq!(cut.frames, ["Qt6Gui.dll+0x1"]);
        assert_eq!(cut.thread, None);
        // Without its header, time or code it isn't a note.
        assert_eq!(parse_note("at 5\ncode c0000005\n"), None);
        assert_eq!(parse_note("nectarlink-native-crash 1\ncode c0000005\n"), None);
        assert_eq!(parse_note("nectarlink-native-crash 1\nat 5\ncode 0xc5\n"), None);
    }

    #[test]
    fn a_note_keeps_only_places_and_names() {
        let note = parse_note(
            "nectarlink-native-crash 1\nat 5\ncode C0000005\naccess write 0x7ff6a1b2c3d4\n\
             frame C:\\Users\\Alice\\x.dll+0x10\nframe elsewhere\nframe null+0x0\nframe null+0x123456\n\
             frame nectarlink?.exe+0x1\nthread C:\\Users\\Alice\n",
        )
        .unwrap();
        assert_eq!(note.code, "c0000005");
        // A raw address isn't a place.
        assert_eq!(note.access, None);
        assert_eq!(note.frames, ["<unknown>+0x10", "elsewhere", "null+0x0", "<unknown>", "<unknown>+0x1"]);
        assert_eq!(note.thread, None);
        let many = (0..40)
            .fold(String::from("nectarlink-native-crash 1\nat 5\ncode c0000005\n"), |text, i| {
                text + &format!("frame Qt6Core.dll+0x{i:x}\n")
            });
        assert_eq!(parse_note(&many).unwrap().frames.len(), MAX_FRAMES);
    }

    #[test]
    fn windows_record_and_the_note_make_one_record() {
        let event = newest_crash(
            &event("2026-12-05T05:09:13.0Z", "nectarlink-desktop.exe", "nectarlink-desktop.exe"),
            "nectarlink-desktop.exe",
            0,
            "0.1.7-nightly.2",
        );
        let note = parse_note(NOTE);
        let record = combine(event.clone(), note.clone(), "0.1.7-nightly.2").unwrap();
        // Windows' record says where; the note adds how it got there.
        assert_eq!(record.sig, "fb12b5e6490e");
        assert_eq!(record.location, "nectarlink-desktop.exe+0xa1b2c");
        assert_eq!(record.message, "exception c0000005 (read null+0x18)");
        assert_eq!(
            record.frames.as_deref(),
            Some("nectarlink-desktop.exe+0x1a2b3c, nectarlink-desktop.exe+0x44f0, Qt6Core.dll+0x2b1c0")
        );
        assert_eq!(record.thread.as_deref(), Some("QQuickPixmapReader"));
        assert_eq!(record.at, event.as_ref().unwrap().at);

        // Alone, the note stands in for Windows' record, under the same signature.
        let alone = combine(None, note.clone(), "0.1.7-nightly.2").unwrap();
        assert_eq!(alone.sig, "fb12b5e6490e");
        assert_eq!(alone.location, "nectarlink-desktop.exe+0x1a2b3c");
        assert_eq!(alone.at, 1_796_447_352);

        // A note of another crash isn't added to this one.
        let mut other = note.clone().unwrap();
        other.code = "c0000409".into();
        let record = combine(event.clone(), Some(other), "v").unwrap();
        assert_eq!(record.frames, None);
        assert_eq!(record.message, "exception c0000005");

        // A call through a null pointer: no module, so Windows' "unknown".
        let null = parse_note(
            "nectarlink-native-crash 1\nat 5\ncode c0000005\naccess execute null+0x0\n\
                               frame null+0x0\nframe nectarlink-desktop.exe+0x99\nthread main\n",
        );
        let record = combine(None, null, "v").unwrap();
        assert_eq!(record.location, "null+0x0");
        assert_eq!(record.sig, crash::signature(&["native", "unknown", "c0000005"]));
        assert_eq!(record.message, "exception c0000005 (execute null+0x0)");
        assert_eq!(record.thread.as_deref(), Some("main"));

        assert_eq!(combine(None, None, "v"), None);
        assert_eq!(combine(event.clone(), None, "v"), event);
    }

    #[test]
    fn a_record_says_what_was_at_an_address_elsewhere_and_if_the_files_are_whole() {
        let note = |memory: &str| {
            parse_note(&format!(
                "nectarlink-native-crash 1\nat 5\ncode c0000005\naccess read elsewhere\n{memory}\
                 thread main\nframe Qt6Qml.dll+0xe634a\n"
            ))
        };
        let record = combine(None, note("memory none\n"), "v").unwrap();
        assert_eq!(record.message, "exception c0000005 (read elsewhere, memory none)");
        // The number stays the one it was reported under (#1742).
        assert_eq!(record.sig, "f6a244fa5137");
        for other in ["", "memory 0x7ff6a1b2c3d4\n"] {
            let record = combine(None, note(other), "v").unwrap();
            assert_eq!(record.message, "exception c0000005 (read elsewhere)");
        }

        let files = |damaged: Option<&[&str]>| {
            let damaged = damaged.map(|names| names.iter().map(|name| (*name).to_owned()).collect());
            with_files(record.clone(), damaged).message
        };
        assert_eq!(files(None), record.message);
        assert_eq!(files(Some(&[])), format!("{}, files whole", record.message));
        assert_eq!(files(Some(&["Qt6Qml.dll"])), format!("{}, files damaged: Qt6Qml.dll", record.message));
        assert_eq!(
            files(Some(&["Qt6 b.dll", "Qt6c.dll", "Qt6d.dll", "Qt6e.dll"])),
            format!("{}, files damaged: <unknown> Qt6c.dll Qt6d.dll +1 more", record.message)
        );
    }

    #[test]
    fn frames_left_out_of_the_middle_are_counted_and_never_blamed() {
        let note = "nectarlink-native-crash 1\nat 5\ncode c0000005\nframe ntdll.dll+0x1\n\
                    frame ucrtbase.dll+0x2\nskipped 240\nframe nectarlink-desktop.exe+0x3\nframe ntdll.dll+0x4\n";
        let record = combine(None, parse_note(note), "v").unwrap();
        assert_eq!(
            record.frames.as_deref(),
            Some("ntdll.dll+0x1, ucrtbase.dll+0x2, +240 more, nectarlink-desktop.exe+0x3, ntdll.dll+0x4")
        );
        assert_eq!(record.sig, native_signature("ntdll.dll", "c0000005"));
        assert_eq!(crashed_inside(&record), None);
        // Between them, the module that's next to Windows' own is.
        let note = note.replace("ucrtbase.dll", "Qt6Gui.dll");
        let record = combine(None, parse_note(&note), "v").unwrap();
        assert_eq!(record.sig, native_signature("Qt6Gui.dll", "c0000005"));
        // Another program's own thread stays that program's, however deep.
        let hook =
            note.replace("Qt6Gui.dll", "windhawk.dll").replace("nectarlink-desktop.exe", "kernel32.dll");
        let record = combine(None, parse_note(&hook), "v").unwrap();
        assert_eq!(crashed_inside(&record), Some("Windhawk"));
        assert_eq!(parse_note(&note.replace("skipped 240", "skipped C:\\x")).unwrap().gap, None);
    }

    #[test]
    fn a_note_is_taken_once_and_an_old_one_doesnt_count() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(NOTE_FILE), NOTE).unwrap();
        assert_eq!(take_note(dir.path()), parse_note(NOTE));
        assert!(!dir.path().join(NOTE_FILE).exists());
        assert_eq!(take_note(dir.path()), None);
    }

    #[test]
    fn qt_fatal_cause_is_redacted_and_combined_with_c0000409_event() {
        let raw = "Cannot create children for a parent that is in a different thread.\n\
                   (Parent is QDrag(0x1f2a3b40), parent's thread is QThread(0x1f2a0010)) \
                   in C:\\Users\\Alice\\photo.jpg";
        let sanitized = sanitize_qt_fatal(raw);
        assert!(sanitized.contains("Cannot create children"));
        assert!(sanitized.contains("QDrag(0x?)"));
        assert!(sanitized.contains("QThread(0x?)"));
        assert!(!sanitized.contains("1f2a3b40"));
        assert!(!sanitized.contains("Alice"));
        assert!(!sanitized.contains('\n'));
        assert!(sanitized.len() <= MAX_CAUSE);

        let xml = event("2026-12-11T09:32:00.0Z", "nectarlink-desktop.exe", "Qt6Core.dll")
            .replace("c0000005", "c0000409")
            .replace("00000000000a1b2c", "000000000001ce68");
        let ev = newest_crash(&xml, "nectarlink-desktop.exe", 0, "0.1.7-nightly.6");
        let fatal_note = parse_note(&format!(
            "nectarlink-native-crash 1\nat 1796981520\ncode c0000409\ncause {sanitized}\n\
             thread main\nframe Qt6Core.dll+0x1ce68\nframe nectarlink-desktop.exe+0x5555\n"
        ));
        let combined = combine(ev, fatal_note, "0.1.7-nightly.6").unwrap();
        assert_eq!(combined.sig, "90ae54591124");
        assert_eq!(combined.location, "Qt6Core.dll+0x1ce68");
        assert_eq!(combined.cause.as_deref(), Some(sanitized.as_str()));
        assert_eq!(combined.thread.as_deref(), Some("main"));
        assert_eq!(combined.frames.as_deref(), Some("Qt6Core.dll+0x1ce68, nectarlink-desktop.exe+0x5555"));
    }

    #[test]
    fn heap_corruption_and_user_callback_notes_combine_with_events() {
        // Heap corruption faults inside `ntdll.dll` (a sink), so the signature
        // blames the first non-sink caller (`nectarlink-desktop.exe`) while
        // `location` stays at `ntdll.dll+0xa1b2c` (#1449).
        let cases = [
            ("ntdll.dll", "c0000374", crash::signature(&["native", "nectarlink-desktop.exe", "c0000374"])),
            ("Qt6Quick.dll", "c000041d", "9431a8bdd408".to_owned()),
        ];
        for (module, code, sig) in cases {
            let xml =
                event("2026-12-11T09:32:00.0Z", "nectarlink-desktop.exe", module).replace("c0000005", code);
            let ev = newest_crash(&xml, "nectarlink-desktop.exe", 0, "0.1.7");
            let note = parse_note(&format!(
                "nectarlink-native-crash 1\nat 1796981520\ncode {code}\n\
                 frame {module}+0xa1b2c\nframe nectarlink-desktop.exe+0x42\n"
            ));
            let combined = combine(ev, note, "0.1.7").unwrap();
            assert_eq!(combined.sig, sig);
            assert_eq!(combined.location, format!("{module}+0xa1b2c"));
            assert_eq!(
                combined.frames.as_deref(),
                Some(format!("{module}+0xa1b2c, nectarlink-desktop.exe+0x42").as_str())
            );
        }
    }

    #[test]
    fn sink_top_frame_blames_first_non_sink_module_and_keeps_top_location() {
        // #1449: two unrelated c0000005 crashes whose top frame is in ntdll.dll
        // must not collide on ntdll's signature (`44cab6bcc121`).
        let ntdll_sig = crash::signature(&["native", "ntdll.dll", "c0000005"]);
        assert_eq!(ntdll_sig, "44cab6bcc121");

        let nvenc_note = parse_note(
            "nectarlink-native-crash 1\nat 1796981520\ncode c0000005\n\
             frame ntdll.dll+0x6479f\nframe nvEncMFThevcx.dll+0x1234\n",
        );
        let core_note = parse_note(
            "nectarlink-native-crash 1\nat 1796981520\ncode c0000005\n\
             frame ntdll.dll+0x6479f\nframe nectarlink-desktop.exe+0x5555\nthread nectarlink-core\n",
        );

        let nvenc_alone = combine(None, nvenc_note.clone(), "0.1.8").unwrap();
        let core_alone = combine(None, core_note.clone(), "0.1.8").unwrap();
        assert_ne!(nvenc_alone.sig, core_alone.sig);
        assert_ne!(nvenc_alone.sig, ntdll_sig);
        assert_ne!(core_alone.sig, ntdll_sig);
        assert_eq!(nvenc_alone.sig, crash::signature(&["native", "nvencmfthevcx.dll", "c0000005"]));
        assert_eq!(core_alone.sig, crash::signature(&["native", "nectarlink-desktop.exe", "c0000005"]));
        // `location` remains the real top frame.
        assert_eq!(nvenc_alone.location, "ntdll.dll+0x6479f");
        assert_eq!(core_alone.location, "ntdll.dll+0x6479f");

        // Combining with Windows' Event 1000 (which also names ntdll.dll) yields
        // the same blame signature and keeps the event's top location.
        let xml = event("2026-12-11T09:32:00.0Z", "nectarlink-desktop.exe", "ntdll.dll")
            .replace("00000000000a1b2c", "000000000006479f");
        let ev = newest_crash(&xml, "nectarlink-desktop.exe", 0, "0.1.8");
        let nvenc_combined = combine(ev.clone(), nvenc_note, "0.1.8").unwrap();
        let core_combined = combine(ev, core_note, "0.1.8").unwrap();
        assert_eq!(nvenc_combined.sig, nvenc_alone.sig);
        assert_eq!(core_combined.sig, core_alone.sig);
        assert_eq!(nvenc_combined.location, "ntdll.dll+0x6479f");
        assert_eq!(core_combined.location, "ntdll.dll+0x6479f");
    }

    #[test]
    fn a_crash_in_another_programs_dll_names_the_program() {
        let record = |frames: &str| CrashRecord {
            frames: Some(frames.to_owned()),
            ..native_record("ntdll.dll", "ntdll.dll+0x1ff2a", "c0000005", 1_796_000_000, "0.1.8")
        };
        // As reported in #1736.
        let windhawk = "ntdll.dll+0x1ff2a, ntdll.dll+0x1f549, ntdll.dll+0x213cb, windhawk.dll+0x2a852, \
                        KERNEL32.DLL+0x2dda7, ntdll.dll+0xc9c6c";
        assert_eq!(crashed_inside(&record(windhawk)), Some("Windhawk"));
        assert_eq!(crashed_inside(&record("RTSSHooks64.dll+0x10 ×3")), Some("RivaTuner Statistics Server"));
        // Its hook around a call of ours, or anything not known: still ours to look at.
        for frames in [
            "ntdll.dll+0x10, windhawk.dll+0x20, nectarlink-desktop.exe+0x30",
            "windhawk.dll+0x20, Qt6Core.dll+0x30",
            "windhawk.dll+0x20, amdxx64.dll+0x30",
            "windhawk.dll+0x20, elsewhere",
            "windhawk.dll+0x20, DiscordHook64.dll+0x30",
            "other.dll+0x20",
            "ntdll.dll+0x10",
        ] {
            assert_eq!(crashed_inside(&record(frames)), None, "{frames}");
        }
        assert_eq!(crashed_inside(&CrashRecord { frames: None, ..record("") }), None);
        assert_eq!(crashed_inside(&CrashRecord { kind: "panic".to_owned(), ..record(windhawk) }), None);
    }

    #[test]
    fn same_blame_module_at_different_offsets_keeps_same_signature() {
        let a = parse_note(
            "nectarlink-native-crash 1\nat 10\ncode c0000005\n\
             frame NTDLL.DLL+0x1111 x3\nframe KernelBase.dll+0x2222\nframe nvEncMFThevcx.dll+0xaaaa\n",
        );
        let b = parse_note(
            "nectarlink-native-crash 1\nat 20\ncode c0000005\n\
             frame ntdll.dll+0x9999\nframe ucrtbase.dll+0x3333\nframe NVENCMFTHEVCX.DLL+0xbbbb x2\n",
        );
        let rec_a = combine(None, a, "0.1.8").unwrap();
        let rec_b = combine(None, b, "0.1.9").unwrap();
        assert_eq!(rec_a.sig, rec_b.sig);
        assert_eq!(rec_a.location, "NTDLL.DLL+0x1111");
        assert_eq!(rec_b.location, "ntdll.dll+0x9999");
    }

    #[test]
    fn all_sink_stack_and_empty_frames_fall_back_to_top_module() {
        let all_sinks = parse_note(
            "nectarlink-native-crash 1\nat 10\ncode c0000005\n\
             frame ntdll.dll+0x10\nframe KERNELBASE.dll+0x20\nframe kernel32.dll+0x30\n\
             frame ucrtbase.dll+0x40\nframe vcruntime140.dll+0x50\nframe vcruntime140_1.dll+0x60\n\
             frame msvcp140.dll+0x70\nframe combase.dll+0x80\nframe rpcrt4.dll+0x90\n\
             frame user32.dll+0xa0\nframe win32u.dll+0xb0\n",
        );
        let alone = combine(None, all_sinks.clone(), "0.1.8").unwrap();
        assert_eq!(alone.sig, "44cab6bcc121");
        assert_eq!(alone.location, "ntdll.dll+0x10");

        let xml = event("2026-12-11T09:32:00.0Z", "nectarlink-desktop.exe", "ntdll.dll");
        let ev = newest_crash(&xml, "nectarlink-desktop.exe", 0, "0.1.8");
        let combined = combine(ev.clone(), all_sinks, "0.1.8").unwrap();
        assert_eq!(combined.sig, "44cab6bcc121");
        assert_eq!(combined.location, "ntdll.dll+0xa1b2c");

        let no_frames = parse_note("nectarlink-native-crash 1\nat 10\ncode c0000005\n");
        let no_frames_alone = combine(None, no_frames.clone(), "0.1.8").unwrap();
        assert_eq!(no_frames_alone.sig, crash::signature(&["native", "unknown", "c0000005"]));
        assert_eq!(no_frames_alone.location, "<unknown>");

        let no_frames_combined = combine(ev, no_frames, "0.1.8").unwrap();
        assert_eq!(no_frames_combined.sig, "44cab6bcc121");
    }

    #[test]
    fn every_known_sink_module_is_skipped_case_insensitively() {
        for sink in [
            "ntdll.dll",
            "KERNELBASE.dll",
            "Kernel32.DLL",
            "ucrtbase.dll",
            "VCRUNTIME140.dll",
            "vcruntime140_1.dll",
            "MSVCP140.DLL",
            "combase.dll",
            "RPCRT4.dll",
            "User32.dll",
            "win32u.dll",
        ] {
            let note = parse_note(&format!(
                "nectarlink-native-crash 1\nat 10\ncode c0000005\n\
                 frame {sink}+0x10\nframe Qt6Gui.dll+0x20\n"
            ));
            let record = combine(None, note, "0.1.8").unwrap();
            assert_eq!(record.location, format!("{sink}+0x10"), "sink {sink}");
            assert_eq!(record.sig, crash::signature(&["native", "qt6gui.dll", "c0000005"]), "sink {sink}");
        }
    }

    #[test]
    fn repeated_frames_parse_and_keep_clean_location_and_signature() {
        let note = parse_note(
            "nectarlink-native-crash 1\nat 1796981520\ncode c0000005\n\
             frame Qt6Quick.dll+0x1a2b3c x11\nframe Qt6Quick.dll+0x44f0 ×3\n\
             frame elsewhere x2\nframe null+0x0 x4\n\
             frame Qt6Quick.dll+0x1 x1\nframe Qt6Quick.dll+0x1 x0\n\
             frame Qt6Quick.dll+0x1 x999999\nframe 0x7ff6a1b2c3d4 x5\n\
             frame nectarlink-desktop.exe+0x99\n",
        )
        .unwrap();
        assert_eq!(
            note.frames,
            [
                "Qt6Quick.dll+0x1a2b3c ×11",
                "Qt6Quick.dll+0x44f0 ×3",
                "elsewhere ×2",
                "null+0x0 ×4",
                "<unknown>",
                "<unknown>",
                "<unknown>",
                "<unknown>",
                "nectarlink-desktop.exe+0x99",
            ]
        );

        let record = combine(None, Some(note), "0.1.8").unwrap();
        assert_eq!(record.sig, crash::signature(&["native", "qt6quick.dll", "c0000005"]));
        assert_eq!(record.location, "Qt6Quick.dll+0x1a2b3c");
        assert!(record.frames.as_deref().unwrap().starts_with("Qt6Quick.dll+0x1a2b3c ×11, "));
    }
}
