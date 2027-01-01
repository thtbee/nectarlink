// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What's typed after `adb`, as the arguments adb gets.
//!
//! Only commands that stay on the chosen phone are taken: a list of those, so a command
//! a newer adb adds is refused until someone looked at it. What would pick another
//! device, or change adb itself, is refused with its reason.

use std::net::SocketAddr;

use nectarlink_core::{DEFAULT_USB_PORT, USB_PORT_COUNT};

/// The longest command taken. Windows gives a program 32,767 characters in all.
pub const MAX_COMMAND_BYTES: usize = 8 * 1024;

/// The commands that work on the phone they're run for, and on nothing else.
const ON_THE_PHONE: &[&str] = &[
    "backup",
    "bugreport",
    "disable-verity",
    "enable-verity",
    "exec-out",
    "features",
    "forward",
    "get-devpath",
    "get-serialno",
    "get-state",
    "help",
    "install",
    "install-multi-package",
    "install-multiple",
    "jdwp",
    "logcat",
    "pull",
    "push",
    "reboot",
    "reboot-bootloader",
    "remount",
    "restore",
    "reverse",
    "root",
    "shell",
    "sideload",
    "uninstall",
    "unroot",
    "version",
];

/// A command ready to run on a phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbCommand {
    /// What adb gets after the phone's number.
    pub args: Vec<String>,
    /// The PC's side of a forward this makes or removes (`tcp:5000`). adb keeps one list
    /// for all devices, so whose it is has to be checked before it runs.
    pub forward: Option<String>,
}

/// Why a command isn't run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    TooLong,
    /// A quote that's opened and never closed.
    OpenQuote,
    /// A character no program can be given.
    BadCharacter,
    /// `-s`, `-H` and the like: they choose another device, or another adb server.
    Option(String),
    /// Starts or stops the adb server.
    Server(String),
    /// Changes what adb is connected to, or how.
    Connection(String),
    /// Makes adb's keys.
    Keys(String),
    /// `shell` without a command: that would be a terminal.
    OpenShell,
    /// Removes every device's forwards, NectarLink's cable connection too.
    AllForwards,
    /// A port on the phone that NectarLink's cable connection uses.
    TunnelPort,
    /// Goes on after the command has ended.
    Incremental,
    /// Not one of [`ON_THE_PHONE`].
    Unknown(String),
}

/// Reads `line`, what the user typed after `adb` (or with it). `windows`: quotes and
/// backslashes as Windows' command prompt has them, else as a Unix shell does. After
/// `shell`, and `exec-out`, neither counts: the rest goes to the phone's shell as typed.
pub fn parse(line: &str, windows: bool) -> Result<AdbCommand, Refusal> {
    if line.len() > MAX_COMMAND_BYTES {
        return Err(Refusal::TooLong);
    }
    if line.contains('\0') {
        return Err(Refusal::BadCharacter);
    }
    let (mut word, mut rest) = first_word(line);
    if word.eq_ignore_ascii_case("adb") || word.eq_ignore_ascii_case("adb.exe") {
        (word, rest) = first_word(rest);
    }
    match word {
        "" => return Err(Refusal::Empty),
        _ if word.starts_with('-') => return Err(Refusal::Option(word.to_owned())),
        "start-server" | "kill-server" | "fork-server" | "server" | "nodaemon" | "server-status" => {
            return Err(Refusal::Server(word.to_owned()));
        }
        "connect" | "disconnect" | "pair" | "tcpip" | "usb" | "attach" | "detach" | "reconnect" => {
            return Err(Refusal::Connection(word.to_owned()));
        }
        "keygen" | "pubkey" => return Err(Refusal::Keys(word.to_owned())),
        _ if !ON_THE_PHONE.contains(&word) => return Err(Refusal::Unknown(word.to_owned())),
        _ => {}
    }
    let mut args = vec![word.to_owned()];
    let mut forward = None;
    match word {
        "shell" => shell_args(&mut args, rest)?,
        // One argument: adb passes the first on as it is, and would quote the others.
        "exec-out" if rest.trim().is_empty() => return Err(Refusal::OpenShell),
        "exec-out" => args.push(rest.to_owned()),
        _ => {
            args.extend(split(rest, windows)?);
            match word {
                "forward" => forward = forward_local(&args[1..])?,
                "reverse" => check_reverse(&args[1..])?,
                "install" | "install-multiple" | "install-multi-package"
                    if args[1..].iter().any(|arg| is_short_for(arg, "--incremental", "--incr")) =>
                {
                    return Err(Refusal::Incremental);
                }
                _ => {}
            }
        }
    }
    Ok(AdbCommand { args, forward })
}

