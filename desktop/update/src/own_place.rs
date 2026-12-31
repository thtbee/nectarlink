// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where updates come from first: the project's own copy of the feeds and the
//! newest builds, filled by the release workflows
//! (`.github/scripts/second-place.py`). GitHub is behind it.
//!
//! It's asked every time anew, and it's trusted with nothing: its feed has to
//! hold against the same built-in keys and the same "never older than one
//! already read" as GitHub's (`feed.rs`), and a file has to have the size and
//! SHA-256 the signed feed gives. The feed names GitHub's address for each
//! file; where the same file is here follows from its version and name alone.
//! Redirects aren't followed at all here. GitHub's are, on https only: the
//! project may have another address there by now.

use std::path::Path;

use sha2::{Digest, Sha256};

use crate::{
    feed,
    http::{Http, Progress},
    version::Channel,
};

const OWN_PLACE: &str = "https://downloads.nectarlink.org/";

pub fn feed_url(channel: Channel) -> String {
    format!("{OWN_PLACE}channels/{}.sig.json", channel.as_str())
}

/// Where the file `name` of `version` is. `None` for anything but a published
/// version (`1.2.3` or `1.2.3-nightly.4`) and a plain file name.
fn file_url(version: &str, name: &str) -> Option<String> {
    let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let (release, nightly) = match version.split_once("-nightly.") {
        Some((release, nightly)) => (release, Some(nightly)),
        None => (version, None),
    };
    let published = release.split('.').count() == 3 && release.split('.').all(number);
    (published && nightly.is_none_or(number) && feed::is_plain_name(name))
        .then(|| format!("{OWN_PLACE}v{version}/{name}"))
}

/// A file a signed feed names.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    pub version: &'a str,
    pub name: &'a str,
    /// GitHub's address for it.
    pub url: &'a str,
    pub sha256: &'a str,
    /// In bytes; 0 when the feed doesn't say.
    pub size: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failed {
    Network(String),
    /// What came isn't the file the feed names.
    Damaged,
    Disk(String),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failed::Network(e) | Failed::Disk(e) => f.write_str(e),
            Failed::Damaged => f.write_str("checksum mismatch"),
        }
    }
}

