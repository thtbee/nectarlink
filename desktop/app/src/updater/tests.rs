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

use nectarlink_update::{feed::RELEASE_DOWNLOADS, offer::feed_update_for};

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
        oldest_ok: None,
    }
}

#[cfg(windows)]
#[test]
fn quitting_while_an_update_waits_keeps_the_app_closed() {
    let wait = || {
        let mut program = std::process::Command::new("ping");
        program.args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null());
        keep_waiting(Opener(program.spawn().unwrap()));
    };
    let waits = || OPENER.lock().unwrap().is_some();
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

/// The updater ends a copy that doesn't make way for other files in time.
#[cfg(windows)]
#[test]
fn a_recording_is_saved_before_the_updater_ends_the_app() {
    let quitting = crate::mirror::SAVE_WAIT + crate::quit_watchdog::DEADLINE;
    assert!(nectarlink_update::win::process::QUITS_WITHIN > quitting);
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

#[test]
fn the_feed_left_beside_a_download_goes_with_the_installers() {
    let dir = tempfile::tempdir().unwrap();
    leave_feed(dir.path(), b"signed").unwrap();
    std::fs::write(dir.path().join(format!("{LEFT_FEED}.part")), "ha").unwrap();
    clear_installers(dir.path(), &[]);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
