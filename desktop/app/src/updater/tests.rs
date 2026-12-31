// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#[test]
fn a_release_line_is_major_and_minor() {
    assert_eq!(super::release_line("0.1.6-nightly.14"), Some((0, 1)));
    assert_eq!(super::release_line("0.2.0"), Some((0, 2)));
    assert_eq!(super::release_line("1.0.0-nightly.3+canary.abc"), Some((1, 0)));
    assert_eq!(super::release_line("junk"), None);
    assert!(!super::new_release_line("0.1.6-nightly.13", "0.1.6-nightly.14"));
    assert!(!super::new_release_line("0.1.5", "0.1.6"));
    assert!(super::new_release_line("0.1.9", "0.2.0-nightly.1"));
}

#[test]
fn notes_only_open_on_the_projects_page() {
    let ok = "https://github.com/thtbee/nectarlink/releases/tag/v0.1.6";
    assert_eq!(notes_url(ok), ok);
    for bad in [
        "https://evil.example/thtbee/nectarlink",
        "https://github.com/thtbee/nectarlink.evil.example/x",
        "http://github.com/thtbee/nectarlink/releases",
        "https://github.com/thtbee/nectarlink/releases\" onclick",
        "file:///C:/Windows/System32/calc.exe",
    ] {
        assert_eq!(notes_url(bad), "https://github.com/thtbee/nectarlink/releases", "{bad}");
    }
}

use super::*;

#[cfg(target_os = "linux")]
#[test]
fn a_replaced_binary_is_started_again_from_its_own_path() {
    use std::path::PathBuf;
    assert_eq!(
        strip_deleted(PathBuf::from("/usr/bin/nectarlink-desktop (deleted)")),
        PathBuf::from("/usr/bin/nectarlink-desktop")
    );
    assert_eq!(
        strip_deleted(PathBuf::from("/usr/bin/nectarlink-desktop")),
        PathBuf::from("/usr/bin/nectarlink-desktop")
    );
}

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
    }
}

/// Really starts it, because the way it's started decides if the script runs.
#[cfg(windows)]
#[test]
fn the_relauncher_really_runs_its_script() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("ran");
    let script = format!("Set-Content -LiteralPath '{}' -Value ran", marker.display());
    let mut child = hidden_powershell(&script).spawn().unwrap();
    child.wait().unwrap();
    assert!(marker.exists(), "PowerShell exited without running the script");
}

/// The app only quits for an update once something runs that opens it again.
#[cfg(windows)]
#[test]
fn the_relauncher_counts_only_once_its_script_runs() {
    let limit = Duration::from_secs(60);
    let runs = "'ready'\nStart-Sleep -Seconds 30";
    says_ready(&mut hidden_powershell(runs), limit).unwrap().end();
    assert!(says_ready(&mut hidden_powershell("exit 1"), limit).is_err(), "it ended without a word");
    let started = Instant::now();
    assert!(
        says_ready(&mut hidden_powershell("Start-Sleep -Seconds 60"), Duration::from_millis(200)).is_err()
    );
    assert!(started.elapsed() < Duration::from_secs(30), "it isn't waited for");
    // The script itself says it first of all.
    let script = relauncher_script("app.exe", "0.2.0", "", (4, "app"), 5);
    let (ready, waits) = (script.find("'ready'").unwrap(), script.find("while (").unwrap());
    assert!(ready < waits);
}

#[test]
fn the_relauncher_waits_for_another_version_then_opens_the_app() {
    let script = relauncher_script(
        r"C:\Program Files\Nectarlink\nectarlink-desktop.exe",
        "0.2.0",
        "--minimized --updated",
        (4, "nectarlink-desktop"),
        5,
    );
    // Any other version counts: the task installs the latest, not the one asked for.
    assert!(script.contains("$installed -and $installed -ne '0.2.0'"));
    // Setup's last word counts whatever else still runs, such as its window.
    assert!(script.contains("$last -match '^setup (finished|stopped)'"));
    assert!(script.contains("Nectarlink-*-setup"));
    assert!(script.contains(
        r"Start-Process -FilePath 'C:\Program Files\Nectarlink\nectarlink-desktop.exe' -ArgumentList '--minimized --updated'"
    ));
    let app = (4, "nectarlink-desktop");
    let shown = relauncher_script(r"C:\Program Files\Nectarlink\nectarlink-desktop.exe", "0.2.0", "", app, 5);
    assert!(!shown.contains("-ArgumentList"));
}

