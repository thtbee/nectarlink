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

#[cfg(not(windows))]
#[test]
fn the_relauncher_refuses_paths_and_versions_that_could_break_its_quotes() {
    let odd = Path::new(r"C:\Program Files\it's\nectarlink-desktop.exe");
    assert!(spawn_relauncher(odd, "0.2.0", false).is_err());
    let fine = Path::new(r"C:\Program Files\Nectarlink\nectarlink-desktop.exe");
    assert!(spawn_relauncher(fine, "0.2.0'; Remove-Item x; '", false).is_err());
    assert!(relaunch_version_allowed("0.1.7-nightly.1+canary.abc1234"), "a Canary's build metadata");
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
        assert_eq!(pick(&feed9(), LinuxInstallKind::Rpm).unwrap().installer_name, rpm_name);
        assert_eq!(pick(&feed9(), LinuxInstallKind::Tarball).unwrap().installer_name, tarball_name);
        assert!(PRIVILEGED_RPM_INSTALL_SCRIPT.contains("sha256sum -c --status -"));
        assert!(PRIVILEGED_RPM_INSTALL_SCRIPT.contains("dnf install -y --nogpgcheck -- \"$1\""));
        // Only our unsigned file skips the signature check, not the repositories' packages.
        for script in [PRIVILEGED_RPM_INSTALL_SCRIPT, RPM_INSTALL_COMMAND] {
            assert!(script.contains("zypper --non-interactive install --allow-unsigned-rpm -- \"$1\""));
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
        .args(["-c", UNIX_RELAUNCHER, "sh", &old.id().to_string(), "echo", "opened"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Reaped, or it would still count as running.
    old.wait().unwrap();
    let output = relauncher.wait_with_output().unwrap();
    assert_eq!(output.stdout, b"opened\n");
    assert!(started.elapsed() >= Duration::from_secs(2));
}
