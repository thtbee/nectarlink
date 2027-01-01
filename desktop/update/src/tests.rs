// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::path::Path;

use crate::{download::*, feed::RELEASE_DOWNLOADS, offer::*, shared::*, version::Channel, *};

/// A feed for 9.0.0 with every kind of file, as feed.rs leaves it.
fn feed9() -> feed::Feed {
    let files = [
        ("Nectarlink-9.0.0-x64-setup.exe", "setup"),
        ("Nectarlink-9.0.0-arm64-setup.exe", "setup-arm64"),
        ("Nectarlink-9.0.0-x86_64.AppImage", "appimage-x64"),
        ("nectarlink_9.0.0_amd64.deb", "deb-amd64"),
        ("nectarlink-9.0.0-1.x86_64.rpm", "rpm-x86_64"),
        ("Nectarlink-9.0.0-aarch64.AppImage", "appimage-arm64"),
        ("nectarlink_9.0.0_arm64.deb", "deb-arm64"),
        ("nectarlink-9.0.0-1.aarch64.rpm", "rpm-aarch64"),
        ("Nectarlink-9.0.0-linux-x86_64.tar.gz", "tarball-x64"),
        ("Nectarlink-9.0.0-linux-aarch64.tar.gz", "tarball-arm64"),
    ];
    feed::Feed {
        schema: 1,
        channel: "stable".into(),
        version: "9.0.0".into(),
        name: None,
        published: None,
        notes: "https://github.com/thtbee/nectarlink/releases/tag/v9".into(),
        files: files
            .iter()
            .map(|(name, path)| feed::FeedFile {
                name: (*name).into(),
                url: format!("{RELEASE_DOWNLOADS}v9/{path}"),
                sha256: "a".repeat(64),
                size: 1,
            })
            .collect(),
        oldest_ok: None,
    }
}

fn service_update(version: &str) -> Update {
    Update {
        version: version.into(),
        name: None,
        notes_url: String::new(),
        installer_url: format!("{RELEASE_DOWNLOADS}v{version}/Nectarlink-{version}-x64-setup.exe"),
        installer_name: format!("Nectarlink-{version}-x64-setup.exe"),
        sha256: "a".repeat(64),
        size: 0,
    }
}

#[test]
fn a_question_nobody_waits_for_any_more_isnt_answered() {
    use std::time::{Duration, SystemTime};
    let dir = tempfile::tempdir().unwrap();
    let (file, now) = (dir.path().join("update-ask"), SystemTime::now());
    let ask = Ask::GoBack("0.1.9".into(), previous::Why::Asked);
    for (after, answered) in [(1, true), (59, true), (62, false), (3 * 86_400, false)] {
        std::fs::write(&file, ask.to_string()).unwrap();
        let taken = take_ask_in(&file, now + Duration::from_secs(after));
        assert_eq!(taken, answered.then(|| ask.clone()), "{after} s later");
        assert!(!file.exists(), "asked once");
    }
    // A clock that was set back.
    std::fs::write(&file, ask.to_string()).unwrap();
    assert_eq!(take_ask_in(&file, now - Duration::from_secs(3600)), None);
    assert_eq!(take_ask_in(&file, now), None);
}

const SETUP: &[&str] = &["-x64-setup.exe"];

/// SHA-256 of `hello`.
const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

#[test]
fn notes_only_open_on_the_projects_page() {
    for ok in [
        "https://github.com/thtbee/nectarlink/releases/tag/v0.1.6",
        "https://github.com/offhive/nectarlink/releases/tag/v0.1.9",
    ] {
        assert_eq!(notes_url(ok), ok);
    }
    for bad in [
        "https://evil.example/thtbee/nectarlink",
        "https://github.com/thtbee/nectarlink.evil.example/x",
        "https://github.com/offhive/nectarlink.evil.example/x",
        "https://github.com/an-owner/nectarlink/releases",
        "http://github.com/thtbee/nectarlink/releases",
        "https://github.com/thtbee/nectarlink/releases\" onclick",
        "file:///C:/Windows/System32/calc.exe",
    ] {
        assert_eq!(notes_url(bad), "https://github.com/offhive/nectarlink/releases", "{bad}");
    }
}