/// The two places, as a download asks them: each goes on where `to` stops.
trait Places {
    /// Whether to try again, or at the other place, after an error.
    fn go_on(&self) -> bool;
    /// One try as long as nothing at all comes, more once something has.
    fn own(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String>;
    /// With all the tries and the time a download gets that isn't anywhere else.
    fn github(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String>;
    /// Leaves soon when nothing at all comes.
    fn github_soon(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String>;
}

struct Web<'a> {
    http: Http,
    go_on: &'a dyn Fn() -> bool,
}

/// Tries at GitHub that bring nothing at all, when our own place did give something.
const GITHUB_SILENT: u32 = 2;

impl Places for Web<'_> {
    fn go_on(&self) -> bool {
        (self.go_on)()
    }

    fn own(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String> {
        (self.http.download_direct)(url, to, limit, self.go_on, progress)
    }

    fn github(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String> {
        (self.http.download)(url, to, limit, self.go_on, progress)
    }

    fn github_soon(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String> {
        (self.http.download_first)(url, to, limit, GITHUB_SILENT, self.go_on, progress)
    }
}

/// Downloads `wanted` to `to`, from our own place or else from GitHub, and
/// checks it: after `Ok` the file at `to` has the feed's SHA-256. What's there
/// from a download that stopped is gone on with, whichever place it came from,
/// so nothing is loaded twice unless it was wrong. Takes `limit` bytes at most.
/// After an error it only tries again, there or at GitHub, while `go_on` says
/// so. When GitHub gives nothing new either, our own place is asked once more:
/// the PC may just have woken up, and GitHub is blocked in some networks.
pub fn download(
    wanted: &Wanted<'_>,
    to: &Path,
    limit: u64,
    http: Http,
    go_on: &dyn Fn() -> bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), Failed> {
    download_from(&Web { http, go_on }, wanted, to, limit, &mut progress)
}

/// What asking one place came to.
enum Got {
    /// The file the feed names.
    It,
    /// Another file. It's gone again.
    Wrong,
    Nothing(String),
}

fn length(file: &Path) -> u64 {
    file.metadata().map_or(0, |file| file.len())
}

/// Has `load` fill `to`, going on with what's there, and checks what came.
fn get(
    mut load: impl FnMut(Progress<'_>) -> Result<(), String>,
    to: &Path,
    sha256: &str,
    progress: Progress<'_>,
) -> Result<Got, Failed> {
    loop {
        // What's there already may be what's wrong, so then it's loaded whole, once.
        let goes_on = length(to) > 0;
        match load(&mut *progress) {
            Ok(()) if is_file(to, sha256).map_err(|e| Failed::Disk(e.to_string()))? => return Ok(Got::It),
            Ok(()) => {
                remove(to)?;
                if !goes_on {
                    return Ok(Got::Wrong);
                }
            }
            // The other place can't help with that.
            Err(e) if e.starts_with("write: ") => return Err(Failed::Disk(e)),
            Err(e) => return Ok(Got::Nothing(e)),
        }
    }
}

fn download_from(
    places: &dyn Places,
    wanted: &Wanted<'_>,
    to: &Path,
    limit: u64,
    progress: Progress<'_>,
) -> Result<(), Failed> {
    let url = file_url(wanted.version, wanted.name);
    let signed = if wanted.size > 0 { limit.min(wanted.size) } else { limit };
    let had = length(to);
    let mut damaged = false;
    let own = match &url {
        Some(url) => {
            match get(|progress| places.own(url, to, signed, progress), to, wanted.sha256, &mut *progress)? {
                Got::It => return Ok(()),
                Got::Wrong => {
                    damaged = true;
                    "checksum mismatch".to_owned()
                }
                Got::Nothing(e) => e,
            }
        }
        None => "not a file that's there".to_owned(),
    };
    let failed = |e: String| if damaged { Failed::Damaged } else { Failed::Network(e) };
    if !places.go_on() {
        return Err(failed(own));
    }
    tracing::info!(error = own, name = wanted.name, "nectarlink.org didn't give the file; asking GitHub");
    let before = length(to);
    let github = |progress: Progress<'_>| {
        if before > had {
            places.github_soon(wanted.url, to, limit, progress)
        } else {
            places.github(wanted.url, to, limit, progress)
        }
    };
    let github = match get(github, to, wanted.sha256, &mut *progress)? {
        Got::It => return Ok(()),
        Got::Wrong => return Err(Failed::Damaged),
        Got::Nothing(e) => e,
    };
    let both = format!("nectarlink.org: {own}; GitHub: {github}");
    // An error is an answer, and stays the same a moment later.
    let may_help = !damaged && !own.starts_with("HTTP ") && length(to) == before && places.go_on();
    let Some(url) = url.filter(|_| may_help) else { return Err(failed(both)) };
    tracing::info!(error = github, "GitHub gave nothing either; asking nectarlink.org once more");
    match get(|progress| places.own(&url, to, signed, progress), to, wanted.sha256, progress)? {
        Got::It => Ok(()),
        Got::Wrong => Err(Failed::Damaged),
        Got::Nothing(_) => Err(failed(both)),
    }
}

/// So the next try starts over, instead of going on after wrong bytes.
fn remove(file: &Path) -> Result<(), Failed> {
    std::fs::remove_file(file).map_err(|e| Failed::Disk(e.to_string()))
}

/// Whether the file at `path` has this SHA-256.
fn is_file(path: &Path, sha256: &str) -> std::io::Result<bool> {
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::open(path)?;
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let read = std::io::Read::read(&mut file, &mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>() == sha256)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const GITHUB: &str = "https://github.com/thtbee/nectarlink/releases/download/v0.1.8/app.exe";
    const OWN: &str = "https://downloads.nectarlink.org/v0.1.8/app.exe";
    const FILE: &[u8] = b"the installer, as it was signed";

    /// What a place has, and after how many bytes it stops with an error.
    #[derive(Clone, Copy)]
    struct Has(&'static [u8], Option<(usize, &'static str)>);

    /// Nothing comes.
    const SILENT: Has = Has(FILE, Some((0, "connect: timed out")));

    struct Fake {
        /// Our own place's answers, one for each time it's asked. The last one repeats.
        own: Vec<Has>,
        github: Has,
        go_on: bool,
        /// Who was asked, from which byte on.
        asked: RefCell<Vec<(&'static str, u64)>>,
    }

    impl Fake {
        fn new(own: Has, github: Has) -> Fake {
            Fake { own: vec![own], github, go_on: true, asked: RefCell::default() }
        }

        /// Goes on after what's there, like the real downloads.
        fn give(&self, has: Has, who: &'static str, to: &Path, limit: u64) -> Result<(), String> {
            let mut file = std::fs::read(to).unwrap_or_default();
            self.asked.borrow_mut().push((who, file.len() as u64));
            let end = has.1.map_or(has.0.len(), |(end, _)| end);
            if has.0.len() as u64 > limit {
                return Err("too large".into());
            }
            if end > file.len() {
                file.extend_from_slice(&has.0[file.len()..end]);
                std::fs::write(to, file).unwrap();
            }
            has.1.map_or(Ok(()), |(_, error)| Err(error.to_owned()))
        }

        fn run(&self, size: u64, to: &Path) -> Result<(), Failed> {
            let sha256: String = Sha256::digest(FILE).iter().map(|b| format!("{b:02x}")).collect();
            let wanted = Wanted { version: "0.1.8", name: "app.exe", url: GITHUB, sha256: &sha256, size };
            download_from(self, &wanted, to, 1 << 20, &mut |_, _| {})
        }

        fn asked(&self) -> Vec<(&'static str, u64)> {
            self.asked.borrow().clone()
        }
    }

    impl Places for Fake {
        fn go_on(&self) -> bool {
            self.go_on
        }

        fn own(&self, url: &str, to: &Path, limit: u64, _: Progress<'_>) -> Result<(), String> {
            assert_eq!(url, OWN);
            let before = self.asked.borrow().iter().filter(|(who, _)| *who == "own").count();
            self.give(self.own[before.min(self.own.len() - 1)], "own", to, limit)
        }

        fn github(&self, url: &str, to: &Path, limit: u64, _: Progress<'_>) -> Result<(), String> {
            assert_eq!(url, GITHUB);
            self.give(self.github, "github", to, limit)
        }

        fn github_soon(&self, url: &str, to: &Path, limit: u64, _: Progress<'_>) -> Result<(), String> {
            assert_eq!(url, GITHUB);
            self.give(self.github, "github, soon", to, limit)
        }
    }

    const WRONG: &[u8] = b"something else, just as long...";

    fn size() -> u64 {
        FILE.len() as u64
    }

    #[test]
    fn github_isnt_asked_when_our_own_place_works() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(FILE, None), Has(WRONG, None));
        assert_eq!(places.run(size(), &to), Ok(()));
        assert_eq!(places.asked(), [("own", 0)]);
    }

    #[test]
    fn whatever_our_own_place_answers_github_goes_on_where_it_stopped() {
        for (error, stops, github) in [
            ("connect: timed out", 0, "github"),
            ("HTTP 404", 0, "github"),
            ("HTTP 503", 0, "github"),
            ("HTTP 302", 0, "github"),
            // It works, so GitHub isn't waited for as long.
            ("the download ended early", 9, "github, soon"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let to = dir.path().join("part");
            let places = Fake::new(Has(FILE, Some((stops, error))), Has(FILE, None));
            assert_eq!(places.run(size(), &to), Ok(()), "{error}");
            assert_eq!(places.asked(), [("own", 0), (github, stops as u64)], "{error}");
            assert_eq!(std::fs::read(&to).unwrap(), FILE);
        }
    }

    #[test]
    fn a_wrong_file_is_loaded_whole_from_the_other() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(WRONG, None), Has(FILE, None));
        assert_eq!(places.run(size(), &to), Ok(()));
        assert_eq!(places.asked(), [("own", 0), ("github", 0)]);
        assert_eq!(std::fs::read(&to).unwrap(), FILE);
    }

    #[test]
    fn a_wrong_start_is_loaded_again_once() {
        // From an earlier download.
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        std::fs::write(&to, &WRONG[..9]).unwrap();
        let places = Fake::new(Has(FILE, None), Has(FILE, None));
        assert_eq!(places.run(size(), &to), Ok(()));
        assert_eq!(places.asked(), [("own", 9), ("own", 0)]);
        // From our own place.
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(WRONG, Some((9, "read: reset"))), Has(FILE, None));
        assert_eq!(places.run(size(), &to), Ok(()));
        assert_eq!(places.asked(), [("own", 0), ("github, soon", 9), ("github, soon", 0)]);
    }