/// Reads `text`, a list of commands to run one after another, one on each line; empty lines
/// don't count. What each line says, or the number of the first line that can't run, as an
/// editor counts them, and why.
pub fn parse_list(text: &str, windows: bool) -> Result<Vec<String>, (usize, Refusal)> {
    let mut commands = Vec::new();
    for (at, line) in text.lines().enumerate() {
        let line = line.trim_start();
        if line.is_empty() {
            continue;
        }
        parse(line, windows).map_err(|refusal| (at + 1, refusal))?;
        commands.push(line.to_owned());
    }
    if commands.is_empty() { Err((1, Refusal::Empty)) } else { Ok(commands) }
}

/// Everything adb gets to run `command` over its one connection numbered `transport`
/// (`-t`). A serial (`-s`) could be another device's by the time adb starts, or two devices'
/// at once; adb finds no device once that connection is gone.
///
/// `-H` with an address, and not `localhost`, makes adb take its server for another
/// computer's: it uses the one that runs, and never starts one. A server started from
/// here would be a child of this command and end with it, for every program that uses adb.
/// It also keeps the environment (`ADB_SERVER_SOCKET`) from naming another server.
pub fn full_args(server: SocketAddr, transport: u64, command: &AdbCommand) -> Vec<String> {
    let mut args = vec![
        "-H".to_owned(),
        server.ip().to_string(),
        "-P".to_owned(),
        server.port().to_string(),
        "-t".to_owned(),
        transport.to_string(),
    ];
    args.extend(command.args.iter().cloned());
    args
}

/// The first word of `text`, and what's after the space that follows it.
fn first_word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    (&text[..end], text[end..].trim_start())
}

/// `shell`'s own options (`-t`, `-T`, `-n`, `-x`, `-e <key>`) one by one, then all the rest
/// as a single argument. adb joins its arguments with a space and quotes nothing, so one
/// argument is the only way the phone's shell gets exactly what was typed.
fn shell_args(args: &mut Vec<String>, mut rest: &str) -> Result<(), Refusal> {
    loop {
        let (word, after) = first_word(rest);
        let flags = word.strip_prefix('-').unwrap_or_default();
        if !flags.is_empty() && flags.chars().all(|c| matches!(c, 't' | 'T' | 'n' | 'x')) {
            args.push(word.to_owned());
            rest = after;
        } else if word == "-e" {
            let (key, after) = first_word(after);
            args.extend([word.to_owned(), key.to_owned()]);
            rest = after;
        } else {
            break;
        }
    }
    if rest.trim().is_empty() {
        return Err(Refusal::OpenShell);
    }
    args.push(rest.to_owned());
    Ok(())
}