/// Any sooner, the new one would find the old one still there and leave it to that.
#[cfg(windows)]
#[test]
fn the_relauncher_opens_the_app_once_the_old_copy_has_quit_from_any_folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Bob\u{2019}s 'new' apps & co");
    std::fs::create_dir(&folder).unwrap();
    let app = folder.join("app.cmd");
    std::fs::write(&app, "@echo off\r\necho %*> \"%~dp0opened.txt\"\r\n").unwrap();
    let mut old = std::process::Command::new("ping")
        .args(["-n", "120", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::fs::write(folder.join("update.log"), "[1] installing 0.3.0\nsetup finished\r\n").unwrap();
    let opened = folder.join("opened.txt");
    let start = |name: &str| {
        let arguments = "--minimized --updated";
        let script = relauncher_script(app.to_str().unwrap(), "0.2.0", arguments, (old.id(), name), 5);
        says_ready(&mut hidden_powershell(&script), Duration::from_secs(60)).unwrap()
    };
    let opens = |mut relauncher: Relauncher| {
        relauncher.0.wait().unwrap();
        let started = Instant::now();
        let said = || std::fs::read_to_string(&opened).unwrap_or_default();
        while said().trim().is_empty() && started.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(said().trim(), "--minimized --updated");
    };
    // The old copy is gone, and Windows gave its number to another program.
    opens(start("nectarlink-desktop"));
    std::fs::remove_file(&opened).unwrap();
    let relauncher = start("PING");
    std::thread::sleep(Duration::from_secs(3));
    assert!(!opened.exists(), "the old copy still runs");
    old.kill().unwrap();
    old.wait().unwrap();
    opens(relauncher);
}

#[cfg(windows)]
#[test]
fn quitting_while_an_update_waits_keeps_the_app_closed() {
    let wait = || {
        let runs = &mut hidden_powershell("'ready'\nStart-Sleep -Seconds 60");
        keep_waiting(says_ready(runs, Duration::from_secs(60)).unwrap());
    };
    let waits = || RELAUNCHER.lock().unwrap().is_some();
    wait();
    // For the update.
    FOR_UPDATE.store(true, Ordering::Release);
    quitting();
    assert!(waits() && !FOR_GOOD.load(Ordering::Acquire));
    // The user's own Quit. Setup may still ask this copy to make way after that.
    FOR_UPDATE.store(false, Ordering::Release);
    quitting();
    assert!(!waits() && FOR_GOOD.swap(false, Ordering::AcqRel));
}

#[test]
fn a_click_joins_the_automatic_update_thats_under_way() {
    static TURN: Mutex<()> = Mutex::new(());
    static JOINED: AtomicBool = AtomicBool::new(false);
    let automatic = turn_of(&TURN, &JOINED, false, || panic!("nothing is under way")).unwrap();
    let (says, said) = std::sync::mpsc::channel();
    let click = std::thread::spawn(move || {
        drop(turn_of(&TURN, &JOINED, true, || says.send(()).unwrap()));
    });
    said.recv_timeout(Duration::from_secs(10)).expect("it shows that one is under way");
    let started = Instant::now();
    while !JOINED.load(Ordering::Acquire) && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(JOINED.load(Ordering::Acquire) && !click.is_finished());
    // Another automatic one leaves it to them.
    assert!(turn_of(&TURN, &JOINED, false, || panic!("nobody waits for this")).is_none());
    drop(automatic);
    click.join().unwrap();
    assert!(!JOINED.load(Ordering::Acquire));
}

#[test]
fn the_app_quits_for_the_task_only_once_that_installs() {
    let before = "[1] installing 0.2.0\nsetup finished\r\n";
    let said = |more: &str| task_said(before, &format!("{before}{more}"));
    assert_eq!(said(""), None);
    assert_eq!(said("\n"), None);
    assert_eq!(said("[2] looking for the update\n"), None);
    assert_eq!(said("[2] looking for the update\n[3] installing 0.3.0\n"), Some(Ok(())));
    // Setup of another account's update, or by hand.
    assert_eq!(said("setup stopped: some files were in use\r\n"), Some(Ok(())));
    for no in ["[2] up to date\n", "[2] couldn't check: timed out\n", "[2] 0.3.0 not installed: disk full\n"]
    {
        assert!(matches!(said(no), Some(Err(_))), "{no}");
    }
    let waits = said("[2] looking for the update\n[3] 0.3.0 waits: somebody uses the PC again\n");
    assert!(waits.unwrap().unwrap_err().ends_with(WAITS));
    assert_eq!(task_said("", "[2] installing 0.3.0\n"), Some(Ok(())), "the first update there");
}

#[test]
fn the_reason_an_update_stopped_is_setups_last_word() {
    let log = "[1] installing 0.2.0\nsetup stopped: not enough free space\r\n";
    assert_eq!(why_stopped(log), Some(Stopped::NoSpace));
    assert_eq!(why_stopped("setup stopped: some files were in use\r\n\n"), Some(Stopped::InUse));
    assert_eq!(why_stopped("setup stopped: some files were in use\n[2] installing 0.2.0\n"), None);
    assert_eq!(why_stopped("setup stopped: couldn't unpack the files\n"), None);
    assert_eq!(why_stopped(""), None);
}

#[test]
fn notices_a_newer_version_once() {
    let dir = tempfile::tempdir().unwrap();
    let current = env!("CARGO_PKG_VERSION");
    // A first run, then the same version again: no update.
    assert_eq!(note_running_version(dir.path()), None);
    assert_eq!(note_running_version(dir.path()), None);
    // An older version ran before this one: updated, said once.
    std::fs::write(dir.path().join(LAST_VERSION_FILE), "0.0.1\n").unwrap();
    assert_eq!(note_running_version(dir.path()).as_deref(), Some("0.0.1"));
    assert_eq!(note_running_version(dir.path()), None);
    assert_eq!(std::fs::read_to_string(dir.path().join(LAST_VERSION_FILE)).unwrap(), current);
    // Going back to an older build isn't an update.
    std::fs::write(dir.path().join(LAST_VERSION_FILE), "999.0.0").unwrap();
    assert_eq!(note_running_version(dir.path()), None);
}

#[cfg(windows)]
#[test]
fn the_relauncher_refuses_paths_and_versions_that_could_break_its_script() {
    let spawn_relauncher = |exe: &Path, version: &str, shown| {
        super::spawn_relauncher(exe, version, shown, Duration::from_secs(1))
    };
    let odd = Path::new("C:\\Program Files\\two\nlines\\nectarlink-desktop.exe");
    assert!(spawn_relauncher(odd, "0.2.0", false).is_err());
    let fine = Path::new(r"C:\Program Files\Nectarlink\nectarlink-desktop.exe");
    assert!(spawn_relauncher(fine, "0.2.0'; Remove-Item x; '", false).is_err());
    assert!(relaunch_version_allowed("0.1.7-nightly.1+canary.abc1234"), "a Canary's build metadata");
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
fn matches_linux_appimage_and_deb_files() {
    let appimage = feed_update_for(&feed9(), "0.0.1", &["-x86_64.AppImage"]).unwrap();
    assert_eq!(
        (appimage.installer_name.as_str(), appimage.installer_url.as_str()),
        (
            "Nectarlink-9.0.0-x86_64.AppImage",
            "https://github.com/thtbee/nectarlink/releases/download/v9/appimage-x64"
        )
    );
    let deb = feed_update_for(&feed9(), "0.0.1", &["_amd64.deb"]).unwrap();
    assert_eq!(
        (deb.installer_name.as_str(), deb.installer_url.as_str()),
        ("nectarlink_9.0.0_amd64.deb", "https://github.com/thtbee/nectarlink/releases/download/v9/deb-amd64")
    );
    #[cfg(target_os = "linux")]
    {
        let (appimage_name, deb_name, rpm_name, tarball_name) = if cfg!(target_arch = "aarch64") {
            (
                "Nectarlink-9.0.0-aarch64.AppImage",
                "nectarlink_9.0.0_arm64.deb",
                "nectarlink-9.0.0-1.aarch64.rpm",
                "Nectarlink-9.0.0-linux-aarch64.tar.gz",
            )
        } else {
            (
                "Nectarlink-9.0.0-x86_64.AppImage",
                "nectarlink_9.0.0_amd64.deb",
                "nectarlink-9.0.0-1.x86_64.rpm",
                "Nectarlink-9.0.0-linux-x86_64.tar.gz",
            )
        };
        let pick = |found: &feed::Feed, kind| feed_update_for(found, "0.0.1", linux_suffixes(kind));
        assert_eq!(pick(&feed9(), LinuxInstallKind::AppImage).unwrap().installer_name, appimage_name);
        assert_eq!(pick(&feed9(), LinuxInstallKind::Deb).unwrap().installer_name, deb_name);
        assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("install -d -m 0700 -o 0 -g 0"));
        assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("sha256sum -c --status -"));
        assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("dpkg -i -- \"$dst\""));
        // Another package manager at work is waited for.
        assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("apt-get -o DPkg::Lock::Timeout=120 install -y"));
        assert_eq!(pick(&feed9(), LinuxInstallKind::Rpm).unwrap().installer_name, rpm_name);
        assert_eq!(pick(&feed9(), LinuxInstallKind::Tarball).unwrap().installer_name, tarball_name);
        assert!(PRIVILEGED_RPM_INSTALL_SCRIPT.contains("sha256sum -c --status -"));
        assert!(PRIVILEGED_RPM_INSTALL_SCRIPT.contains("dnf install -y --nogpgcheck -- \"$1\""));
        // Only our unsigned file skips the signature check, not the repositories' packages.
        for script in [PRIVILEGED_RPM_INSTALL_SCRIPT, RPM_INSTALL_COMMAND] {
            assert!(script.contains("zypper --non-interactive install --allow-unsigned-rpm -- \"$1\""));
            assert!(script.contains("ZYPP_LOCK_TIMEOUT=120 zypper"));
            assert!(!script.contains("--no-gpg-checks"));
        }
        // An RPM install never falls back to a tarball, a second copy in /opt.
        let mut no_rpm = feed9();
        no_rpm.files.retain(|f| !f.name.ends_with(".rpm"));
        assert!(pick(&no_rpm, LinuxInstallKind::Rpm).is_none());
        // Nor does an AppImage take a .deb: it would stay as old as it was.
        let mut no_appimage = feed9();
        no_appimage.files.retain(|f| !f.name.ends_with(".AppImage"));
        assert!(pick(&no_appimage, LinuxInstallKind::AppImage).is_none());
        // Externally managed packages (AUR/pacman, Nix, Flatpak) never pull a tarball.
        assert!(pick(&feed9(), LinuxInstallKind::ExternallyManaged).is_none());
    }
}