#[test]
fn installer_names_that_are_not_plain_file_names_are_refused() {
    for name in [r"..\..\evil-x64-setup.exe", "Nectarlink-9/../x-x64-setup.exe", "evil-x64-setup.exe"] {
        let mut found = feed9();
        found.files[0].name = name.into();
        assert!(feed_update_for(&found, "0.0.1", &["-x64-setup.exe"]).is_none(), "{name}");
    }
}

#[test]
fn a_feed_becomes_an_update_when_newer_with_a_file_for_this_install() {
    let mut feed = feed9();
    feed.files[0].size = 47_240_305;
    let x64 = feed_update_for(&feed, "0.0.1", &["-x64-setup.exe"]).unwrap();
    assert_eq!(x64.size, 47_240_305);
    assert_eq!(
        (x64.version.as_str(), x64.installer_url.as_str(), x64.sha256.as_str()),
        ("9.0.0", "https://github.com/thtbee/nectarlink/releases/download/v9/setup", "a".repeat(64).as_str())
    );
    let arm64 = feed_update_for(&feed9(), "0.0.1", &["-arm64-setup.exe"]).unwrap();
    assert_eq!(
        (arm64.installer_name.as_str(), arm64.installer_url.as_str()),
        (
            "Nectarlink-9.0.0-arm64-setup.exe",
            "https://github.com/thtbee/nectarlink/releases/download/v9/setup-arm64"
        )
    );
    assert!(feed_update_for(&feed9(), "9.0.0", &["-x64-setup.exe"]).is_none(), "not newer");
    assert!(feed_update_for(&feed9(), "0.0.1", &[".dmg"]).is_none(), "no file for this install");
}

#[test]
fn only_regular_files_are_read_from_the_shared_folder() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("update-channel");
    assert!(!is_regular_file(&file));
    assert!(!is_regular_file(dir.path()));
    std::fs::write(&file, "nightly").unwrap();
    assert!(is_regular_file(&file));
}

#[test]
fn the_service_installs_only_a_newer_official_build_for_its_channel() {
    let ok = |u: &Update, channel| service_accepts_for(u, channel, "0.1.5", SETUP);
    assert_eq!(ok(&service_update("0.1.6"), Channel::Stable), Ok(()));
    assert_eq!(ok(&service_update("0.1.6-nightly.3"), Channel::Nightly), Ok(()));
    // A release is for nightly installs too, a nightly never for stable ones.
    assert_eq!(ok(&service_update("0.1.6"), Channel::Nightly), Ok(()));
    assert!(ok(&service_update("0.1.6-nightly.3"), Channel::Stable).is_err());
    // Never the same version again, an older one, or something that isn't a version.
    for version in ["0.1.5", "0.1.4", "0.1.5-nightly.9", "latest", ""] {
        assert!(ok(&service_update(version), Channel::Nightly).is_err(), "{version}");
    }
}

#[test]
fn the_service_needs_our_download_and_a_checksum() {
    let ok = |u: &Update| service_accepts_for(u, Channel::Stable, "0.1.5", SETUP);
    for url in [
        "https://example.com/Nectarlink-0.1.6-x64-setup.exe".to_owned(),
        "https://github.com/someone/other/releases/download/v0.1.6/Nectarlink-0.1.6-x64-setup.exe".to_owned(),
        format!("{RELEASE_DOWNLOADS}../../../someone/x/releases/download/v1/Nectarlink-0.1.6-x64-setup.exe"),
    ] {
        let mut moved = service_update("0.1.6");
        moved.installer_url = url.clone();
        assert!(ok(&moved).is_err(), "{url}");
    }
    for name in ["setup.exe", "Nectarlink-0.1.6.msi", r"..\Nectarlink-0.1.6-x64-setup.exe"] {
        let mut renamed = service_update("0.1.6");
        renamed.installer_name = name.into();
        assert!(ok(&renamed).is_err(), "{name}");
    }
    let mut unchecked = service_update("0.1.6");
    unchecked.sha256 = String::new();
    assert!(ok(&unchecked).is_err(), "nothing to check it by");
    let mut short = service_update("0.1.6");
    short.sha256 = "abc".into();
    assert!(ok(&short).is_err());
    let mut odd = service_update("0.1.6");
    odd.sha256 = "g".repeat(64);
    assert!(ok(&odd).is_err());
}

