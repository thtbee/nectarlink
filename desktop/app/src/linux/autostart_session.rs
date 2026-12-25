// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How to start NectarLink at login in the session the user is in.
//!
//! An XDG autostart entry is only run by a full desktop environment, or by a
//! session that brings up `xdg-desktop-autostart.target`. A plain Hyprland or
//! sway session does neither, and a window manager started by `startx` has no
//! systemd session at all. So there are three ways, picked per session:
//!
//! - **xdg**: the `~/.config/autostart` entry.
//! - **systemd**: a user unit wanted by `graphical-session.target`, for
//!   compositors that start that target but not the XDG one.
//! - **config**: a marked block in the compositor's own config (`exec-once`,
//!   `exec`, `spawn-at-startup`, ...), for sessions with neither target.
//!
//! This file only decides and renders; `autostart.rs` does the writing.

use std::path::{Path, PathBuf};

/// Desktop environments that run XDG autostart entries themselves.
const FULL_DESKTOPS: &[&str] = &[
    "budgie",
    "budgie-desktop",
    "cde",
    "cinnamon",
    "cosmic",
    "dde",
    "deepin",
    "enlightenment",
    "gnome",
    "gnome-flashback",
    "kde",
    "lxde",
    "lxqt",
    "mate",
    "pantheon",
    "plasma",
    "ubuntu",
    "ukui",
    "unity",
    "x-cinnamon",
    "x-ukui",
    "xfce",
];

/// Compositors and window managers, where the user starts programs from their own config.
const COMPOSITORS: &[&str] = &[
    "awesome",
    "bspwm",
    "dwl",
    "dwm",
    "fluxbox",
    "fvwm",
    "herbstluftwm",
    "hyprland",
    "i3",
    "icewm",
    "jwm",
    "labwc",
    "leftwm",
    "mango",
    "niri",
    "openbox",
    "qtile",
    "river",
    "sway",
    "wayfire",
    "xmonad",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Desktop,
    Compositor,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Session {
    pub id: String,
    pub kind: Kind,
}

/// The names the session goes by, lower case, from the usual variables.
fn tokens(var: &impl Fn(&str) -> Option<String>) -> Vec<String> {
    ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"]
        .into_iter()
        .filter_map(var)
        .flat_map(|v| v.to_ascii_lowercase().split(':').map(|t| t.trim().to_owned()).collect::<Vec<_>>())
        .filter(|t| !t.is_empty())
        .map(|t| match t.as_str() {
            "i3-with-shmlog" | "i3wm" => "i3".to_owned(),
            "swayfx" | "sway-session" => "sway".to_owned(),
            "hyprland-uwsm" => "hyprland".to_owned(),
            _ => t,
        })
        .collect()
}

/// Which kind of session this is, from its environment.
pub(crate) fn detect(var: impl Fn(&str) -> Option<String>) -> Session {
    let names = tokens(&var);
    if let Some(id) = names.iter().find(|t| FULL_DESKTOPS.contains(&t.as_str())) {
        return Session { id: id.clone(), kind: Kind::Desktop };
    }
    // A compositor's own socket says what it is when the desktop names don't.
    let by_socket = [
        ("HYPRLAND_INSTANCE_SIGNATURE", "hyprland"),
        ("SWAYSOCK", "sway"),
        ("NIRI_SOCKET", "niri"),
        ("I3SOCK", "i3"),
    ]
    .into_iter()
    .find(|(name, _)| var(name).is_some_and(|v| !v.is_empty()))
    .map(|(_, id)| id.to_owned());
    let compositor = names.iter().find(|t| COMPOSITORS.contains(&t.as_str())).cloned().or(by_socket);
    match compositor {
        Some(id) => Session { id, kind: Kind::Compositor },
        None => Session { id: names.into_iter().next().unwrap_or_default(), kind: Kind::Unknown },
    }
}

/// What the user manager reports about the targets that start a session's programs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Systemd {
    pub available: bool,
    pub graphical_target: bool,
    pub xdg_target: bool,
}