/// zypper says more than yes or no: a package that's in, with a repository skipped, is in.
#[cfg(target_os = "linux")]
#[test]
fn an_rpm_zypper_installed_with_a_remark_counts_as_installed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let zypper = dir.path().join("zypper");
    for (code, installed) in
        [(0, true), (102, true), (103, true), (106, true), (107, true), (104, false), (4, false), (8, false)]
    {
        std::fs::write(&zypper, format!("#!/bin/sh\nexit {code}\n")).unwrap();
        std::fs::set_permissions(&zypper, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Only this zypper can be found, no dnf.
        let status = std::process::Command::new("/bin/sh")
            .args(["-ec", RPM_INSTALL_COMMAND, "sh", "/tmp/nectarlink.rpm"])
            .env("PATH", dir.path())
            .status()
            .unwrap();
        assert_eq!(status.success(), installed, "zypper ended with {code}");
        if !installed {
            assert_eq!(status.code(), Some(code));
        }
    }
}

#[test]
fn linux_install_kind_treats_aur_and_system_packages_as_externally_managed() {
    // AUR nectarlink-bin unpacks the .deb into /usr/lib/nectarlink without dpkg.
    assert_eq!(
        classify_linux_install(
            false,
            Some("/usr/lib/nectarlink/nectarlink-desktop"),
            false,
            false,
            true,
            false
        ),
        LinuxInstallKind::ExternallyManaged
    );
    // Even without pacman, a /usr copy not owned by dpkg or rpm isn't a tarball.
    assert_eq!(
        classify_linux_install(
            false,
            Some("/usr/lib/nectarlink/nectarlink-desktop"),
            false,
            false,
            false,
            false
        ),
        LinuxInstallKind::ExternallyManaged
    );
    // A pacman-owned package placed in /opt/nectarlink still belongs to pacman.
    assert_eq!(
        classify_linux_install(false, Some("/opt/nectarlink/nectarlink-desktop"), false, false, true, false),
        LinuxInstallKind::ExternallyManaged
    );
    assert_eq!(
        classify_linux_install(
            false,
            Some("/nix/store/abc-nectarlink/bin/nectarlink-desktop"),
            false,
            false,
            false,
            false
        ),
        LinuxInstallKind::ExternallyManaged
    );
    assert_eq!(
        classify_linux_install(false, Some("/app/bin/nectarlink-desktop"), false, false, false, true),
        LinuxInstallKind::ExternallyManaged
    );
    // Official installs still pick their matching updater.
    assert_eq!(
        classify_linux_install(
            true,
            Some("/tmp/.mount_Nectar/usr/bin/nectarlink-desktop"),
            false,
            false,
            false,
            false
        ),
        LinuxInstallKind::AppImage
    );
    assert_eq!(
        classify_linux_install(
            false,
            Some("/usr/lib/nectarlink/nectarlink-desktop"),
            true,
            false,
            false,
            false
        ),
        LinuxInstallKind::Deb
    );
    assert_eq!(
        classify_linux_install(
            false,
            Some("/usr/lib/nectarlink/nectarlink-desktop"),
            false,
            true,
            false,
            false
        ),
        LinuxInstallKind::Rpm
    );
    assert_eq!(
        classify_linux_install(false, Some("/opt/nectarlink/nectarlink-desktop"), false, false, false, false),
        LinuxInstallKind::Tarball
    );
    assert_eq!(
        classify_linux_install(
            false,
            Some("/home/user/.local/share/nectarlink-app/nectarlink-desktop"),
            false,
            false,
            false,
            false
        ),
        LinuxInstallKind::Tarball
    );
}

