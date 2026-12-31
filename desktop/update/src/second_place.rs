// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where updates come from when GitHub doesn't give them: the project's own
//! copy of the feeds and the newest builds, filled by the release workflows
//! (`.github/scripts/second-place.py`).
//!
//! It's only asked once GitHub failed, every time anew, and it's trusted with
//! nothing: its feed has to hold against the same built-in keys and the same
//! "never older than one already read" as GitHub's (`feed.rs`), and a file has
//! to have the size and SHA-256 the signed feed gives. The feed goes on naming
//! GitHub's address for each file; where the same file is here follows from its
//! version and name alone. Redirects aren't followed at all.

use std::path::Path;

use sha2::{Digest, Sha256};

use crate::{
    feed,
    http::{Http, Progress},
    version::Channel,
};

const SECOND_PLACE: &str = "https://downloads.nectarlink.org/";

pub fn feed_url(channel: Channel) -> String {
    format!("{SECOND_PLACE}channels/{}.sig.json", channel.as_str())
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
        .then(|| format!("{SECOND_PLACE}v{version}/{name}"))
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
    fn github(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String>;
    fn second(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String>;
    /// Tries [`Places::github`] makes as long as nothing at all comes.
    fn github_silent(&self) -> u32;
    /// GitHub once more, with all the tries and the time a download gets that isn't
    /// anywhere else.
    fn github_patiently(
        &self,
        url: &str,
        to: &Path,
        limit: u64,
        progress: Progress<'_>,
    ) -> Result<(), String>;
}

struct Web<'a> {
    http: Http,
    go_on: &'a dyn Fn() -> bool,
    /// Tries at GitHub as long as it gives nothing at all.
    github_silent: u32,
}

impl Places for Web<'_> {
    fn go_on(&self) -> bool {
        (self.go_on)()
    }

    fn github(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String> {
        (self.http.download_first)(url, to, limit, self.github_silent, self.go_on, progress)
    }

    fn second(&self, url: &str, to: &Path, limit: u64, progress: Progress<'_>) -> Result<(), String> {
        (self.http.download_direct)(url, to, limit, self.go_on, progress)
    }

    fn github_silent(&self) -> u32 {
        self.github_silent
    }

    fn github_patiently(
        &self,
        url: &str,
        to: &Path,
        limit: u64,
        progress: Progress<'_>,
    ) -> Result<(), String> {
        (self.http.download)(url, to, limit, self.go_on, progress)
    }
}

/// Downloads `wanted` to `to`, from GitHub or else from the second place, and
/// checks it: after `Ok` the file at `to` has the feed's SHA-256. What's there
/// from a download that stopped is gone on with, whichever place it came from,
/// so nothing is loaded twice unless it was wrong. Takes `limit` bytes at most.
/// After an error it only tries again, there or at the second place, while
/// `go_on` says so. Where GitHub gives nothing at all it's tried twice, and once
/// if it gave no feed either. When nothing comes from the second place either, it
/// gets all its tries after that: the PC may just have woken up, or something on
/// the way takes long before it lets the first byte through.
pub fn download(
    wanted: &Wanted<'_>,
    to: &Path,
    limit: u64,
    http: Http,
    go_on: &dyn Fn() -> bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), Failed> {
    let github_silent = if feed::second_gave_last() { 1 } else { 2 };
    download_from(&Web { http, go_on, github_silent }, wanted, to, limit, &mut progress)
}

fn download_from(
    places: &dyn Places,
    wanted: &Wanted<'_>,
    to: &Path,
    limit: u64,
    progress: Progress<'_>,
) -> Result<(), Failed> {
    let is_it = || is_file(to, wanted.sha256).map_err(|e| Failed::Disk(e.to_string()));
    let length = || to.metadata().map_or(0, |file| file.len());
    let had = length();
    let mut damaged = false;
    let github = match places.github(wanted.url, to, limit, progress) {
        Ok(()) if is_it()? => return Ok(()),
        Ok(()) => {
            damaged = true;
            remove(to)?;
            "checksum mismatch".to_owned()
        }
        // The other place can't help with that.
        Err(e) if e.starts_with("write: ") => return Err(Failed::Disk(e)),
        Err(e) => e,
    };
    let failed = |e: String| if damaged { Failed::Damaged } else { Failed::Network(e) };
    let Some(url) = file_url(wanted.version, wanted.name).filter(|_| places.go_on()) else {
        return Err(failed(github));
    };
    tracing::info!(error = github, url, "GitHub didn't give the file; asking the second place");
    let left_soon = !damaged && (!github.starts_with("HTTP ") || places.github_silent() <= 1);
    let signed = if wanted.size > 0 { limit.min(wanted.size) } else { limit };
    let second = loop {
        // What's there already may be what's wrong, so then it's loaded whole, once.
        let goes_on = length() > 0;
        match places.second(&url, to, signed, progress) {
            Ok(()) if is_it()? => {
                tracing::info!(url, "the file came from the second place");
                return Ok(());
            }
            Ok(()) => {
                remove(to)?;
                if !goes_on {
                    return Err(Failed::Damaged);
                }
            }
            Err(e) if e.starts_with("write: ") => return Err(Failed::Disk(e)),
            Err(e) => break e,
        }
    };
    if !left_soon || length() != had || !places.go_on() {
        return Err(failed(format!("GitHub: {github}; second place: {second}")));
    }
    tracing::info!(error = second, "the second place gave nothing either; trying GitHub for longer");
    match places.github_patiently(wanted.url, to, limit, progress) {
        Ok(()) if is_it()? => Ok(()),
        Ok(()) => {
            remove(to)?;
            Err(Failed::Damaged)
        }
        Err(e) if e.starts_with("write: ") => Err(Failed::Disk(e)),
        Err(e) => Err(failed(format!("GitHub: {e}; second place: {second}"))),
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
    const SECOND: &str = "https://downloads.nectarlink.org/v0.1.8/app.exe";
    const FILE: &[u8] = b"the installer, as it was signed";

    /// What a place has, and after how many bytes it stops with an error.
    struct Has(&'static [u8], Option<(usize, &'static str)>);

    struct Fake {
        github: Has,
        second: Has,
        /// GitHub's answer when it's asked patiently; not expected when `None`.
        patient: Option<Has>,
        silent: u32,
        go_on: bool,
        /// Who was asked, from which byte on.
        asked: RefCell<Vec<(String, u64)>>,
    }

    impl Fake {
        fn new(github: Has, second: Has) -> Fake {
            Fake { github, second, patient: None, silent: 2, go_on: true, asked: RefCell::default() }
        }

        /// Goes on after what's there, like the real downloads.
        fn give(&self, has: &Has, url: &str, to: &Path, limit: u64) -> Result<(), String> {
            let mut file = std::fs::read(to).unwrap_or_default();
            self.asked.borrow_mut().push((url.to_owned(), file.len() as u64));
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
            let asked = self.asked.borrow();
            let place = |url: &str| match url {
                GITHUB => "github",
                SECOND => "second",
                _ => "patient",
            };
            asked.iter().map(|(url, from)| (place(url), *from)).collect()
        }
    }

    impl Places for Fake {
        fn go_on(&self) -> bool {
            self.go_on
        }

        fn github(&self, url: &str, to: &Path, limit: u64, _: Progress<'_>) -> Result<(), String> {
            assert_eq!(url, GITHUB);
            self.give(&self.github, url, to, limit)
        }

        fn second(&self, url: &str, to: &Path, limit: u64, _: Progress<'_>) -> Result<(), String> {
            assert_eq!(url, SECOND);
            self.give(&self.second, url, to, limit)
        }

        fn github_silent(&self) -> u32 {
            self.silent
        }

        fn github_patiently(&self, url: &str, to: &Path, limit: u64, _: Progress<'_>) -> Result<(), String> {
            assert_eq!(url, GITHUB);
            self.give(self.patient.as_ref().expect("GitHub had all its tries"), "patient", to, limit)
        }
    }

    const WRONG: &[u8] = b"something else, just as long...";

    fn size() -> u64 {
        FILE.len() as u64
    }

    #[test]
    fn the_second_place_isnt_asked_when_github_works() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(FILE, None), Has(WRONG, None));
        assert_eq!(places.run(size(), &to), Ok(()));
        assert_eq!(places.asked(), [("github", 0)]);
    }

    #[test]
    fn whatever_github_answers_the_second_place_goes_on_where_it_stopped() {
        for (error, stops) in [
            ("connect: timed out", 0),
            ("HTTP 404", 0),
            ("HTTP 503", 0),
            ("HTTP 302", 0),
            ("the download ended early", 9),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let to = dir.path().join("part");
            let places = Fake::new(Has(FILE, Some((stops, error))), Has(FILE, None));
            assert_eq!(places.run(size(), &to), Ok(()), "{error}");
            assert_eq!(places.asked(), [("github", 0), ("second", stops as u64)], "{error}");
            assert_eq!(std::fs::read(&to).unwrap(), FILE);
        }
    }

    #[test]
    fn a_wrong_file_from_github_is_loaded_whole_from_the_second_place() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(WRONG, None), Has(FILE, None));
        assert_eq!(places.run(size(), &to), Ok(()));
        assert_eq!(places.asked(), [("github", 0), ("second", 0)]);
        assert_eq!(std::fs::read(&to).unwrap(), FILE);
    }

    #[test]
    fn a_wrong_start_from_github_is_loaded_again_once() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(WRONG, Some((9, "HTTP 503"))), Has(FILE, None));
        assert_eq!(places.run(size(), &to), Ok(()));
        assert_eq!(places.asked(), [("github", 0), ("second", 9), ("second", 0)]);
    }

    #[test]
    fn a_wrong_file_from_the_second_place_is_never_kept() {
        for github in [Has(FILE, Some((0, "HTTP 503"))), Has(FILE, Some((9, "HTTP 503"))), Has(WRONG, None)] {
            let dir = tempfile::tempdir().unwrap();
            let to = dir.path().join("part");
            let places = Fake::new(github, Has(WRONG, None));
            assert_eq!(places.run(size(), &to), Err(Failed::Damaged));
            assert!(!to.exists());
            assert!(places.asked().len() <= 3, "it doesn't go on forever");
        }
        // Nor one that's longer than the signed size.
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(FILE, Some((0, "HTTP 503"))), Has(WRONG, None));
        assert!(matches!(places.run(size() - 1, &to), Err(Failed::Network(e)) if e.contains("too large")));
        assert!(!to.exists());
    }

    #[test]
    fn both_failing_says_both_and_keeps_what_came() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(FILE, Some((4, "HTTP 503"))), Has(FILE, Some((12, "HTTP 404"))));
        let failed = places.run(size(), &to).unwrap_err();
        assert_eq!(failed, Failed::Network("GitHub: HTTP 503; second place: HTTP 404".into()));
        assert_eq!(std::fs::read(&to).unwrap(), &FILE[..12], "for the next try");
    }

    #[test]
    fn github_gets_all_its_tries_when_nothing_comes_from_either() {
        let nothing = |error| Has(FILE, Some((0, error)));
        let silent = || nothing("connect: timed out");
        let run = |mut places: Fake, silent: u32, patient: Has, part: &[u8]| {
            let dir = tempfile::tempdir().unwrap();
            let to = dir.path().join("part");
            if !part.is_empty() {
                std::fs::write(&to, part).unwrap();
            }
            (places.patient, places.silent) = (Some(patient), silent);
            let ended = places.run(size(), &to);
            if ended.is_ok() {
                assert_eq!(std::fs::read(&to).unwrap(), FILE);
            }
            (ended, places.asked())
        };
        let all = |from| vec![("github", from), ("second", from), ("patient", from)];
        // A PC that just woke up, or a slow way to GitHub and none to the second place.
        assert_eq!(run(Fake::new(silent(), silent()), 2, Has(FILE, None), b""), (Ok(()), all(0)));
        // The second place answers, without the file.
        let places = Fake::new(silent(), nothing("HTTP 404"));
        assert_eq!(run(places, 2, Has(FILE, None), b""), (Ok(()), all(0)));
        // With what an earlier download left.
        assert_eq!(run(Fake::new(silent(), silent()), 2, Has(FILE, None), &FILE[..9]), (Ok(()), all(9)));
        // One try, as the feed came from the second place: an error ended that too.
        let places = Fake::new(nothing("HTTP 503"), silent());
        assert_eq!(run(places, 1, Has(FILE, None), b""), (Ok(()), all(0)));
        // What comes then is held to the same checksum.
        assert_eq!(run(Fake::new(silent(), silent()), 2, Has(WRONG, None), b"").0, Err(Failed::Damaged));
        let ended = run(Fake::new(silent(), silent()), 2, nothing("send: reset"), b"").0;
        let both = "GitHub: send: reset; second place: connect: timed out";
        assert_eq!(ended, Err(Failed::Network(both.into())));
    }

    #[test]
    fn one_that_isnt_wanted_any_more_isnt_asked_for_again() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let mut places = Fake::new(Has(FILE, Some((9, "HTTP 503"))), Has(FILE, None));
        places.go_on = false;
        assert_eq!(places.run(size(), &to), Err(Failed::Network("HTTP 503".into())));
        assert_eq!(places.asked(), [("github", 0)]);
        assert_eq!(std::fs::read(&to).unwrap(), &FILE[..9], "for the next try");
    }

    #[test]
    fn a_full_disk_isnt_the_networks_fault() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("part");
        let places = Fake::new(Has(FILE, Some((4, "write: no space"))), Has(FILE, None));
        assert_eq!(places.run(size(), &to), Err(Failed::Disk("write: no space".into())));
        assert_eq!(places.asked(), [("github", 0)]);
    }

    #[test]
    fn only_published_versions_and_plain_names_have_an_address() {
        assert_eq!(file_url("0.1.8", "app.exe").as_deref(), Some(SECOND));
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