/// Splits `text` into arguments at its spaces, except within quotes.
///
/// On Windows only `"` quotes, and a backslash is always itself: paths are full of them,
/// one before a closing quote too (`"C:\My files\"`), and `'` is a letter in names.
/// Elsewhere `'` and `"` quote, and a backslash takes the next character as it is
/// (within `"`, only `"`, `\`, `$` and `` ` ``).
fn split(text: &str, windows: bool) -> Result<Vec<String>, Refusal> {
    let mut args = Vec::new();
    // `None` between arguments: `""` is an argument, though an empty one.
    let mut arg: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quote) {
            (c, Some(open)) if c == open => quote = None,
            ('\\', Some('"')) if !windows => {
                let escaped = chars.next_if(|next| matches!(next, '"' | '\\' | '$' | '`'));
                arg.get_or_insert_default().push(escaped.unwrap_or('\\'));
            }
            (c, Some(_)) => arg.get_or_insert_default().push(c),
            (c, None) if c.is_whitespace() => args.extend(arg.take()),
            ('"', None) => {
                quote = Some('"');
                arg.get_or_insert_default();
            }
            ('\'', None) if !windows => {
                quote = Some('\'');
                arg.get_or_insert_default();
            }
            ('\\', None) if !windows => {
                arg.get_or_insert_default().push(chars.next().unwrap_or('\\'));
            }
            (c, None) => arg.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err(Refusal::OpenQuote);
    }
    args.extend(arg);
    Ok(args)
}

/// Whether `arg` is `full` or cut short to `least` at the shortest, as adb reads it.
fn is_short_for(arg: &str, full: &str, least: &str) -> bool {
    arg.len() >= least.len() && full.starts_with(arg)
}

/// The PC's side of the forward that `forward` makes, replaces or removes, if any.
fn forward_local(args: &[String]) -> Result<Option<String>, Refusal> {
    match args.first().map(String::as_str) {
        Some("--remove-all") => Err(Refusal::AllForwards),
        Some("--remove" | "--no-rebind") => Ok(args.get(1).cloned()),
        Some("--list") | None => Ok(None),
        Some(local) => Ok(Some(local.to_owned())),
    }
}

