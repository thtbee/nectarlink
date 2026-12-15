// SPDX-License-Identifier: GPL-3.0-or-later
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
/// The most frames a record keeps.
const MAX_FRAMES: usize = 16;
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
/// either alone. `None` when there's neither.
pub fn native_crash_since(started: u64, version: &str, note: Option<FaultNote>) -> Option<CrashRecord> {
    let note = note.filter(|n| n.at >= started);
    let exe = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
    let event = exe.and_then(|exe| newest_crash(&query_events()?, &exe, started, version));
    combine(event, note, version)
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
    /// Redacted single-line reason when known before termination (e.g. `qFatal`).
    cause: Option<String>,
    thread: Option<String>,
    /// Innermost first, each a module and offset (`Qt6Quick.dll+0x1a2b3c`),
    /// `null+0x…` or `elsewhere`, with an optional ` ×N` repeat count for
    /// collapsed recursive runs.
    frames: Vec<String>,
}

fn parse_note(text: &str) -> Option<FaultNote> {
    let mut lines = text.lines();
    if lines.next()?.trim() != NOTE_HEADER {
        return None;
    }
    let (mut at, mut code) = (None, None);
    let mut note =
        FaultNote { at: 0, code: String::new(), access: None, cause: None, thread: None, frames: Vec::new() };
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
            "cause" => note.cause = checked_cause(value),
            "thread" if thread_name_ok(value) => note.thread = Some(value.to_owned()),
            "frame" if note.frames.len() < MAX_FRAMES => {
                note.frames.push(checked_frame(value).unwrap_or_else(|| "<unknown>".to_owned()));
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

/// One record from Windows' `event` and the run's `note`. The note adds the
/// stack, the thread and what was touched to Windows' record when both are
/// of the same crash (the same code); alone, it stands in for it.
fn combine(event: Option<CrashRecord>, note: Option<FaultNote>, version: &str) -> Option<CrashRecord> {
    let note = match (&event, note) {
        (Some(event), Some(note)) if event.message != format!("exception {}", note.code) => None,
        (_, note) => note,
    };
    let Some(note) = note else { return event };
    let mut record = event.unwrap_or_else(|| {
        let top = note.frames.first().map_or("<unknown>", String::as_str);
        let top_place = top.split_once(' ').map_or(top, |(place, _)| place);
        let module = match top_place.rsplit_once("+0x") {
            // Windows calls a place outside any module "unknown".
            Some(("null", _)) | None => "unknown",
            Some((module, _)) => module,
        };
        native_record(module, top_place, &note.code, note.at, version)
    });
    if let Some(access) = &note.access {
        record.message = format!("{} ({access})", record.message);
    }
    if !note.frames.is_empty() {
        record.frames = Some(note.frames.join(", "));
    }
    if note.cause.is_some() {
        record.cause = note.cause;
    }
    record.thread = note.thread;
    Some(record)
}

/// A native crash's record: the same module and code is the same bug at any
/// offset, so they alone make its signature.
fn native_record(module: &str, location: &str, code: &str, at: u64, version: &str) -> CrashRecord {
    CrashRecord {
        sig: crash::signature(&["native", &module.to_ascii_lowercase(), code]),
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
        for (module, code, sig) in
            [("ntdll.dll", "c0000374", "d0672bf4dda0"), ("Qt6Quick.dll", "c000041d", "9431a8bdd408")]
        {
            let xml =
                event("2026-12-11T09:32:00.0Z", "nectarlink-desktop.exe", module).replace("c0000005", code);
            let ev = newest_crash(&xml, "nectarlink-desktop.exe", 0, "0.1.7");
            let note = parse_note(&format!(
                "nectarlink-native-crash 1\nat 1796981520\ncode {code}\n\
                 frame {module}+0xa1b2c\nframe nectarlink-desktop.exe+0x42\n"
            ));
            let combined = combine(ev, note, "0.1.7").unwrap();
            assert_eq!(combined.sig, sig);
            assert_eq!(
                combined.frames.as_deref(),
                Some(format!("{module}+0xa1b2c, nectarlink-desktop.exe+0x42").as_str())
            );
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