#[test]
fn the_shared_switch_reads_on_off_or_nothing() {
    assert_eq!(parse_service_auto("off"), Some(false));
    assert_eq!(parse_service_auto("on\r\n"), Some(true));
    for other in ["", "no", "0", "false", "offf"] {
        assert_eq!(parse_service_auto(other), None, "{other}");
    }
}

#[test]
fn the_task_installs_only_when_no_account_turned_it_off() {
    let auto = |trusted, someone_off, legacy| MachineAuto { trusted, someone_off, legacy };
    assert!(auto(true, false, None).task_installs());
    assert!(auto(true, false, Some(true)).task_installs());
    // Any account's "off", or one from the shared file of earlier versions.
    assert!(!auto(true, true, None).task_installs());
    assert!(!auto(true, true, Some(true)).task_installs(), "another account's \"on\" doesn't lift it");
    assert!(!auto(true, false, Some(false)).task_installs());
    // A folder anyone could remove a marker from can't say nobody turned it off.
    assert!(!auto(false, false, None).task_installs());
    assert!(!auto(false, false, Some(true)).task_installs());
    assert_eq!(auto(true, true, None).refusal(), Some("automatic updates are off on this PC"));
    assert_ne!(auto(false, false, None).refusal(), auto(true, true, None).refusal());
}

#[test]
fn files_in_the_shared_folder_are_read_only_a_little_way() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("update-channel");
    assert_eq!(read_small_file(&file), None);
    std::fs::write(&file, "nightly").unwrap();
    assert_eq!(read_small_file(&file).as_deref(), Some("nightly"));
    assert_eq!(Channel::parse(&read_small_file(&file).unwrap()), Some(Channel::Nightly));
    // A long file isn't read at all.
    std::fs::write(&file, format!("nightly{}", " ".repeat(100_000))).unwrap();
    assert_eq!(read_small_file(&file), None);
    for other in ["beta", "Nightly", "stable\0", "../stable"] {
        std::fs::write(&file, other).unwrap();
        assert_eq!(Channel::parse(&read_small_file(&file).unwrap()), None, "{other}");
    }
    assert_eq!(read_small_file(dir.path()), None, "a folder isn't read");
}

#[test]
fn only_a_file_with_the_releases_checksum_is_held_for_running() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Nectarlink-0.1.6-x64-setup.exe");
    std::fs::write(&path, "hello").unwrap();
    assert!(open_checked(&path, HELLO_SHA256).is_ok());
    assert_eq!(open_checked(&path, &"0".repeat(64)).unwrap_err(), "checksum mismatch");
    assert!(open_checked(dir.path(), HELLO_SHA256).is_err(), "a folder isn't an installer");
    assert!(open_checked(&dir.path().join("missing.exe"), HELLO_SHA256).is_err());
}

#[cfg(windows)]
#[test]
fn a_held_installer_cannot_be_changed_renamed_or_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Nectarlink-0.1.6-x64-setup.exe");
    std::fs::write(&path, "hello").unwrap();
    let held = open_checked(&path, HELLO_SHA256).unwrap();
    assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
    assert!(std::fs::rename(&path, dir.path().join("other.exe")).is_err());
    assert!(std::fs::remove_file(&path).is_err());
    // Reading, the way Windows opens a program to start it, still works.
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    drop(held);
    std::fs::write(&path, "changed").unwrap();
}

#[test]
fn the_apps_download_is_copied_into_a_new_file_only() {
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path().join("staged.exe");
    std::fs::write(&staged, "hello").unwrap();
    let copy = dir.path().join("copy.exe");
    copy_installer(&staged, &copy, 5).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), b"hello");
    // Something already there is neither used nor replaced.
    std::fs::write(&copy, "already here").unwrap();
    assert!(copy_installer(&staged, &copy, 5).is_err());
    assert_eq!(std::fs::read(&copy).unwrap(), b"already here");
    // A folder isn't copied.
    let other = dir.path().join("other.exe");
    assert!(copy_installer(dir.path(), &other, 0).is_err());
    assert!(!other.exists());
}

#[cfg(unix)]
#[test]
fn the_apps_download_is_never_read_through_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.exe");
    std::fs::write(&real, "hello").unwrap();
    let link = dir.path().join("link.exe");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let copy = dir.path().join("copy.exe");
    assert!(copy_installer(&link, &copy, 5).is_err());
    assert!(!copy.exists());
    assert!(open_checked(&link, HELLO_SHA256).is_err());
    assert_eq!(read_small_file(&link), None);
}