/// `reverse` listens on the phone. On one of the ports the phone's app listens on for the
/// cable, it would take the app's place.
fn check_reverse(args: &[String]) -> Result<(), Refusal> {
    let phone_side = match args.first().map(String::as_str) {
        Some("--list" | "--remove" | "--remove-all") | None => return Ok(()),
        Some("--no-rebind") => args.get(1).map(String::as_str),
        first => first,
    };
    let port = phone_side
        .and_then(|spec| spec.strip_prefix("tcp:"))
        .and_then(|spec| spec.rsplit(':').next())
        .and_then(|port| port.trim().parse::<u16>().ok());
    let ours = DEFAULT_USB_PORT..DEFAULT_USB_PORT + USB_PORT_COUNT;
    if port.is_some_and(|port| ours.contains(&port)) { Err(Refusal::TunnelPort) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str, windows: bool) -> Vec<String> {
        parse(line, windows).unwrap_or_else(|e| panic!("{line}: {e:?}")).args
    }

    #[test]
    fn the_phones_shell_gets_exactly_what_was_typed() {
        let cases: &[(&str, &[&str])] = &[
            ("shell getprop ro.product.model", &["shell", "getprop ro.product.model"]),
            (r#"shell echo "a  b" | wc -c"#, &["shell", r#"echo "a  b" | wc -c"#]),
            (r"shell echo 'it''s' \$HOME \\ ", &["shell", r"echo 'it''s' \$HOME \\ "]),
            // Not closed: the phone's shell says so itself.
            ("shell echo 'open", &["shell", "echo 'open"]),
            ("shell ls '/sdcard/Fotos für Ana/日本 語'", &["shell", "ls '/sdcard/Fotos für Ana/日本 語'"]),
            // The same letters are options of commands on the phone, and of shell itself.
            ("shell pm list packages -d -s", &["shell", "pm list packages -d -s"]),
            ("shell -t -T top -n 1", &["shell", "-t", "-T", "top -n 1"]),
            ("shell -tt -e none ls", &["shell", "-tt", "-e", "none", "ls"]),
            ("exec-out cat '/sdcard/a  b'", &["exec-out", "cat '/sdcard/a  b'"]),
            ("  adb   shell  id", &["shell", "id"]),
            ("ADB.exe shell id", &["shell", "id"]),
        ];
        for windows in [true, false] {
            for &(typed, expected) in cases {
                assert_eq!(args(typed, windows), expected, "{typed} (windows: {windows})");
            }
        }
    }

    #[test]
    fn pc_paths_with_spaces_and_unicode_are_one_argument() {
        let on_windows: &[(&str, &[&str])] = &[
            (
                r#"push "C:\Users\José\My files\ä b.txt" /sdcard/Download/"#,
                &["push", r"C:\Users\José\My files\ä b.txt", "/sdcard/Download/"],
            ),
            (r#"pull /sdcard/DCIM "D:\My photos\""#, &["pull", "/sdcard/DCIM", r"D:\My photos\"]),
            (r"install C:\Users\O'Brien\app.apk", &["install", r"C:\Users\O'Brien\app.apk"]),
            (r#"push C:\"a b"\c.txt /x"#, &["push", r"C:\a b\c.txt", "/x"]),
            (r#"push "" /x"#, &["push", "", "/x"]),
            ("push %USERPROFILE%\\a&b^c.txt /x", &["push", "%USERPROFILE%\\a&b^c.txt", "/x"]),
        ];
        for &(typed, expected) in on_windows {
            assert_eq!(args(typed, true), expected, "{typed}");
        }
        let elsewhere: &[(&str, &[&str])] = &[
            (r"push /home/ana/My\ files/a.txt /sdcard/", &["push", "/home/ana/My files/a.txt", "/sdcard/"]),
            ("push '/home/ana/$x \"y\".txt' /sdcard/", &["push", "/home/ana/$x \"y\".txt", "/sdcard/"]),
            (r#"push "/home/ana/\"q\" \n.txt" /x"#, &["push", r#"/home/ana/"q" \n.txt"#, "/x"]),
            ("pull /sdcard/日本語 .", &["pull", "/sdcard/日本語", "."]),
        ];
        for &(typed, expected) in elsewhere {
            assert_eq!(args(typed, false), expected, "{typed}");
        }
    }

    #[test]
    fn what_leaves_the_phone_or_changes_adb_is_refused() {
        let word = |w: &str| w.to_owned();
        for (typed, expected) in [
            ("", Refusal::Empty),
            ("   ", Refusal::Empty),
            ("adb", Refusal::Empty),
            ("-s OTHER shell id", Refusal::Option(word("-s"))),
            ("-sOTHER shell id", Refusal::Option(word("-sOTHER"))),
            ("adb -s OTHER shell id", Refusal::Option(word("-s"))),
            ("-t 3 shell id", Refusal::Option(word("-t"))),
            ("-d shell id", Refusal::Option(word("-d"))),
            ("-e shell id", Refusal::Option(word("-e"))),
            ("-H 10.0.0.1 shell id", Refusal::Option(word("-H"))),
            ("-P 5038 shell id", Refusal::Option(word("-P"))),
            ("-L tcp:5038 shell id", Refusal::Option(word("-L"))),
            ("-a shell id", Refusal::Option(word("-a"))),
            ("--one-device X shell id", Refusal::Option(word("--one-device"))),
            ("kill-server", Refusal::Server(word("kill-server"))),
            ("start-server", Refusal::Server(word("start-server"))),
            ("nodaemon server", Refusal::Server(word("nodaemon"))),
            ("server", Refusal::Server(word("server"))),
            ("connect 10.0.0.1", Refusal::Connection(word("connect"))),
            ("disconnect", Refusal::Connection(word("disconnect"))),
            ("pair 10.0.0.1:4000 123456", Refusal::Connection(word("pair"))),
            ("tcpip 5555", Refusal::Connection(word("tcpip"))),
            ("usb", Refusal::Connection(word("usb"))),
            ("detach", Refusal::Connection(word("detach"))),
            ("reconnect offline", Refusal::Connection(word("reconnect"))),
            ("keygen x", Refusal::Keys(word("keygen"))),
            ("shell", Refusal::OpenShell),
            ("shell -t  ", Refusal::OpenShell),
            ("shell -e none", Refusal::OpenShell),
            ("exec-out", Refusal::OpenShell),
            ("forward --remove-all", Refusal::AllForwards),
            ("reverse tcp:53319 tcp:80", Refusal::TunnelPort),
            ("reverse --no-rebind tcp:53322 tcp:80", Refusal::TunnelPort),
            ("install --incremental a.apk", Refusal::Incremental),
            ("install-multiple --incr a.apk", Refusal::Incremental),
            // What waits, watches every device or talks to the server itself.
            ("wait-for-device shell id", Refusal::Unknown(word("wait-for-device"))),
            ("raw host:kill", Refusal::Unknown(word("raw"))),
            ("track-devices", Refusal::Unknown(word("track-devices"))),
            ("emu kill", Refusal::Unknown(word("emu"))),
            ("\"shell\" id", Refusal::Unknown(word("\"shell\""))),
            ("SHELL id", Refusal::Unknown(word("SHELL"))),
            ("push \"C:\\a", Refusal::OpenQuote),
            ("shell a\0b", Refusal::BadCharacter),
        ] {
            for windows in [true, false] {
                assert_eq!(parse(typed, windows), Err(expected.clone()), "{typed:?} (windows: {windows})");
            }
        }
        assert_eq!(parse("push 'a", false), Err(Refusal::OpenQuote));
        let long = format!("shell echo {}", "x".repeat(MAX_COMMAND_BYTES));
        assert_eq!(parse(&long, true), Err(Refusal::TooLong));
    }

    #[test]
    fn the_same_letters_after_the_command_are_its_own() {
        assert_eq!(args("logcat -d -s MyTag -e 'a b'", false), ["logcat", "-d", "-s", "MyTag", "-e", "a b"]);
        assert_eq!(args("install -r -t -d a.apk", true), ["install", "-r", "-t", "-d", "a.apk"]);
        assert_eq!(args("push -a x /y", true), ["push", "-a", "x", "/y"]);
        assert_eq!(args("install --no-incremental a.apk", true), ["install", "--no-incremental", "a.apk"]);
        for alone in ["root", "unroot", "remount", "reboot", "reboot bootloader", "get-state"] {
            assert!(parse(alone, true).is_ok(), "{alone}");
        }
    }

    #[test]
    fn a_list_has_a_command_on_each_line_and_says_which_one_is_wrong() {
        let text = "push a.apk /data/local/tmp/\r\n\n  adb shell pm list \n\t\nreboot\n";
        assert_eq!(
            parse_list(text, true).unwrap(),
            ["push a.apk /data/local/tmp/", "adb shell pm list ", "reboot"]
        );
        let wrong = "shell id\n\nkill-server\nconnect x";
        assert_eq!(parse_list(wrong, true), Err((3, Refusal::Server("kill-server".into()))));
        assert_eq!(parse_list(" \n\n", true), Err((1, Refusal::Empty)));
    }

    #[test]
    fn a_forward_says_which_one_it_changes() {
        let local = |line: &str| parse(line, true).unwrap().forward;
        assert_eq!(local("forward tcp:5000 tcp:80").as_deref(), Some("tcp:5000"));
        assert_eq!(local("forward --no-rebind tcp:5000 tcp:80").as_deref(), Some("tcp:5000"));
        assert_eq!(local("forward --remove \"tcp:5000\"").as_deref(), Some("tcp:5000"));
        assert_eq!(local("forward --list"), None);
        assert_eq!(local("reverse tcp:8081 tcp:8081"), None);
        assert_eq!(local("reverse --remove-all"), None);
        assert_eq!(local("shell forward"), None);
    }

    #[test]
    fn adb_is_told_its_server_and_the_phone_before_the_command() {
        let command = parse("shell id -u", true).unwrap();
        let server = "127.0.0.1:5037".parse().unwrap();
        assert_eq!(
            full_args(server, 12, &command),
            ["-H", "127.0.0.1", "-P", "5037", "-t", "12", "shell", "id -u"]
        );
    }
}