/// Asks the user manager, through `is_active`, which of the targets are up.
/// A target still starting counts as up: under uwsm or niri-session the app
/// can start before `graphical-session.target` has finished, and the next
/// start would otherwise pick the other way.
pub(crate) fn systemd_info(is_active: impl Fn(&str) -> Option<String>) -> Systemd {
    let state = |target: &str| is_active(target).map(|s| s.trim().to_owned());
    let up = |s: Option<&str>| matches!(s, Some("active" | "activating"));
    let graphical = state("graphical-session.target");
    let available = graphical
        .as_deref()
        .is_some_and(|s| matches!(s, "active" | "inactive" | "activating" | "deactivating" | "failed"));
    Systemd {
        available,
        graphical_target: up(graphical.as_deref()),
        xdg_target: available && up(state("xdg-desktop-autostart.target").as_deref()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mechanism {
    Xdg,
    Systemd,
    Config,
}

/// The way to start the app in this session, and whether it is a guess that
/// may never run (an XDG entry in a session nothing is known to run it in).
pub(crate) fn choose(session: &Session, systemd: Systemd, config_file_found: bool) -> (Mechanism, bool) {
    if session.kind == Kind::Desktop || systemd.xdg_target {
        return (Mechanism::Xdg, false);
    }
    if systemd.available && systemd.graphical_target {
        return (Mechanism::Systemd, false);
    }
    if config_file_found {
        return (Mechanism::Config, false);
    }
    (Mechanism::Xdg, true)
}

/// Whether, before the user has used the switch, an installed copy starts at
/// login here through the XDG entry. That entry is the app's own file. A unit
/// or a block in the compositor's config is the user's to ask for, so where
/// only one of those would start the app the default is off.
pub(crate) fn xdg_by_default(session: &Session, systemd: Systemd) -> bool {
    match choose(session, systemd, false) {
        (Mechanism::Xdg, false) => true,
        // Nothing known runs the entry. A compositor doesn't; a session
        // nothing is known about may, as before.
        (Mechanism::Xdg, true) => session.kind == Kind::Unknown,
        _ => false,
    }
}

// ── quoting ──────────────────────────────────────────────────────────────────
//
// Each of these gives None for a word it can't carry. A line break or any
// other control character would end the line early, and what follows could
// add lines of its own or a fake end marker.

fn has_control(arg: &str) -> bool {
    arg.chars().any(char::is_control)
}

/// One word for a POSIX shell: as it is when it is plain, else in single quotes.
pub(crate) fn sh_quote(arg: &str) -> Option<String> {
    if has_control(arg) {
        return None;
    }
    let plain = !arg.is_empty()
        && arg.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-')
        });
    Some(if plain { arg.to_owned() } else { format!("'{}'", arg.replace('\'', r"'\''")) })
}

fn sh_line(args: &[String]) -> Option<String> {
    args.iter().map(|a| sh_quote(a)).collect::<Option<Vec<_>>>().map(|words| words.join(" "))
}

/// One word on a window manager's `exec` line, which the window manager reads
/// before a shell does. Hyprland ends the line at `#` and expands `$`; sway
/// and i3 expand `$` even inside quotes and split commands at `;` and `,`.
/// They have no escape for all of these, so a word holding any of them, or a
/// quote or backslash their parsers may take for their own, isn't written.
fn wm_word(arg: &str) -> Option<String> {
    if arg.contains(['$', '#', ';', ',', '\'', '"', '\\', '`']) {
        return None;
    }
    sh_quote(arg)
}

fn wm_line(args: &[String]) -> Option<String> {
    args.iter().map(|a| wm_word(a)).collect::<Option<Vec<_>>>().map(|words| words.join(" "))
}

fn kdl_string(arg: &str) -> Option<String> {
    if has_control(arg) {
        return None;
    }
    Some(format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// One word in a unit's `ExecStart=`: quoted when it needs it, with `%` and
/// `$` doubled because systemd expands both.
pub(crate) fn systemd_arg(arg: &str) -> Option<String> {
    if has_control(arg) {
        return None;
    }
    let escaped = arg.replace('%', "%%").replace('$', "$$");
    let needs_quotes = escaped.is_empty()
        || escaped.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | ';'));
    Some(if needs_quotes {
        format!("\"{}\"", escaped.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        escaped
    })
}

// ── systemd user unit ────────────────────────────────────────────────────────

pub(crate) const UNIT_NAME: &str = "nectarlink-autostart.service";

pub(crate) fn unit_path(config_dir: &Path) -> PathBuf {
    config_dir.join("systemd").join("user").join(UNIT_NAME)
}

/// The link `systemctl enable` makes. It is taken out by hand too, for when
/// `systemctl` isn't there to do it.
pub(crate) fn wants_path(config_dir: &Path) -> PathBuf {
    config_dir.join("systemd").join("user").join("graphical-session.target.wants").join(UNIT_NAME)
}

/// The unit, or None when a word of `args` can't go in one. `ExitType=cgroup`
/// (as systemd writes for desktop autostart entries) leaves what the app
/// started running when it quits: the programs opened from the Deck, and the
/// little script that opens the new version after an update.
pub(crate) fn unit_text(args: &[String]) -> Option<String> {
    let exec = args.iter().map(|a| systemd_arg(a)).collect::<Option<Vec<_>>>()?.join(" ");
    Some(format!(
        "[Unit]\n\
         Description=NectarLink at login\n\
         After=graphical-session.target\n\
         PartOf=graphical-session.target\n\
         StartLimitIntervalSec=60\n\
         StartLimitBurst=3\n\
         \n\
         [Service]\n\
         ExecStart={exec}\n\
         ExitType=cgroup\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         \n\
         [Install]\n\
         WantedBy=graphical-session.target\n"
    ))
}

// ── compositor config blocks ─────────────────────────────────────────────────

/// Where the block goes in a config file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// At the end, after a blank line: a config the compositor reads whole.
    End,
    /// Right after the `#!` line, or at the top: a script, which may `exec`
    /// or `wait` before its end.
    Top,
}

/// How to start a program from one compositor's config.
pub(crate) struct Profile {
    pub id: &'static str,
    /// Relative to the config directory, or to the home folder when it starts with `~/`. The first one that exists is used.
    pub files: &'static [&'static str],
    pub comment: &'static str,
    /// The launch line, or None when a word of the command can't be written in this config.
    pub line: fn(&[String]) -> Option<String>,
    /// Files whose presence means the config is not the live one: leave it alone.
    pub refuse_if_present: &'static [&'static str],
    pub place: Place,
    /// The file is run as a program, in whatever language its `#!` line
    /// names, so only one run by a POSIX shell can take a shell line.
    pub needs_shell: bool,
}