#[test]
fn the_installer_may_only_be_the_size_the_feed_gives() {
    const MB: u64 = 1024 * 1024;
    assert!(installer_size_fits(45 * MB, 45 * MB));
    assert!(!installer_size_fits(45 * MB + 1, 45 * MB));
    assert!(!installer_size_fits(45 * MB - 1, 45 * MB));
    // A feed without sizes: anything up to the most an installer may be.
    assert!(installer_size_fits(45 * MB, 0));
    assert!(installer_size_fits(MAX_INSTALLER, 0));
    assert!(!installer_size_fits(MAX_INSTALLER + 1, 0));
    // Never more than that, whatever the feed says.
    assert!(!installer_size_fits(MAX_INSTALLER + 1, MAX_INSTALLER + 1));
    assert_eq!(installer_limit(45 * MB), 45 * MB);
    assert_eq!(installer_limit(0), MAX_INSTALLER);
    assert_eq!(installer_limit(u64::MAX), MAX_INSTALLER);
}

#[test]
fn a_download_of_the_wrong_size_is_not_copied() {
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path().join("staged.exe");
    std::fs::write(&staged, "hello, and then some").unwrap();
    let copy = dir.path().join("copy.exe");
    assert!(copy_installer(&staged, &copy, 5).is_err());
    assert!(!copy.exists(), "nothing is left behind");
    // Sparse: large on paper, nothing written.
    let sparse = dir.path().join("sparse.exe");
    std::fs::File::create(&sparse).unwrap().set_len(MAX_INSTALLER + 1).unwrap();
    assert!(copy_installer(&sparse, &copy, 0).is_err());
    assert!(!copy.exists());
}

#[test]
fn an_answer_about_a_trial_counts_only_for_its_version() {
    for answer in [Answer::Runs, Answer::DoesntRun, Answer::Later] {
        assert_eq!(read_trial_answer(&trial_answer("0.2.0", answer), "0.2.0"), Some(answer));
    }
    for other in ["ok 0.1.9", "later 0.1.9", "ok 0.2.0 x", "ok", "", "OK 0.2.0", "yes 0.2.0"] {
        assert_eq!(read_trial_answer(other, "0.2.0"), None, "{other}");
    }
}

#[test]
fn what_is_asked_of_the_task_is_read_back_and_nothing_else_is() {
    use crate::previous::Why;
    for ask in [
        Ask::RanWell("0.1.10-nightly.3".into()),
        Ask::GoBack("0.1.9".into(), Why::Asked),
        Ask::GoBack("0.1.9".into(), Why::ItFailed),
        Ask::Tidy,
    ] {
        assert_eq!(Ask::parse(&format!("{ask}\r\n")), Some(ask));
    }
    for other in ["", "back", "back ", "back latest", "install 0.1.9", "back 0.1.9 now", r"back ..\..\x"] {
        assert_eq!(Ask::parse(other), None, "{other}");
    }
}

/// A folder as the app leaves it: 0.1.8's installer (`hello`), and the feed naming it, signed at
/// `signed_at` with `key`.
fn left_folder(key: &nectarlink_feed_signature::SigningKey, signed_at: u64) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let name = "Nectarlink-0.1.8-x64-setup.exe";
    std::fs::write(dir.path().join(name), "hello").unwrap();
    let feed = format!(
        r#"{{"schema":1,"channel":"stable","version":"0.1.8","notes":"","files":[{{"name":"{name}","url":"{RELEASE_DOWNLOADS}v0.1.8/{name}","sha256":"{HELLO_SHA256}","size":5}}],"oldest_ok":"0.1.7","seq":{signed_at},"signed_at":{signed_at}}}"#
    );
    leave_feed(dir.path(), key.seal(&feed).unwrap().as_bytes()).unwrap();
    dir
}