#[test]
fn callers_at_the_same_moment_share_one_search() {
    use std::sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    };
    let found = FoundOnce::new();
    assert_eq!(found.known(), None, "nothing known before the first search");
    let searches = AtomicUsize::new(0);
    let start = Barrier::new(4);
    std::thread::scope(|scope| {
        let kinds: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    found.get_or_find(|| {
                        searches.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        LinuxInstallKind::Tarball
                    })
                })
            })
            .collect();
        for kind in kinds {
            assert_eq!(kind.join().unwrap(), LinuxInstallKind::Tarball);
        }
    });
    assert_eq!(searches.load(Ordering::SeqCst), 1);
    assert_eq!(found.known(), Some(LinuxInstallKind::Tarball));
    let again = found.get_or_find(|| LinuxInstallKind::Deb);
    assert_eq!(again, LinuxInstallKind::Tarball, "the package managers are asked once");
}

#[test]
fn linux_staging_dir_is_absolute_and_under_nectarlink_updates() {
    let dir = staging_dir();
    assert!(dir.is_absolute(), "staging_dir must be absolute: {}", dir.display());
    assert!(dir.ends_with("updates"));
}

#[test]
fn staging_clears_only_our_installers() {
    assert!(is_old_installer("Nectarlink-0.1.5-x64-setup.exe"));
    assert!(is_old_installer("Nectarlink-0.1.6-nightly.13-x64-setup.exe.part"));
    assert!(is_old_installer("nectarlink_0.1.5_amd64.deb"));
    for name in
        ["identity.key", "settings.json", "api-token.json", "notes.txt", "Nectarlink", "update-channel"]
    {
        assert!(!is_old_installer(name), "{name}");
    }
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

const SETUP: &[&str] = &["-x64-setup.exe"];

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
        "https://github.com/someone/nectarlink/releases/download/v0.1.6/Nectarlink-0.1.6-x64-setup.exe"
            .to_owned(),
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

/// SHA-256 of `hello`.
const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

#[cfg(windows)]
#[test]
fn the_service_folder_is_under_the_windows_folder_and_never_the_users_temp() {
    let parents = service_parents(Path::new(r"C:\Windows"));
    assert_eq!(parents, [PathBuf::from(r"C:\Windows\SystemTemp"), PathBuf::from(r"C:\Windows\Temp")]);
    let windows = crate::platform::admin_folder::windows_dir().unwrap();
    let user_temp = std::env::temp_dir();
    for parent in service_parents(&windows) {
        assert!(parent.starts_with(&windows), "{}", parent.display());
        assert!(!parent.starts_with(&user_temp), "{}", parent.display());
    }
}

#[cfg(windows)]
#[test]
fn download_folders_someone_else_made_are_left_alone() {
    let parent = tempfile::tempdir().unwrap();
    let theirs = parent.path().join(format!("{SERVICE_DIR_PREFIX}0011223344556677"));
    std::fs::create_dir(&theirs).unwrap();
    std::fs::write(theirs.join("keep.txt"), "mine").unwrap();
    remove_old_service_dirs(parent.path());
    assert!(theirs.join("keep.txt").is_file());
}

#[test]
fn a_download_needs_a_place_this_account_can_write() {
    let dir = tempfile::tempdir().unwrap();
    let (path, part) = (dir.path().join("setup.exe"), dir.path().join("setup.exe.part"));
    can_write(&path, &part).unwrap();
    assert!(!part.exists(), "nothing left behind by looking");
    // A download cut short earlier is carried on.
    std::fs::write(&part, "half").unwrap();
    can_write(&path, &part).unwrap();
    assert_eq!(std::fs::read(&part).unwrap(), b"half");
    // Something in the way that can't be written to or replaced.
    std::fs::remove_file(&part).unwrap();
    std::fs::create_dir(&part).unwrap();
    assert!(matches!(can_write(&path, &part), Err(StageError::Folder(_))));
    std::fs::remove_dir(&part).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(matches!(can_write(&path, &part), Err(StageError::Folder(_))));
}

#[test]
fn download_folder_names_are_new_each_time() {
    let a = new_service_dir_name().unwrap();
    let b = new_service_dir_name().unwrap();
    assert!(a.starts_with(SERVICE_DIR_PREFIX) && a.len() == SERVICE_DIR_PREFIX.len() + 16, "{a}");
    assert_ne!(a, b);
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

#[cfg(unix)]
#[test]
fn temp_staging_parent_requires_private_owned_directory() {
    use std::os::unix::fs::PermissionsExt;
    let euid = current_euid();

    let fresh = tempfile::tempdir().unwrap();
    let created = ensure_private_temp_parent(fresh.path(), euid).unwrap();
    assert!(is_private_dir(&created, euid));

    // Group/world-accessible parent is rejected.
    let loose = tempfile::tempdir().unwrap();
    let loose_parent = loose.path().join(format!("nectarlink-{euid}"));
    std::fs::create_dir(&loose_parent).unwrap();
    std::fs::set_permissions(&loose_parent, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(ensure_private_temp_parent(loose.path(), euid).is_err());

    // Symlink parent is rejected even when pointing at a 0700 directory.
    let linked = tempfile::tempdir().unwrap();
    let target = linked.path().join("real");
    std::fs::create_dir(&target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = linked.path().join(format!("nectarlink-{euid}"));
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(ensure_private_temp_parent(linked.path(), euid).is_err());

    // Regular file in place of the directory is rejected.
    let file_base = tempfile::tempdir().unwrap();
    std::fs::write(file_base.path().join(format!("nectarlink-{euid}")), "x").unwrap();
    assert!(ensure_private_temp_parent(file_base.path(), euid).is_err());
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
fn check_schedule_is_hourly_on_nightly_and_twelve_hours_on_stable() {
    assert_eq!(check_every_for(Channel::Nightly, false), Duration::from_secs(3600));
    assert_eq!(check_every_for(Channel::Stable, false), Duration::from_secs(12 * 3600));
    // Battery doubles the interval on either channel.
    assert_eq!(check_every_for(Channel::Nightly, true), Duration::from_secs(2 * 3600));
    assert_eq!(check_every_for(Channel::Stable, true), Duration::from_secs(24 * 3600));
    // Canary builds carry `+canary.<commit>` metadata on a nightly version and follow Nightly.
    assert_eq!(version::channel_of("0.1.7-nightly.3+canary.abc"), Channel::Nightly);
}

#[test]
fn turning_checks_on_looks_soon() {
    let asked = || std::mem::take(&mut *SOON.0.lock().unwrap());
    set_auto(false);
    asked();
    set_auto(true);
    assert!(asked());
    // As at every start and change of another setting.
    set_auto(true);
    assert!(!asked());
}

#[test]
fn a_channel_switch_retires_in_flight_checks_and_downloads() {
    let nightly = service_update("0.1.7-nightly.8");
    let stable = service_update("0.1.7");
    assert!(!eligible(1, 2, Channel::Stable, &stable));
    assert!(!eligible(1, 3, Channel::Nightly, &nightly));
    let (fallback, _) = refresh_before_install(nightly, || Err("offline".into())).unwrap();
    assert!(!eligible(1, 1, Channel::Stable, &fallback));
    assert!(eligible(1, 1, Channel::Nightly, &fallback));
    assert!(eligible(1, 1, Channel::Nightly, &stable));
}

#[test]
fn install_recheck_takes_newer_build_and_falls_back_on_error() {
    let old = service_update("0.1.7-nightly.8");
    let newer = service_update("0.1.7-nightly.9");
    let (picked, refreshed) = refresh_before_install(old.clone(), || Ok(Some(newer.clone()))).unwrap();
    assert_eq!(picked, newer);
    assert!(refreshed);

    let (kept, refreshed) = refresh_before_install(old.clone(), || Err("offline".into())).unwrap();
    assert_eq!(kept, old);
    assert!(!refreshed);
}

#[test]
fn a_withdrawn_release_is_not_installed() {
    assert_eq!(refresh_before_install(service_update("0.1.8"), || Ok(None)), None);
}

#[test]
fn update_asks_for_an_administrator_after_the_task_failed() {
    assert!(hand_to_task(false, || true));
    assert!(!hand_to_task(false, || false));
    assert!(!hand_to_task(true, || panic!("the task isn't asked about again")));
}

#[test]
fn a_used_installer_is_cleared_and_other_files_stay() {
    let dir = tempfile::tempdir().unwrap();
    let ours = dir.path().join("Nectarlink-0.1.6-x64-setup.exe");
    let kept = dir.path().join("Nectarlink-0.1.7-x64-setup.exe");
    let theirs = dir.path().join("notes.txt");
    for path in [&ours, &kept, &theirs] {
        std::fs::write(path, "x").unwrap();
    }
    clear_installers(dir.path(), &[&kept]);
    assert!(!ours.exists() && kept.exists() && theirs.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn the_relauncher_waits_for_the_old_copy_to_end() {
    let mut old = std::process::Command::new("sleep").arg("2").spawn().unwrap();
    let started = Instant::now();
    let relauncher = std::process::Command::new("sh")
        .args(["-c", UNIX_RELAUNCHER, "sh", &old.id().to_string(), "30", "echo", "opened"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Reaped, or it would still count as running.
    old.wait().unwrap();
    let output = relauncher.wait_with_output().unwrap();
    assert_eq!(output.stdout, b"opened\n");
    assert!(started.elapsed() >= Duration::from_secs(2));
}

#[cfg(target_os = "linux")]
#[test]
fn the_relauncher_doesnt_wait_for_a_copy_that_hangs() {
    let mut old = std::process::Command::new("sleep").arg("30").spawn().unwrap();
    let started = Instant::now();
    let output = std::process::Command::new("sh")
        .args(["-c", UNIX_RELAUNCHER, "sh", &old.id().to_string(), "1", "echo", "opened"])
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"opened\n");
    assert!(started.elapsed() < Duration::from_secs(20));
    let _ = old.kill();
    let _ = old.wait();

    // Quitting may first take as long as a recording needs to be saved.
    let relauncher = unix_relauncher(Path::new("/opt/nectarlink"), 1, true);
    let most: u64 = relauncher.get_args().nth(4).unwrap().to_str().unwrap().parse().unwrap();
    let quitting = crate::mirror::SAVE_WAIT + crate::quit_watchdog::DEADLINE;
    assert!(Duration::from_secs(most) > quitting, "{most} s");
}

#[cfg(target_os = "linux")]
#[test]
fn an_appimage_is_replaced_whole_or_not_at_all() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (staged, appimage) = (dir.path().join("staged"), dir.path().join("Nectarlink.AppImage"));
    std::fs::write(&appimage, "old").unwrap();
    assert!(replace_appimage(&staged, &appimage).is_err(), "nothing to take");
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old");
    std::fs::write(&staged, "new").unwrap();
    replace_appimage(&staged, &appimage).unwrap();
    assert_eq!(std::fs::read(&appimage).unwrap(), b"new");
    assert_eq!(std::fs::metadata(&appimage).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "nothing left beside it");

    // Only what another try can't change is the user's to install.
    let denied = |code| not_ours_to_change(&std::io::Error::from_raw_os_error(code));
    assert!(denied(libc::EACCES) && denied(libc::EPERM) && denied(libc::EROFS));
    assert!(!denied(libc::ENOSPC) && !denied(libc::EIO));
}

#[cfg(target_os = "linux")]
#[test]
fn the_new_version_opens_from_any_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Bee's \"apps\" $HOME\nü");
    std::fs::create_dir(&folder).unwrap();
    let exe = folder.join("Nectarlink-9.0.0-x86_64.AppImage");
    std::fs::write(&exe, "#!/bin/sh\necho \"opened $*\"\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A process that has ended, and been reaped.
    let mut old = std::process::Command::new("true").spawn().unwrap();
    old.wait().unwrap();
    let output = unix_relauncher(&exe, old.id(), false).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), format!("opened --minimized {UPDATED_ARG}\n"));
}

#[test]
fn the_files_of_nightly_10s_updater_go_and_the_data_stays() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("trial")).unwrap();
    for name in ["ran-well", "update-watch.json", "trial/nectarlink.db", "nectarlink.db", "identity.key"] {
        std::fs::write(dir.path().join(name), "x").unwrap();
    }
    // As that version wrote it, with a field this one doesn't have.
    let attempt = r#"{"version":"0.1.8","count":1,"at":5,"told":false,"counted":1}"#;
    std::fs::write(dir.path().join("update-attempt.json"), attempt).unwrap();
    assert_eq!(attempt::read(dir.path()).map(|attempt| attempt.count), Some(1));
    drop_old_updaters_files(dir.path());
    let mut left: Vec<_> =
        std::fs::read_dir(dir.path()).unwrap().map(|file| file.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["identity.key", "nectarlink.db", "update-attempt.json"]);
}

#[test]
fn an_update_installs_by_itself_only_while_nobody_is_there() {
    use std::cell::Cell;
    // Whether it's quiet before the download and after it, and what's done then.
    for (before, after, downloads, installs) in
        [(true, true, true, true), (true, false, true, false), (false, true, false, false)]
    {
        let (quiet, downloaded, installed) = (Cell::new(before), Cell::new(false), Cell::new(false));
        at_a_quiet_moment(
            || quiet.get(),
            || {
                downloaded.set(true);
                quiet.set(after);
                true
            },
            || installed.set(true),
        );
        assert_eq!((downloaded.get(), installed.get()), (downloads, installs), "{before}, {after}");
    }
    // Nothing to install, or it couldn't be downloaded.
    at_a_quiet_moment(|| true, || false, || panic!("installed without a download"));
}

#[test]
fn a_check_is_due_by_the_clock_and_sooner_when_it_failed_or_was_asked_for() {
    let (every, minute) = (STABLE_EVERY, 60);
    let mut checks = Checks::default();
    assert!(checks.due(1_000_000, every), "none yet");
    checks.done(1_000_000, true);
    assert!(!checks.due(1_000_000 + 12 * 60 * minute - 1, every));
    // Asleep in between or not.
    assert!(checks.due(1_000_000 + 12 * 60 * minute, every));
    // The clock was wrong when it was checked.
    assert!(checks.due(1_000_000 - 13 * 60 * minute, every));
    // The window was opened, or a phone heard of one: soon, but not all the time.
    checks.asked = true;
    assert!(!checks.due(1_000_000 + 4 * minute, every) && checks.due(1_000_000 + 5 * minute, every));
    // No network yet after a sign-in: not only half a day later.
    let mut now = 2_000_000;
    for wait in [5, 15, 30, 60, 60, 60] {
        checks.done(now, false);
        assert!(!checks.asked);
        assert!(!checks.due(now + wait * minute - 1, every), "{wait}");
        now += wait * minute;
        assert!(checks.due(now, every), "{wait}");
    }
    checks.done(now, true);
    assert!(!checks.due(now + 60 * minute, every), "it answered");
}

#[test]
fn opening_the_window_often_doesnt_hold_up_the_daily_count() {
    let mut checks = Checks::default();
    let mut turns = 0;
    for hour in 0..=24 {
        let now = 1_000_000 + hour * 3600;
        checks.asked = true;
        checks.done(now, true);
        turns += u32::from(checks.follow_up(now, STABLE_EVERY));
    }
    assert_eq!(turns, 3, "at the start, and every 12 hours");
}

#[test]
fn a_download_ahead_that_failed_waits_and_a_newer_one_doesnt() {
    let mut ahead = Ahead::default();
    let network = || StageError::Network("timed out".into());
    assert!(ahead.due("a", 1_000));
    let mut now = 1_000;
    for minutes in [5, 15, 30, 60, 60] {
        ahead.failed("a", now, &network(), false);
        assert!(!ahead.due("a", now + minutes * 60 - 1), "{minutes}");
        now += minutes * 60;
        assert!(ahead.due("a", now), "{minutes}");
    }
    assert!(ahead.due("b", now - 1), "another file");
    ahead.failed("b", now, &network(), true);
    assert!(!ahead.due("b", now + 10 * 60 - 1) && ahead.due("b", now + 10 * 60), "longer on battery");
    // It would load all of it again.
    ahead.failed("b", now, &StageError::Damaged, false);
    assert!(!ahead.due("b", now + 6 * 3600 - 1) && ahead.due("b", now + 6 * 3600));
}

#[test]
fn an_update_the_task_loads_waits_for_a_network_that_isnt_metered() {
    let update = service_update("99.0.0");
    let mut ahead = Ahead::default();
    assert!(!ahead.ready(&update, || true), "not downloaded yet");
    ahead.failed(&update.sha256, 1_000_000, &StageError::Folder("in use".into()), false);
    assert!(ahead.ready(&update, || true));
    assert!(!ahead.ready(&update, || false));
    ahead.failed(&update.sha256, 1_000_000, &StageError::Network("no route".into()), false);
    assert!(!ahead.ready(&update, || true), "the folder works again");
}

#[test]
fn a_check_that_panics_doesnt_end_checking() {
    let running = AtomicBool::new(false);
    let checking = Checking::start(&running).unwrap();
    assert!(Checking::start(&running).is_none(), "one at a time");
    drop(checking);
    let failed = std::panic::catch_unwind(|| {
        let _checking = Checking::start(&running).unwrap();
        panic!("a check failed");
    });
    assert!(failed.is_err());
    assert!(Checking::start(&running).is_some());
}

#[test]
fn a_pc_without_the_task_is_asked_about_it_once_an_hour() {
    let mut task = TaskThere::default();
    let asked = std::cell::Cell::new(0);
    let answers = |there: bool| {
        asked.set(asked.get() + 1);
        there
    };
    // A night with a quiet moment every minute.
    let night = 8 * 60;
    for minute in 0..night {
        let download = || task.ask(1_000_000 + minute * 60, || answers(false));
        at_a_quiet_moment(|| true, download, || panic!("installed without the task"));
    }
    assert_eq!(asked.get(), 8);
    // It's there after all, and from then on it's asked right when it's needed.
    let later = 1_000_000 + night * 60;
    assert!(task.ask(later, || answers(true)));
    assert!(task.ask(later + 60, || answers(true)));
    assert_eq!(asked.get(), 10);
    // The clock was set back a day: no longer wait for that.
    assert!(!task.ask(later + 120, || answers(false)));
    assert!(task.ask(later - 24 * 3600, || answers(true)));
}

#[test]
fn a_locked_pc_is_quiet_soon_and_an_update_that_waited_a_day_takes_a_short_pause() {
    let minutes = |n: u64| Duration::from_secs(n * 60);
    let (hour, day) = (minutes(60), minutes(24 * 60));
    assert_eq!(quiet_for(false, None, false), minutes(5));
    assert_eq!(quiet_for(false, Some(hour), false), minutes(5));
    assert_eq!(quiet_for(false, Some(day), false), minutes(2));
    assert_eq!(quiet_for(false, Some(day), true), minutes(5), "somebody may be reading in the window");
    assert_eq!(quiet_for(true, None, true), minutes(1));
}

#[test]
fn an_update_waits_for_a_copy_but_not_for_days() {
    let days = |n: u64| Some(Duration::from_secs(n * 24 * 3600));
    assert!(!holds_back(false, days(0)));
    assert!(holds_back(true, None));
    assert!(holds_back(true, days(2)));
    assert!(!holds_back(true, days(3)));
}

#[test]
fn a_click_waits_for_the_download_thats_under_way() {
    static TURN: Mutex<()> = Mutex::new(());
    let ahead = TURN.lock().unwrap();
    let (looked, looks) = std::sync::mpsc::channel();
    let click = std::thread::spawn(move || {
        let _turn = wait_for_turn(&TURN, Duration::from_millis(1), |_, _| _ = looked.send(()));
    });
    looks.recv_timeout(Duration::from_secs(10)).expect("it shows how far that is");
    assert!(!click.is_finished());
    drop(ahead);
    click.join().unwrap();
}

#[test]
fn leftovers_go_and_what_was_just_downloaded_stays() {
    let dir = tempfile::tempdir().unwrap();
    let hour = Duration::from_secs(3600);
    for (name, age) in [
        ("Nectarlink-0.1.8-x64-setup.exe", 2 * hour),
        ("Nectarlink-0.1.8-x64-setup.exe.part", 2 * hour),
        ("Nectarlink-0.1.9-x64-setup.exe.part", Duration::ZERO),
        ("update.sig.json", 2 * hour),
        ("update.sig.json.part", 2 * hour),
        ("keep.1234", 2 * hour),
        ("someone's.exe", 2 * hour),
    ] {
        let file = std::fs::File::create(dir.path().join(name)).unwrap();
        file.set_modified(std::time::SystemTime::now() - age).unwrap();
    }
    clear_unused(dir.path(), hour);
    let mut left: Vec<_> =
        std::fs::read_dir(dir.path()).unwrap().map(|file| file.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["Nectarlink-0.1.9-x64-setup.exe.part", "keep.1234", "someone's.exe"]);
}

#[cfg(windows)]
#[test]
fn two_accounts_dont_write_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let held = hold_folder(dir.path()).unwrap();
    assert!(matches!(hold_folder(dir.path()), Err(StageError::Folder(_))));
    drop(held);
    assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none(), "nothing stays of it");
    hold_folder(dir.path()).unwrap();
}

/// A folder as the app leaves it: 0.1.8's installer (`hello`), and the feed naming it, signed at
/// `signed_at` with `key`.
fn left_folder(key: &nectarlink_feed_signature::SigningKey, signed_at: u64) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let name = "Nectarlink-0.1.8-x64-setup.exe";
    std::fs::write(dir.path().join(name), "hello").unwrap();
    let feed = format!(
        r#"{{"schema":1,"channel":"stable","version":"0.1.8","notes":"","files":[{{"name":"{name}","url":"{RELEASE_DOWNLOADS}v0.1.8/{name}","sha256":"{HELLO_SHA256}","size":5}}],"seq":{signed_at},"signed_at":{signed_at}}}"#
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
    let update = left(dir.path(), "0.1.7").unwrap();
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
    // It goes with the installers.
    clear_installers(dir.path(), &[]);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