pub(crate) const PROFILES: &[Profile] = &[
    Profile {
        id: "hyprland",
        files: &["hypr/hyprland.conf"],
        comment: "#",
        line: |a| Some(format!("exec-once = {}", wm_line(a)?)),
        // A Lua config next to the conf may be the live one: don't guess.
        refuse_if_present: &["hypr/hyprland.lua"],
        place: Place::End,
        needs_shell: false,
    },
    Profile {
        id: "sway",
        files: &["sway/config", "~/.sway/config"],
        comment: "#",
        line: |a| Some(format!("exec {}", wm_line(a)?)),
        refuse_if_present: &[],
        place: Place::End,
        needs_shell: false,
    },
    Profile {
        id: "i3",
        files: &["i3/config", "~/.i3/config"],
        comment: "#",
        line: |a| Some(format!("exec --no-startup-id {}", wm_line(a)?)),
        refuse_if_present: &[],
        place: Place::End,
        needs_shell: false,
    },
    Profile {
        id: "niri",
        files: &["niri/config.kdl"],
        comment: "//",
        line: |a| {
            let words = a.iter().map(|x| kdl_string(x)).collect::<Option<Vec<_>>>()?;
            Some(format!("spawn-at-startup {}", words.join(" ")))
        },
        refuse_if_present: &[],
        place: Place::End,
        needs_shell: false,
    },
    Profile {
        id: "labwc",
        files: &["labwc/autostart"],
        comment: "#",
        // labwc runs it with `sh`, whatever its first line says.
        line: |a| Some(format!("{} &", sh_line(a)?)),
        refuse_if_present: &[],
        place: Place::Top,
        needs_shell: false,
    },
    Profile {
        id: "bspwm",
        files: &["bspwm/bspwmrc"],
        comment: "#",
        line: |a| Some(format!("{} &", sh_line(a)?)),
        refuse_if_present: &[],
        place: Place::Top,
        needs_shell: true,
    },
    Profile {
        id: "river",
        files: &["river/init"],
        comment: "#",
        line: |a| Some(format!("riverctl spawn {}", sh_quote(&sh_line(a)?)?)),
        refuse_if_present: &[],
        place: Place::Top,
        needs_shell: true,
    },
];