#[test]
fn an_update_without_a_network_is_only_the_installer_beside_its_signed_feed() {
    use nectarlink_feed_signature::{PublicKeys, SigningKey};
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (key, _) = SigningKey::generate("test").unwrap();
    let (ed25519, ml_dsa_65) = key.public_keys();
    let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
    let left = |dir: &Path, current: &str| left_update(dir, Channel::Stable, current, SETUP, &keys);

    let dir = left_folder(&key, now);
    let installer = dir.path().join("Nectarlink-0.1.8-x64-setup.exe");
    let (update, oldest_ok) = left(dir.path(), "0.1.7").unwrap();
    assert_eq!(oldest_ok.as_deref(), Some("0.1.7"), "it counts here too");
    assert_eq!((update.version.as_str(), update.sha256.as_str()), ("0.1.8", HELLO_SHA256));
    assert_eq!(service_accepts_for(&update, Channel::Stable, "0.1.7", SETUP), Ok(()));
    // Not newer than what's installed.
    for current in ["0.1.8", "0.1.9"] {
        assert!(left(dir.path(), current).is_err(), "{current}");
    }
    // None for this kind of install.
    assert!(left_update(dir.path(), Channel::Stable, "0.1.7", &["-arm64-setup.exe"], &keys).is_err());
    // Another file by that name, of the same size or not, or none.
    for other in ["jello", "hello, and more"] {
        std::fs::write(&installer, other).unwrap();
        assert!(left(dir.path(), "0.1.7").is_err(), "{other}");
    }
    std::fs::remove_file(&installer).unwrap();
    assert!(left(dir.path(), "0.1.7").is_err());
    // The right file under another name doesn't count.
    std::fs::write(dir.path().join("Nectarlink-0.1.9-x64-setup.exe"), "hello").unwrap();
    assert!(left(dir.path(), "0.1.7").is_err());

    // Signed too long ago, or with a key that isn't ours.
    let old = left_folder(&key, now - 181 * 24 * 3600);
    assert!(left(old.path(), "0.1.7").is_err());
    let (other, _) = SigningKey::generate("test").unwrap();
    assert!(left(left_folder(&other, now).path(), "0.1.7").is_err());

    // No feed, or a file far too large to be one.
    let dir = left_folder(&key, now);
    let feed = dir.path().join(LEFT_FEED);
    std::fs::write(&feed, vec![b' '; nectarlink_feed_signature::MAX_ENVELOPE + 1]).unwrap();
    assert!(left(dir.path(), "0.1.7").is_err());
    std::fs::remove_file(&feed).unwrap();
    assert!(left(dir.path(), "0.1.7").is_err());
}

#[test]
fn whats_left_beside_the_download_counts_only_when_neither_place_answers() {
    let newer = || Ok(service_update("0.1.8"));
    fn unasked() -> Result<Update, String> {
        panic!("looked at what's left")
    }
    fn no_need() -> Result<Option<Update>, String> {
        panic!("asked again")
    }
    let found = |version: &str| Ok(Some(service_update(version)));
    // An answer stands, whatever it was.
    assert_eq!(or_left(Ok(None), true, unasked, no_need), Ok(None));
    assert_eq!(or_left(found("0.1.9"), true, unasked, no_need), found("0.1.9"));
    // An error is one too, and a second look has the usual time.
    let error = || Err("HTTP 503".to_owned());
    assert_eq!(or_left(error(), true, unasked, error), Err("HTTP 503".into()));
    assert_eq!(or_left(error(), true, unasked, || Ok(None)), Ok(None));
    // None at all: nobody waits for more.
    let no_route = || Err("no route".to_owned());
    assert_eq!(or_left(no_route(), false, newer, no_need), found("0.1.8"));
    // Nothing was left: a slow line still gets there.
    let nothing = || Err("no feed".to_owned());
    assert_eq!(or_left(no_route(), false, nothing, || Ok(Some(service_update("0.1.9")))), found("0.1.9"));
    let failed = or_left(no_route(), false, nothing, no_route).unwrap_err();
    assert!(failed.starts_with("no route") && failed.contains("no feed"), "{failed}");
}

#[test]
fn the_feed_left_beside_a_download_is_the_newest_one() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read_left_feed(dir.path()).is_err());
    // One a write that was cut off left there doesn't matter.
    std::fs::write(dir.path().join(format!("{LEFT_FEED}.part")), "ha").unwrap();
    for signed in ["one", "two"] {
        leave_feed(dir.path(), signed.as_bytes()).unwrap();
        assert_eq!(read_left_feed(dir.path()).unwrap(), signed.as_bytes());
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
