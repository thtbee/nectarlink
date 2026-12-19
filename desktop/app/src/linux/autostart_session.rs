// SPDX-License-Identifier: GPL-3.0-or-later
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
pub(crate) fn systemd_info(is_active: impl Fn(&str) -> Option<String>) -> Systemd {
    let state = |target: &str| is_active(target).map(|s| s.trim().to_owned());
    let graphical = state("graphical-session.target");
    let available = graphical
        .as_deref()
        .is_some_and(|s| matches!(s, "active" | "inactive" | "activating" | "deactivating" | "failed"));
    Systemd {
        available,
        graphical_target: graphical.as_deref() == Some("active"),
        xdg_target: available && state("xdg-desktop-autostart.target").as_deref() == Some("active"),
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

// ── quoting ──────────────────────────────────────────────────────────────────

/// One word for a POSIX shell: as it is when it is plain, else in single quotes.
pub(crate) fn sh_quote(arg: &str) -> String {
    let plain = !arg.is_empty()
        && arg.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-')
        });
    if plain { arg.to_owned() } else { format!("'{}'", arg.replace('\'', r"'\''")) }
}

fn sh_line(args: &[String]) -> String {
    args.iter().map(|a| sh_quote(a)).collect::<Vec<_>>().join(" ")
}

fn kdl_string(arg: &str) -> String {
    format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\""))
}

/// One word in a unit's `ExecStart=`: quoted when it needs it, with `%` and
/// `$` doubled because systemd expands both.
pub(crate) fn systemd_arg(arg: &str) -> String {
    let escaped = arg.replace('%', "%%").replace('$', "$$");
    if escaped.is_empty() || escaped.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\')) {
        format!("\"{}\"", escaped.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        escaped
    }
}

// ── systemd user unit ────────────────────────────────────────────────────────

pub(crate) const UNIT_NAME: &str = "nectarlink-autostart.service";

pub(crate) fn unit_path(config_dir: &Path) -> PathBuf {
    config_dir.join("systemd").join("user").join(UNIT_NAME)
}

pub(crate) fn unit_text(args: &[String]) -> String {
    let exec = args.iter().map(|a| systemd_arg(a)).collect::<Vec<_>>().join(" ");
    format!(
        "[Unit]\n\
         Description=NectarLink at login\n\
         After=graphical-session.target\n\
         PartOf=graphical-session.target\n\
         StartLimitIntervalSec=60\n\
         StartLimitBurst=3\n\
         \n\
         [Service]\n\
         ExecStart={exec}\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         \n\
         [Install]\n\
         WantedBy=graphical-session.target\n"
    )
}

// ── compositor config blocks ─────────────────────────────────────────────────

/// How to start a program from one compositor's config.
pub(crate) struct Profile {
    pub id: &'static str,
    /// Relative to the config directory, or to the home folder when it starts with `~/`. The first one that exists is used.
    pub files: &'static [&'static str],
    pub comment: &'static str,
    pub line: fn(&[String]) -> String,
    /// Files whose presence means the config is not the live one: leave it alone.
    pub refuse_if_present: &'static [&'static str],
}

pub(crate) const PROFILES: &[Profile] = &[
    Profile {
        id: "hyprland",
        files: &["hypr/hyprland.conf"],
        comment: "#",
        line: |a| format!("exec-once = {}", sh_line(a)),
        // A Lua config next to the conf may be the live one: don't guess.
        refuse_if_present: &["hypr/hyprland.lua"],
    },
    Profile {
        id: "sway",
        files: &["sway/config", "~/.sway/config"],
        comment: "#",
        line: |a| format!("exec {}", sh_line(a)),
        refuse_if_present: &[],
    },
    Profile {
        id: "i3",
        files: &["i3/config", "~/.i3/config"],
        comment: "#",
        line: |a| format!("exec --no-startup-id {}", sh_line(a)),
        refuse_if_present: &[],
    },
    Profile {
        id: "niri",
        files: &["niri/config.kdl"],
        comment: "//",
        line: |a| {
            format!("spawn-at-startup {}", a.iter().map(|x| kdl_string(x)).collect::<Vec<_>>().join(" "))
        },
        refuse_if_present: &[],
    },
    Profile {
        id: "labwc",
        files: &["labwc/autostart"],
        comment: "#",
        line: |a| format!("{} &", sh_line(a)),
        refuse_if_present: &[],
    },
    Profile {
        id: "bspwm",
        files: &["bspwm/bspwmrc"],
        comment: "#",
        line: |a| format!("{} &", sh_line(a)),
        refuse_if_present: &[],
    },
    Profile {
        id: "river",
        files: &["river/init"],
        comment: "#",
        line: |a| format!("riverctl spawn {}", sh_quote(&sh_line(a))),
        refuse_if_present: &[],
    },
];

pub(crate) fn profile_for(session: &Session) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == session.id)
}

const BEGIN: &str =
    "NectarLink at login (managed by NectarLink: Settings > General; turning it off removes it)";
const END: &str = "NectarLink at login";

fn begin_marker(profile: &Profile) -> String {
    format!("{} >>> {BEGIN} >>>", profile.comment)
}

fn end_marker(profile: &Profile) -> String {
    format!("{} <<< {END} <<<", profile.comment)
}