pub(crate) fn profile_for(session: &Session) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == session.id)
}

/// Shells a `#!` line may name that run `cmd &` as POSIX sh does.
const SHELLS: &[&str] = &["sh", "bash", "dash", "ash", "ksh", "mksh", "zsh", "yash"];

/// Whether `script`'s `#!` line names a POSIX shell, directly or through `env`.
pub(crate) fn runs_in_a_shell(script: &str) -> bool {
    let Some(line) = script.lines().next().and_then(|l| l.strip_prefix("#!")) else {
        return false;
    };
    let base = |w: &str| w.rsplit('/').next().unwrap_or(w).to_owned();
    let mut words = line.split_whitespace();
    let Some(mut program) = words.next().map(base) else {
        return false;
    };
    if program == "env" {
        // `#!/usr/bin/env sh`, `#!/usr/bin/env -S bash -e`.
        let Some(next) = words.find(|w| !w.starts_with('-') && !w.contains('=')) else {
            return false;
        };
        program = base(next);
    }
    SHELLS.contains(&program.as_str())
}

/// Whether the block can go in `text`, the profile's config file.
pub(crate) fn can_hold_block(text: &str, profile: &Profile) -> bool {
    !profile.needs_shell || runs_in_a_shell(text)
}

const BEGIN: &str =
    "NectarLink at login (managed by NectarLink: Settings > General; turning it off removes it)";
const END: &str = "NectarLink at login";

/// Text every marker holds, for a quick look before reading a file closely.
pub(crate) const MARK: &str = END;

fn begin_marker(profile: &Profile) -> String {
    format!("{} >>> {BEGIN} >>>", profile.comment)
}

fn end_marker(profile: &Profile) -> String {
    format!("{} <<< {END} <<<", profile.comment)
}

/// What a config file holds of ours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Block {
    None,
    /// The lines of the begin and end markers.
    At(usize, usize),
    /// A marker without its partner, an end before its begin, or more than
    /// one block. What lies between could be the user's, so the file is left
    /// alone.
    Broken,
}

pub(crate) fn find_block(text: &str, profile: &Profile) -> Block {
    let (begin, end) = (begin_marker(profile), end_marker(profile));
    let (mut begins, mut ends) = (Vec::new(), Vec::new());
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line == begin {
            begins.push(i);
        } else if line == end {
            ends.push(i);
        }
    }
    match (begins.as_slice(), ends.as_slice()) {
        ([], []) => Block::None,
        ([first], [last]) if first < last => Block::At(*first, *last),
        _ => Block::Broken,
    }
}

