// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the app and the updater tell each other through the shared folder,
//! `%ProgramData%\Nectarlink`, where every account on the PC may write. The updater,
//! which runs as SYSTEM, trusts none of it: each file only chooses between things it
//! would do anyway. An installation that's only one account's has all of it in its data folder.

use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;

use crate::{
    download::{is_plain_file, open_staged},
    previous::Why,
    version::Channel,
};

/// Where the app leaves a downloaded installer for the task:
/// `%ProgramData%\Nectarlink\updates`. Anyone may write here; the task only
/// runs a copy that matches the release's own sums.
#[cfg(windows)]
pub fn staging_dir() -> PathBuf {
    if crate::win::scope::only_me()
        && let Some(data) = crate::watch::data_dir()
    {
        return data.join("update").join("updates");
    }
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        .join("Nectarlink")
        .join("updates")
}

/// Where the app tells the update task which channel to follow.
#[cfg(windows)]
pub fn service_channel_file() -> PathBuf {
    staging_dir().with_file_name("update-channel")
}

/// The channel for the update task: any user may set it, and it only picks
/// between this repository's own builds, which the task checks as always.
/// Anything but `stable` or `nightly` is ignored.
#[cfg(windows)]
pub fn read_service_channel() -> Option<Channel> {
    Channel::parse(&read_small_file(&service_channel_file())?)
}

/// There's no update task elsewhere, so nobody tells it a channel.
#[cfg(not(windows))]
pub fn read_service_channel() -> Option<Channel> {
    None
}

/// The file where versions before per-account choices kept whether updates
/// install by themselves: `on` or `off`, the last choice anyone made. Its
/// `off` still counts; nothing writes it any more, and a choice clears it.
#[cfg(windows)]
pub fn legacy_auto_file() -> PathBuf {
    staging_dir().with_file_name("update-auto")
}

/// Whether updates may install by themselves on this PC, as the update task
/// finds it. The app reads it the same way, and asks for an administrator
/// when the task wouldn't install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachineAuto {
    /// The place for each account's "off" is there, and set up so that
    /// only that account or an administrator can lift it.
    pub trusted: bool,
    /// Some account turned automatic installs off.
    pub someone_off: bool,
    /// The shared file from earlier versions: `Some(false)` is an "off" from then.
    pub legacy: Option<bool>,
}

impl MachineAuto {
    /// Why the task installs nothing, for its log; `None` when it may install.
    /// Without a trusted place for them, an account's "off" could have been
    /// lifted by another account, so nothing installs by itself.
    pub fn refusal(self) -> Option<&'static str> {
        if !self.trusted {
            Some("the place for each account's choice isn't set up; updates wait for an administrator")
        } else if self.someone_off || self.legacy == Some(false) {
            Some("automatic updates are off on this PC")
        } else {
            None
        }
    }

    pub fn task_installs(self) -> bool {
        self.refusal().is_none()
    }
}

#[cfg(windows)]
pub fn machine_auto() -> MachineAuto {
    if crate::win::scope::only_me() {
        // Nobody else's: the app goes by the account's own setting.
        return MachineAuto { trusted: true, someone_off: false, legacy: None };
    }
    let marked = crate::win::update_off::state();
    MachineAuto {
        trusted: marked.trusted,
        someone_off: marked.anyone_off,
        legacy: read_small_file(&legacy_auto_file()).and_then(|v| parse_service_auto(&v)),
    }
}

/// No update task elsewhere: nothing keeps it from installing.
#[cfg(not(windows))]
pub fn machine_auto() -> MachineAuto {
    MachineAuto { trusted: true, someone_off: false, legacy: None }
}

/// `on` or `off`; anything else is no choice at all.
pub fn parse_service_auto(value: &str) -> Option<bool> {
    match value.trim() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// Where the app answers how a new version's trial went.
#[cfg(windows)]
pub fn trial_file() -> PathBuf {
    staging_dir().with_file_name("update-trial")
}

/// What the app says about a version it was to try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Runs,
    DoesntRun,
    /// Not now: somebody uses the PC again.
    Later,
}

/// The app's answer about `version`.
pub fn trial_answer(version: &str, answer: Answer) -> String {
    let answer = match answer {
        Answer::Runs => "ok",
        Answer::DoesntRun => "no",
        Answer::Later => "later",
    };
    format!("{answer} {version}")
}