/// The line range (first, last) of the block in `text`, when there is one.
fn block_lines(text: &str, profile: &Profile) -> Option<(usize, usize)> {
    let (begin, end) = (begin_marker(profile), end_marker(profile));
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|l| l.trim() == begin)?;
    let last = first + lines[first..].iter().position(|l| l.trim() == end)?;
    Some((first, last))
}

pub(crate) fn has_block(text: &str, profile: &Profile) -> bool {
    block_lines(text, profile).is_some()
}

/// The block's launch line, when there is a block.
#[cfg(test)]
pub(crate) fn read_block(text: &str, profile: &Profile) -> Option<String> {
    let (first, last) = block_lines(text, profile)?;
    text.lines()
        .skip(first + 1)
        .take(last - first - 1)
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

/// `text` without the block, and without the blank line put before it.
pub(crate) fn remove_block(text: &str, profile: &Profile) -> String {
    let Some((first, last)) = block_lines(text, profile) else {
        return text.to_owned();
    };
    let lines: Vec<&str> = text.lines().collect();
    let from = if first > 0 && lines[first - 1].trim().is_empty() { first - 1 } else { first };
    let mut kept: Vec<&str> = lines[..from].to_vec();
    kept.extend(&lines[last + 1..]);
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// `text` with the block in place of any earlier one, appended after a blank line.
pub(crate) fn put_block(text: &str, profile: &Profile, args: &[String]) -> String {
    let base = remove_block(text, profile);
    let base = base.trim_end();
    let block = format!("{}\n{}\n{}\n", begin_marker(profile), (profile.line)(args), end_marker(profile));
    if base.is_empty() { block } else { format!("{base}\n\n{block}") }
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
    fn quotes_words_for_shells_systemd_and_kdl() {
        assert_eq!(sh_quote("/usr/bin/nectarlink-desktop"), "/usr/bin/nectarlink-desktop");
        assert_eq!(sh_quote("/home/a b/it's"), r"'/home/a b/it'\''s'");
        assert_eq!(systemd_arg("/opt/a b/nectarlink"), "\"/opt/a b/nectarlink\"");
        assert_eq!(systemd_arg("100%$"), "100%%$$");
        assert_eq!(kdl_string(r#"a"b\"#), r#""a\"b\\""#);
    }

    #[test]
    fn the_unit_starts_minimized_with_the_graphical_session() {
        let text = unit_text(&args());
        assert!(text.contains("ExecStart=/usr/bin/nectarlink-desktop --minimized\n"));
        assert!(text.contains("WantedBy=graphical-session.target"));
        assert!(text.contains("PartOf=graphical-session.target"));
    }

    #[test]
    fn renders_each_compositors_line() {
        let line = |id: &str| (PROFILES.iter().find(|p| p.id == id).unwrap().line)(&args());
        assert_eq!(line("hyprland"), "exec-once = /usr/bin/nectarlink-desktop --minimized");
        assert_eq!(line("sway"), "exec /usr/bin/nectarlink-desktop --minimized");
        assert_eq!(line("i3"), "exec --no-startup-id /usr/bin/nectarlink-desktop --minimized");
        assert_eq!(line("niri"), r#"spawn-at-startup "/usr/bin/nectarlink-desktop" "--minimized""#);
        assert_eq!(line("labwc"), "/usr/bin/nectarlink-desktop --minimized &");
        assert_eq!(line("river"), "riverctl spawn '/usr/bin/nectarlink-desktop --minimized'");
    }

    #[test]
    fn puts_reads_and_removes_the_block() {
        let profile = profile_for(&Session { id: "sway".to_owned(), kind: Kind::Compositor }).unwrap();
        let config = "set $mod Mod4\nbindsym $mod+Return exec foot\n";

        let on = put_block(config, profile, &args());
        assert!(has_block(&on, profile));
        assert_eq!(read_block(&on, profile).as_deref(), Some("exec /usr/bin/nectarlink-desktop --minimized"));
        assert!(on.starts_with(config));

        // Putting it again replaces the block instead of adding a second.
        let again = put_block(&on, profile, &["/opt/nectarlink".to_owned()]);
        assert_eq!(again.matches("NectarLink at login").count(), 2);
        assert_eq!(read_block(&again, profile).as_deref(), Some("exec /opt/nectarlink"));

        // Removing gives back what was there before.
        assert_eq!(remove_block(&on, profile), config);
        assert_eq!(remove_block(config, profile), config);
        assert!(!has_block(&remove_block(&again, profile), profile));
    }

    #[test]
    fn a_block_goes_into_an_empty_config_and_keeps_text_after_it() {
        let profile = profile_for(&Session { id: "niri".to_owned(), kind: Kind::Compositor }).unwrap();
        let empty = put_block("", profile, &args());
        assert!(empty.starts_with("// >>> NectarLink at login"));
        let tail = format!("{empty}\nbinds {{}}\n");
        assert_eq!(remove_block(&tail, profile), "\nbinds {}\n");
    }

    #[test]
    fn an_unfinished_block_is_left_alone() {
        let profile = profile_for(&Session { id: "sway".to_owned(), kind: Kind::Compositor }).unwrap();
        let text = format!("{}\nexec x\n", begin_marker(profile));
        assert!(!has_block(&text, profile));
        assert_eq!(remove_block(&text, profile), text);
    }
}