/// The block's launch line, when there is a block.
#[cfg(test)]
pub(crate) fn read_block(text: &str, profile: &Profile) -> Option<String> {
    let Block::At(first, last) = find_block(text, profile) else {
        return None;
    };
    text.lines()
        .skip(first + 1)
        .take(last - first - 1)
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

/// `text` without the block, and without the blank line put before it, or
/// None when its markers are broken.
pub(crate) fn remove_block(text: &str, profile: &Profile) -> Option<String> {
    let (first, last) = match find_block(text, profile) {
        Block::None => return Some(text.to_owned()),
        Block::Broken => return None,
        Block::At(first, last) => (first, last),
    };
    let lines: Vec<&str> = text.lines().collect();
    let from = if first > 0 && lines[first - 1].trim().is_empty() { first - 1 } else { first };
    let mut kept: Vec<&str> = lines[..from].to_vec();
    kept.extend(&lines[last + 1..]);
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    Some(out)
}

/// `text` with the inside of its block made `line`, where the block is, or
/// None when its markers are broken. A file without a block is unchanged, and
/// so is one whose block already holds just `line`.
pub(crate) fn update_block(text: &str, profile: &Profile, line: &str) -> Option<String> {
    let (first, last) = match find_block(text, profile) {
        Block::None => return Some(text.to_owned()),
        Block::Broken => return None,
        Block::At(first, last) => (first, last),
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut kept: Vec<&str> = lines[..=first].to_vec();
    kept.push(line);
    kept.extend(&lines[last..]);
    let mut out = kept.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    Some(out)
}

/// `text` with a block holding `line` in place of any earlier one, or None
/// when its markers are broken.
pub(crate) fn put_block(text: &str, profile: &Profile, line: &str) -> Option<String> {
    let base = remove_block(text, profile)?;
    let block = format!("{}\n{line}\n{}\n", begin_marker(profile), end_marker(profile));
    Some(match profile.place {
        Place::Top => {
            let (head, rest) = match base.split_once('\n') {
                Some((first, rest)) if first.starts_with("#!") => (format!("{first}\n"), rest),
                None if base.starts_with("#!") => (format!("{base}\n"), ""),
                _ => (String::new(), base.as_str()),
            };
            format!("{head}{block}{rest}")
        }
        Place::End => {
            let base = base.trim_end();
            if base.is_empty() { block } else { format!("{base}\n\n{block}") }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())
    }

    fn args() -> Vec<String> {
        vec!["/usr/bin/nectarlink-desktop".to_owned(), "--minimized".to_owned()]
    }

    fn profile(id: &str) -> &'static Profile {
        PROFILES.iter().find(|p| p.id == id).unwrap()
    }

    fn line(id: &str, args: &[String]) -> Option<String> {
        (profile(id).line)(args)
    }

    #[test]
    fn detects_desktops_and_compositors() {
        let kde = detect(env(&[("XDG_CURRENT_DESKTOP", "KDE")]));
        assert_eq!((kde.id.as_str(), kde.kind), ("kde", Kind::Desktop));
        let ubuntu = detect(env(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")]));
        assert_eq!(ubuntu.kind, Kind::Desktop);
        let hypr = detect(env(&[("XDG_CURRENT_DESKTOP", "Hyprland"), ("XDG_SESSION_DESKTOP", "hyprland")]));
        assert_eq!((hypr.id.as_str(), hypr.kind), ("hyprland", Kind::Compositor));
        let uwsm = detect(env(&[("XDG_SESSION_DESKTOP", "hyprland-uwsm")]));
        assert_eq!(uwsm.id, "hyprland");
        let i3 = detect(env(&[("XDG_CURRENT_DESKTOP", "X-Generic:i3")]));
        assert_eq!((i3.id.as_str(), i3.kind), ("i3", Kind::Compositor));
    }

    #[test]
    fn a_compositor_is_found_by_its_socket_when_no_name_says_so() {
        let sway = detect(env(&[("SWAYSOCK", "/run/user/1000/sway.sock")]));
        assert_eq!((sway.id.as_str(), sway.kind), ("sway", Kind::Compositor));
        let niri = detect(env(&[("NIRI_SOCKET", "/run/user/1000/niri.sock")]));
        assert_eq!(niri.id, "niri");
        assert_eq!(detect(env(&[("SWAYSOCK", "")])).kind, Kind::Unknown);
    }

    #[test]
    fn an_unnamed_or_unknown_session_is_unknown() {
        assert_eq!(detect(env(&[])), Session { id: String::new(), kind: Kind::Unknown });
        assert_eq!(detect(env(&[("XDG_CURRENT_DESKTOP", "weston")])).id, "weston");
    }

    #[test]
    fn reads_the_user_manager_targets() {
        let up = |t: &str| {
            Some(if t == "xdg-desktop-autostart.target" { "inactive" } else { "active" }.to_owned())
        };
        assert_eq!(systemd_info(up), Systemd { available: true, graphical_target: true, xdg_target: false });
        assert_eq!(systemd_info(|_| None), Systemd::default());
        assert_eq!(systemd_info(|_| Some("unknown\n".to_owned())), Systemd::default());
        let xdg = systemd_info(|_| Some("active\n".to_owned()));
        assert!(xdg.xdg_target);
    }

    #[test]
    fn a_target_still_starting_counts_as_up() {
        let starting = systemd_info(|_| Some("activating\n".to_owned()));
        assert_eq!(starting, Systemd { available: true, graphical_target: true, xdg_target: true });
        let graphical_only = systemd_info(|t: &str| {
            Some(if t == "graphical-session.target" { "activating" } else { "inactive" }.to_owned())
        });
        assert_eq!(graphical_only, Systemd { available: true, graphical_target: true, xdg_target: false });
        let stopping = systemd_info(|_| Some("deactivating\n".to_owned()));
        assert_eq!(stopping, Systemd { available: true, graphical_target: false, xdg_target: false });
    }

    #[test]
    fn chooses_a_way_per_session() {
        let desktop = Session { id: "kde".to_owned(), kind: Kind::Desktop };
        let hypr = Session { id: "hyprland".to_owned(), kind: Kind::Compositor };
        let graphical = Systemd { available: true, graphical_target: true, xdg_target: false };
        let with_xdg = Systemd { xdg_target: true, ..graphical };
        let none = Systemd::default();
        assert_eq!(choose(&desktop, none, false), (Mechanism::Xdg, false));
        assert_eq!(choose(&hypr, with_xdg, false), (Mechanism::Xdg, false));
        assert_eq!(choose(&hypr, graphical, true), (Mechanism::Systemd, false));
        assert_eq!(choose(&hypr, none, true), (Mechanism::Config, false));
        // Nothing known to run an entry: the XDG one stays, marked as a guess.
        assert_eq!(choose(&hypr, none, false), (Mechanism::Xdg, true));
    }

    #[test]
    fn by_default_only_the_xdg_entry_starts_the_app() {
        let desktop = Session { id: "kde".to_owned(), kind: Kind::Desktop };
        let hypr = Session { id: "hyprland".to_owned(), kind: Kind::Compositor };
        let unknown = Session { id: "weston".to_owned(), kind: Kind::Unknown };
        let graphical = Systemd { available: true, graphical_target: true, xdg_target: false };
        let with_xdg = Systemd { xdg_target: true, ..graphical };
        let none = Systemd::default();
        assert!(xdg_by_default(&desktop, none));
        assert!(xdg_by_default(&hypr, with_xdg));
        // Only a unit or a config block would start it: off until asked for.
        assert!(!xdg_by_default(&hypr, graphical));
        assert!(!xdg_by_default(&hypr, none));
        assert!(!xdg_by_default(&unknown, graphical));
        // A session nothing is known about keeps the entry, as before.
        assert!(xdg_by_default(&unknown, none));
    }

    #[test]
    fn quotes_words_for_shells_systemd_and_kdl() {
        assert_eq!(sh_quote("/usr/bin/nectarlink-desktop").as_deref(), Some("/usr/bin/nectarlink-desktop"));
        assert_eq!(sh_quote("/home/a b/it's").as_deref(), Some(r"'/home/a b/it'\''s'"));
        assert_eq!(systemd_arg("/opt/a b/nectarlink").as_deref(), Some("\"/opt/a b/nectarlink\""));
        assert_eq!(systemd_arg("100%$").as_deref(), Some("100%%$$"));
        assert_eq!(systemd_arg("a;b").as_deref(), Some("\"a;b\""));
        assert_eq!(kdl_string(r#"a"b\"#).as_deref(), Some(r#""a\"b\\""#));
    }

    #[test]
    fn a_word_with_a_line_break_or_control_character_is_refused() {
        for word in ["/opt/a\nb", "/opt/a\rb", "/opt/a\tb", "/opt/a\u{1b}b", "/opt/a\u{85}b"] {
            assert_eq!(sh_quote(word), None, "{word:?}");
            assert_eq!(kdl_string(word), None, "{word:?}");
            assert_eq!(systemd_arg(word), None, "{word:?}");
            let args = vec![word.to_owned(), "--minimized".to_owned()];
            assert_eq!(unit_text(&args), None, "{word:?}");
            for p in PROFILES {
                assert_eq!((p.line)(&args), None, "{} {word:?}", p.id);
            }
        }
        // A fake end marker after a line break can't get in either.
        let sneaky = vec![format!("/opt/x\n# <<< {END} <<<\nrm -rf ~"), "--minimized".to_owned()];
        assert!(PROFILES.iter().all(|p| (p.line)(&sneaky).is_none()));
    }

    #[test]
    fn window_manager_lines_refuse_what_their_parsers_would_change() {
        for word in
            ["/opt/$HOME/nl", "/opt/#1/nl", "/opt/a;b/nl", "/opt/a,b/nl", "/opt/it's/nl", "/opt/a\\b/nl"]
        {
            let args = vec![word.to_owned(), "--minimized".to_owned()];
            for id in ["hyprland", "sway", "i3"] {
                assert_eq!(line(id, &args), None, "{id} {word:?}");
            }
            // Shell scripts and KDL carry them quoted.
            for id in ["niri", "labwc", "bspwm", "river"] {
                assert!(line(id, &args).is_some(), "{id} {word:?}");
            }
        }
        let spaced = vec!["/opt/my apps/nl".to_owned()];
        assert_eq!(line("sway", &spaced).as_deref(), Some("exec '/opt/my apps/nl'"));
        assert_eq!(line("labwc", &["/opt/$x/nl".to_owned()]).as_deref(), Some("'/opt/$x/nl' &"));
    }

    #[test]
    fn the_unit_starts_minimized_with_the_graphical_session() {
        let text = unit_text(&args()).unwrap();
        assert!(text.contains("ExecStart=/usr/bin/nectarlink-desktop --minimized\n"));
        assert!(text.contains("WantedBy=graphical-session.target"));
        assert!(text.contains("PartOf=graphical-session.target"));
        // Or quitting ends what the app started, and an update never opens the new version.
        assert!(text.contains("ExitType=cgroup\n"));
    }

    #[test]
    fn renders_each_compositors_line() {
        let line = |id: &str| line(id, &args()).unwrap();
        assert_eq!(line("hyprland"), "exec-once = /usr/bin/nectarlink-desktop --minimized");
        assert_eq!(line("sway"), "exec /usr/bin/nectarlink-desktop --minimized");
        assert_eq!(line("i3"), "exec --no-startup-id /usr/bin/nectarlink-desktop --minimized");
        assert_eq!(line("niri"), r#"spawn-at-startup "/usr/bin/nectarlink-desktop" "--minimized""#);
        assert_eq!(line("labwc"), "/usr/bin/nectarlink-desktop --minimized &");
        assert_eq!(line("river"), "riverctl spawn '/usr/bin/nectarlink-desktop --minimized'");
    }

    #[test]
    fn puts_reads_and_removes_the_block() {
        let profile = profile("sway");
        let config = "set $mod Mod4\nbindsym $mod+Return exec foot\n";
        let launch = line("sway", &args()).unwrap();

        let on = put_block(config, profile, &launch).unwrap();
        assert_eq!(find_block(&on, profile), Block::At(3, 5));
        assert_eq!(read_block(&on, profile).as_deref(), Some("exec /usr/bin/nectarlink-desktop --minimized"));
        assert!(on.starts_with(config));

        // Putting it again replaces the block instead of adding a second.
        let again = put_block(&on, profile, "exec /opt/nectarlink").unwrap();
        assert_eq!(again.matches("NectarLink at login").count(), 2);
        assert_eq!(read_block(&again, profile).as_deref(), Some("exec /opt/nectarlink"));

        // Removing gives back what was there before.
        assert_eq!(remove_block(&on, profile).as_deref(), Some(config));
        assert_eq!(remove_block(config, profile).as_deref(), Some(config));
        assert_eq!(find_block(&remove_block(&again, profile).unwrap(), profile), Block::None);
    }

    #[test]
    fn updating_a_block_changes_only_its_line_where_it_is() {
        let profile = profile("sway");
        let old = put_block("set $mod Mod4\n", profile, "exec /old/nl --minimized").unwrap()
            + "bindsym $mod+q kill";
        let new = update_block(&old, profile, "exec /new/nl --minimized").unwrap();
        assert_eq!(new, old.replace("/old/nl", "/new/nl"));
        // Already current, or no block: nothing changes.
        assert_eq!(update_block(&new, profile, "exec /new/nl --minimized").unwrap(), new);
        assert_eq!(update_block("set $mod Mod4\n", profile, "exec x").unwrap(), "set $mod Mod4\n");
        let broken = old.replace(&end_marker(profile), "");
        assert_eq!(update_block(&broken, profile, "exec x"), None);
    }

    #[test]
    fn a_block_goes_into_an_empty_config_and_keeps_text_after_it() {
        let profile = profile("niri");
        let empty = put_block("", profile, "spawn-at-startup \"x\"").unwrap();
        assert!(empty.starts_with("// >>> NectarLink at login"));
        let tail = format!("{empty}\nbinds {{}}\n");
        assert_eq!(remove_block(&tail, profile).as_deref(), Some("\nbinds {}\n"));
    }

    #[test]
    fn a_file_with_broken_markers_is_left_alone() {
        let profile = profile("sway");
        let (begin, end) = (begin_marker(profile), end_marker(profile));
        let broken = [
            // The end line deleted: everything after the begin could be the user's.
            format!("{begin}\nexec x\nbindsym $mod+q kill\n"),
            // Only an end.
            format!("bindsym $mod+q kill\n{end}\n"),
            // The wrong way round.
            format!("{end}\nbindsym $mod+q kill\n{begin}\n"),
            // Two blocks, or a begin left over above a whole block.
            format!("{begin}\nexec x\n{end}\n{begin}\nexec y\n{end}\n"),
            format!("{begin}\nbindsym $mod+q kill\n{begin}\nexec x\n{end}\n"),
        ];
        for text in &broken {
            assert_eq!(find_block(text, profile), Block::Broken, "{text}");
            assert_eq!(remove_block(text, profile), None, "{text}");
            assert_eq!(put_block(text, profile, "exec z"), None, "{text}");
        }
    }

    #[test]
    fn a_script_gets_the_block_after_its_first_line() {
        let profile = profile("river");
        let init = "#!/bin/sh\nriverctl map normal Super Q close\nexec rivertile -view-padding 6\n";
        let on = put_block(init, profile, "riverctl spawn 'nl'").unwrap();
        assert!(on.starts_with(&format!("#!/bin/sh\n{}\nriverctl spawn 'nl'\n", begin_marker(profile))));
        assert!(on.ends_with("exec rivertile -view-padding 6\n"));
        assert_eq!(remove_block(&on, profile).as_deref(), Some(init));
        // Without a `#!` line it goes at the top.
        let labwc = profile_for(&Session { id: "labwc".to_owned(), kind: Kind::Compositor }).unwrap();
        let on = put_block("swaybg -c '#113344' &\n", labwc, "nl &").unwrap();
        assert!(on.starts_with(&begin_marker(labwc)));
        assert_eq!(remove_block(&on, labwc).as_deref(), Some("swaybg -c '#113344' &\n"));
    }

    #[test]
    fn only_a_script_run_by_a_posix_shell_takes_a_shell_line() {
        for ok in ["#!/bin/sh\n", "#!/usr/bin/env bash\n", "#! /bin/dash -e\n", "#!/usr/bin/env -S zsh -f\n"]
        {
            assert!(runs_in_a_shell(ok), "{ok}");
        }
        for not in [
            "#!/usr/bin/env fish\n",
            "#!/usr/bin/python3\n",
            "#!/usr/bin/env nu\n",
            "riverctl x\n",
            "",
            "#!\n",
        ] {
            assert!(!runs_in_a_shell(not), "{not}");
        }
        assert!(!can_hold_block("#!/usr/bin/env fish\n", profile("bspwm")));
        assert!(can_hold_block("#!/bin/sh\n", profile("bspwm")));
        // labwc runs its autostart with sh whatever it says.
        assert!(can_hold_block("", profile("labwc")));
    }
}