/// What `answer` says about `version`; `None` when it's about something else.
pub fn read_trial_answer(answer: &str, version: &str) -> Option<Answer> {
    let (answer, about) = answer.trim().split_once(' ')?;
    if about != version {
        return None;
    }
    match answer {
        "ok" => Some(Answer::Runs),
        "no" => Some(Answer::DoesntRun),
        "later" => Some(Answer::Later),
        _ => None,
    }
}

/// What the app and the watching updater want from the update task, besides installing the latest
/// release, which it does when nobody asks for anything. The task checks each against what only
/// administrators can change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// This version ran properly.
    RanWell(String),
    /// To go back to this version.
    GoBack(String, Why),
    /// To remove the version that was kept long enough.
    Tidy,
}

impl std::fmt::Display for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ask::RanWell(version) => write!(f, "ran-well {version}"),
            Ask::GoBack(version, Why::Asked) => write!(f, "back {version}"),
            Ask::GoBack(version, Why::ItFailed) => write!(f, "failed {version}"),
            Ask::Tidy => f.write_str("tidy"),
        }
    }
}

impl Ask {
    pub fn parse(text: &str) -> Option<Ask> {
        let text = text.trim();
        if text == "tidy" {
            return Some(Ask::Tidy);
        }
        let (what, version) = text.split_once(' ')?;
        crate::version::compare(version, version)?;
        let version = version.to_owned();
        match what {
            "ran-well" => Some(Ask::RanWell(version)),
            "back" => Some(Ask::GoBack(version, Why::Asked)),
            "failed" => Some(Ask::GoBack(version, Why::ItFailed)),
            _ => None,
        }
    }
}

#[cfg(windows)]
fn ask_file() -> PathBuf {
    staging_dir().with_file_name("update-ask")
}

/// Leaves what's wanted for the task, which is started next.
#[cfg(windows)]
pub fn ask(what: &Ask) -> std::io::Result<()> {
    std::fs::write(ask_file(), what.to_string())
}

/// Asks the update task for `what`, and waits until it has read that. A task that's busy with
/// something else isn't started a second time, so it's asked again for up to a minute. False when
/// nobody took it: nothing does it later.
#[cfg(windows)]
pub fn ask_the_task(what: &Ask) -> bool {
    use std::time::Duration;
    for _ in 0..12 {
        if ask(what).is_err() {
            break;
        }
        if crate::tasks::start(crate::tasks::UPDATE) {
            for _ in 0..25 {
                std::thread::sleep(Duration::from_millis(200));
                if !ask_file().exists() {
                    return true;
                }
            }
        } else {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    withdraw_ask();
    false
}

/// Whoever asked gave up: nothing does it later.
#[cfg(windows)]
pub fn withdraw_ask() {
    let _ = std::fs::remove_file(ask_file());
}

/// What was asked, once.
#[cfg(windows)]
pub fn take_ask() -> Option<Ask> {
    take_ask_in(&ask_file(), std::time::SystemTime::now())
}

/// How long the task may take to start. Asked while it ran for something else, it isn't started
/// again, and by the next time it runs nobody expects this any more.
#[cfg(any(windows, test))]
const ASK_COUNTS_FOR: std::time::Duration = std::time::Duration::from_secs(60);

#[cfg(any(windows, test))]
pub(crate) fn take_ask_in(file: &Path, now: std::time::SystemTime) -> Option<Ask> {
    let written = std::fs::symlink_metadata(file).and_then(|meta| meta.modified()).ok()?;
    let asked = read_small_file(file).and_then(|text| Ask::parse(&text));
    let _ = std::fs::remove_file(file);
    let ago = now.duration_since(written).unwrap_or_else(|ahead| ahead.duration());
    asked.filter(|_| ago <= ASK_COUNTS_FOR)
}

/// A short regular file's text: never through a link, and never more than a
/// few bytes, since any user may write in the shared folder.
pub fn read_small_file(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = open_staged(path).ok()?;
    if !is_plain_file(&file).unwrap_or(false) {
        return None;
    }
    const MOST: u64 = 80;
    let mut text = String::new();
    file.take(MOST + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= MOST).then_some(text)
}

pub fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_file())
}