    #[test]
    fn a_wrong_file_is_never_kept() {
        for own in [SILENT, Has(FILE, Some((9, "HTTP 503"))), Has(WRONG, None)] {
            let dir = tempfile::tempdir().unwrap();
            let to = dir.path().join("part");
            let places = Fake::new(own, Has(WRONG, None));
            assert_eq!(places.run(size(), &to), Err(Failed::Damaged));
            assert!(!to.exists());
            assert!(places.asked().len() <= 3, "it doesn't go on forever");
        }
        // Nor one from our own place that's longer than the signed size.
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(WRONG, None), Has(FILE, Some((0, "HTTP 503"))));
        assert!(matches!(places.run(size() - 1, &to), Err(Failed::Network(e)) if e.contains("too large")));
        assert!(!to.exists());
    }

    #[test]
    fn both_failing_says_both_and_keeps_what_came() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(FILE, Some((4, "HTTP 503"))), Has(FILE, Some((12, "HTTP 404"))));
        let failed = places.run(size(), &to).unwrap_err();
        assert_eq!(failed, Failed::Network("nectarlink.org: HTTP 503; GitHub: HTTP 404".into()));
        assert_eq!(std::fs::read(&to).unwrap(), &FILE[..12], "for the next try");
    }

    #[test]
    fn our_own_place_is_asked_once_more_when_github_gives_nothing() {
        let run = |own: &[Has], github: Has| {
            let dir = tempfile::tempdir().unwrap();
            let to = dir.path().join("part");
            let places = Fake { own: own.to_vec(), ..Fake::new(SILENT, github) };
            let ended = places.run(size(), &to);
            if ended.is_ok() {
                assert_eq!(std::fs::read(&to).unwrap(), FILE);
            }
            (ended, places.asked())
        };
        // A PC that just woke up, where GitHub is blocked.
        let (ended, asked) = run(&[SILENT, Has(FILE, None)], SILENT);
        assert_eq!((ended, asked), (Ok(()), vec![("own", 0), ("github", 0), ("own", 0)]));
        // The connection was cut in the middle there.
        let cut = Has(FILE, Some((9, "read: reset")));
        let (ended, asked) = run(&[cut, Has(FILE, None)], SILENT);
        assert_eq!((ended, asked), (Ok(()), vec![("own", 0), ("github, soon", 9), ("own", 9)]));
        // It answered that it hasn't got the file, or gave another one.
        for own in [Has(FILE, Some((0, "HTTP 404"))), Has(WRONG, None)] {
            assert_eq!(run(&[own], SILENT).1, [("own", 0), ("github", 0)]);
        }
        // What comes then is held to the same checksum.
        assert_eq!(run(&[SILENT, Has(WRONG, None)], SILENT).0, Err(Failed::Damaged));
        let both = "nectarlink.org: connect: timed out; GitHub: connect: timed out";
        assert_eq!(run(&[SILENT], SILENT).0, Err(Failed::Network(both.into())));
    }

    #[test]
    fn one_that_isnt_wanted_any_more_isnt_asked_for_again() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let mut places = Fake::new(Has(FILE, Some((9, "HTTP 503"))), Has(FILE, None));
        places.go_on = false;
        assert_eq!(places.run(size(), &to), Err(Failed::Network("HTTP 503".into())));
        assert_eq!(places.asked(), [("own", 0)]);
        assert_eq!(std::fs::read(&to).unwrap(), &FILE[..9], "for the next try");
    }

    #[test]
    fn a_full_disk_isnt_the_networks_fault() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(FILE, Some((4, "write: no space"))), Has(FILE, None));
        assert_eq!(places.run(size(), &to), Err(Failed::Disk("write: no space".into())));
        assert_eq!(places.asked(), [("own", 0)]);
    }

    #[test]
    fn only_published_versions_and_plain_names_have_an_address() {
        assert_eq!(file_url("0.1.8", "app.exe").as_deref(), Some(OWN));
        assert_eq!(
            file_url("0.1.8-nightly.11", "a_b-1.apk").as_deref(),
            Some("https://downloads.nectarlink.org/v0.1.8-nightly.11/a_b-1.apk")
        );
        for version in
            ["", "0.1", "0.1.8.1", "0.1.x", "0.1.8-beta", "0.1.8-nightly.", "0.1.8+x", "0.1.8/..", "../1"]
        {
            assert_eq!(file_url(version, "app.exe"), None, "{version}");
        }
        for name in ["", "../app.exe", "a/b", "a?b", "a#b", "a%2fb", "a b"] {
            assert_eq!(file_url("0.1.8", name), None, "{name}");
        }
        assert_eq!(feed_url(Channel::Nightly), "https://downloads.nectarlink.org/channels/nightly.sig.json");
    }
}
