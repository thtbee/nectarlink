// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn the_daemon_takes_the_commands_it_can_run() {
    let parse = |args: &[&str]| Cli::try_parse_from([&["nectarlink"][..], args].concat()).unwrap().command;
    for args in [
        &["status"][..],
        &["stop"],
        &["id"],
        &["devices"],
        &["ring", "pixel"],
        &["send", "pixel", "a.txt"],
        &["clip", "pixel", "hello"],
        &["toggle", "pixel", "files", "off"],
        &["unpair", "pixel"],
        &["pair"],
    ] {
        assert!(forwardable(&parse(args)).0.is_some(), "{args:?}");
    }
    let (forward, name) = forwardable(&parse(&["link-test", "pixel"]));
    assert!(forward.is_none());
    assert_eq!(name, "link-test");
    let (forward, name) = forwardable(&parse(&["clip", "pixel", "--image", "a.png"]));
    assert!(forward.is_none());
    assert_eq!(name, "clip");
    assert!(matches!(
        forwardable(&parse(&["toggle", "pixel", "files", "on"])).0,
        Some(daemon::Forward::Toggle { on: Some(true), .. })
    ));
}

#[test]
fn options_a_daemon_ignores_are_named() {
    let ignored = |args: &[&str]| {
        ignored_by_daemon(&Cli::try_parse_from([&["nectarlink"][..], args, &["devices"]].concat()).unwrap())
    };
    assert!(ignored(&[]).is_empty());
    assert_eq!(ignored(&["--port", "4000", "--away"]), ["--port", "--away"]);
}

#[test]
fn other_peoples_text_cant_steer_the_terminal() {
    assert_eq!(
        shown("hi \u{1b}]52;c;aGk=\u{7}\u{9b}2J\r there"),
        "hi \u{FFFD}]52;c;aGk=\u{FFFD}\u{FFFD}2J\u{FFFD} there"
    );
    assert_eq!(shown("two\nlines\tand Zoë 👩\u{200D}👧"), "two\nlines\tand Zoë 👩\u{200D}👧");
}

#[tokio::test]
async fn a_watched_command_keeps_its_exit_code_without_a_phone_to_tell() {
    let command: &[&str] = if cfg!(windows) { &["cmd", "/C", "exit 3"] } else { &["sh", "-c", "exit 3"] };
    let target: Vec<String> = command.iter().map(|part| (*part).to_owned()).collect();
    let nobody = async { bail!("no paired phone") };
    assert_eq!(run_command("build", &target, None, nobody).await.unwrap(), 3);
}

#[test]
fn parses_live_notification_flags() {
    assert_eq!(parse_progress("42/100").unwrap(), (42, 100));
    assert_eq!(parse_progress("150/100").unwrap(), (100, 100));
    assert!(parse_progress("10/0").is_err());

    let segs = parse_segments("30:#4CAF50,40:#FFC107,30").unwrap();
    assert_eq!(
        segs,
        vec![
            LiveSegment { length: 30, color: Some(0x4CAF50) },
            LiveSegment { length: 40, color: Some(0xFFC107) },
            LiveSegment { length: 30, color: None },
        ]
    );

    let pts = parse_points("30,70:#FF5722").unwrap();
    assert_eq!(
        pts,
        vec![LivePoint { position: 30, color: None }, LivePoint { position: 70, color: Some(0xFF5722) },]
    );

    assert_eq!(parse_update_step("1000:25").unwrap(), (1000, 25));

    let live = build_cli_live(
        Some("25/100"),
        false,
        Some("4 min"),
        Some("30:#4CAF50,40:#FFC107,30:#9E9E9E"),
        Some("30,70"),
        false,
        Some(90),
        &["1000:50".into()],
    )
    .unwrap()
    .expect("live metadata");
    assert_eq!(live.progress, Some(25));
    assert_eq!(live.max, Some(100));
    assert_eq!(live.chip.as_deref(), Some("4 min"));
    assert_eq!(live.segments.len(), 3);
    assert_eq!(live.points.len(), 2);
    assert!(live.chronometer);
    assert!(live.countdown);

    let cli = Cli::try_parse_from([
        "nectarlink",
        "--as-phone",
        "notify",
        "Ride arriving",
        "4 min away",
        "--progress",
        "25/100",
        "--chip",
        "4 min",
        "--update",
        "1000:50,2000:100",
        "--remove",
    ])
    .unwrap();
    match cli.command {
        Command::Notify { updates, remove, .. } => {
            assert_eq!(updates, vec!["1000:50", "2000:100"]);
            assert!(remove);
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[test]
fn link_test_parses_and_reads_in_one_line() {
    match Cli::try_parse_from(["nectarlink", "link-test"]).unwrap().command {
        Command::LinkTest { device, over_relay } => assert!(device.is_none() && !over_relay),
        other => panic!("unexpected command: {other:?}"),
    }
    match Cli::try_parse_from(["nectarlink", "link-test", "pixel", "--over-relay"]).unwrap().command {
        Command::LinkTest { device, over_relay } => {
            assert_eq!(device.as_deref(), Some("pixel"));
            assert!(over_relay);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let mut test = nectarlink_core::LinkTest {
        path: ConnectionPath::UsbNetwork,
        samples: 50,
        lost: 0,
        rtt_p50_ms: 1.23,
        rtt_p95_ms: 1.91,
        up_mbps: Some(310.2),
        down_mbps: Some(289.7),
        skipped: None,
    };
    assert_eq!(
        link_test_line(&test),
        "USB network, round trip 1.2 ms (p95 1.9 ms), 310 Mbit/s up, 290 Mbit/s down"
    );
    test.path = ConnectionPath::Relay;
    test.lost = 1;
    test.samples = 9;
    (test.up_mbps, test.down_mbps) = (None, None);
    test.skipped = Some(nectarlink_core::ThroughputSkipped::Relay);
    assert_eq!(
        link_test_line(&test),
        "relay, round trip 1.2 ms (p95 1.9 ms), 1 of 10 pings lost; speed not tested through a relay (add --over-relay)"
    );
}

#[test]
fn parses_notify_when_pid_and_command_args() {
    let by_pid = Cli::try_parse_from(["nectarlink", "notify-when", "--title", "Backup", "4242"]).unwrap();
    match by_pid.command {
        Command::NotifyWhen { title, device, target } => {
            assert_eq!(title.as_deref(), Some("Backup"));
            assert_eq!(device, None);
            assert_eq!(target, vec!["4242"]);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let by_cmd = Cli::try_parse_from([
        "nectarlink",
        "notify-when",
        "--device",
        "pixel",
        "--",
        "cargo",
        "test",
        "--workspace",
    ])
    .unwrap();
    match by_cmd.command {
        Command::NotifyWhen { title, device, target } => {
            assert_eq!(title, None);
            assert_eq!(device.as_deref(), Some("pixel"));
            assert_eq!(target, vec!["cargo", "test", "--workspace"]);
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[cfg(windows)]
#[test]
fn watches_spawned_process_by_pid_and_reads_exit_code() {
    let mut child = std::process::Command::new("cmd")
        .args(["/c", "ping -n 2 127.0.0.1 >nul & exit /b 7"])
        .spawn()
        .unwrap();
    let pid = child.id();
    let watched = win_watch::open_process(pid).unwrap();
    assert!(watched.title.to_ascii_lowercase().contains("cmd"));
    assert!(watched.started_ms > 1_700_000_000_000);
    let code = win_watch::wait_process(watched).unwrap();
    let _ = child.wait();
    assert_eq!(code, 7);
}

#[cfg(windows)]
#[test]
#[allow(unsafe_code)]
fn queues_task_notify_request_when_desktop_event_is_present() {
    use windows::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, WaitForSingleObject},
    };

    let dir = tempfile::tempdir().unwrap();
    assert!(!win_watch::is_desktop_running(dir.path()));

    let event_name = win_watch::desktop_activate_event_name(dir.path());
    // SAFETY: Creating a local auto-reset event for the test temp dir.
    let event = unsafe { CreateEventW(None, false, false, &event_name).unwrap() };
    assert!(win_watch::is_desktop_running(dir.path()));

    let task = TaskNotify {
        id: "test-1".into(),
        title: "cargo build".into(),
        active: true,
        elapsed_ms: 0,
        exit_code: None,
    };
    win_watch::queue_desktop_task_notify(dir.path(), Some("pixel"), &task).unwrap();

    // SAFETY: Checking that `queue_desktop_task_notify` signaled the event.
    assert_eq!(unsafe { WaitForSingleObject(event, 0) }, WAIT_OBJECT_0);
    unsafe {
        let _ = CloseHandle(event);
    }

    let entries: Vec<_> = std::fs::read_dir(dir.path().join("requests"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    assert_eq!(entries.len(), 1);
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&entries[0]).unwrap()).unwrap();
    assert_eq!(json["kind"], "taskNotify");
    assert_eq!(json["device"], "pixel");
    assert_eq!(json["task"]["id"], "test-1");
}

#[cfg(target_os = "linux")]
#[test]
fn linux_watch_opens_self_and_rejects_invalid_pid() {
    let me = linux_watch::open_process(std::process::id()).unwrap();
    assert_eq!(me.pid, std::process::id());
    assert!(!me.name.is_empty());
    assert!(me.started_epoch_ms > 1_700_000_000_000);

    let err = linux_watch::open_process(u32::MAX).unwrap_err();
    assert!(err.to_string().contains("process does not exist"), "unexpected error: {err}");
}

#[cfg(target_os = "linux")]
#[test]
fn linux_watch_waits_for_short_lived_child() {
    let mut child = std::process::Command::new("sh").args(["-c", "sleep 0.1"]).spawn().unwrap();
    let watched = linux_watch::open_process(child.id()).unwrap();
    assert!(!watched.name.is_empty());
    let wait_start = std::time::Instant::now();
    let elapsed = linux_watch::wait_process(watched);
    let wall = wait_start.elapsed();
    let _ = child.wait();
    assert!(elapsed >= Duration::from_millis(50), "expected >= 50ms elapsed, got {elapsed:?}");
    assert!(wall < Duration::from_secs(5), "wait_process took too long: {wall:?}");
}

#[cfg(target_os = "linux")]
#[test]
#[allow(unsafe_code)]
fn linux_desktop_dir_lock_detection_and_request_queueing() {
    use std::{
        io::Read,
        os::unix::{io::AsRawFd, net::UnixListener},
    };

    let dir = tempfile::tempdir().unwrap();
    assert!(!linux_watch::is_desktop_running(dir.path()));

    let lock_file = std::fs::File::create(dir.path().join("instance.lock")).unwrap();
    // Unlocked file alone does not indicate a running instance.
    assert!(!linux_watch::is_desktop_running(dir.path()));

    // SAFETY: Acquiring an exclusive flock on `instance.lock` to simulate a running desktop instance.
    let rc = unsafe { libc::flock(lock_file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    assert_eq!(rc, 0);
    assert!(linux_watch::is_desktop_running(dir.path()));

    let listener = UnixListener::bind(dir.path().join("instance.sock")).unwrap();
    let task = TaskNotify {
        id: "test-linux-1".into(),
        title: "cargo build".into(),
        active: true,
        elapsed_ms: 0,
        exit_code: None,
    };
    linux_watch::queue_desktop_task_notify(dir.path(), Some("pixel"), &task).unwrap();

    let (mut stream, _) = listener.accept().unwrap();
    let mut notified_path = String::new();
    stream.read_to_string(&mut notified_path).unwrap();
    assert!(notified_path.ends_with(".json\n"), "unexpected socket payload: {notified_path:?}");

    let entries: Vec<_> = std::fs::read_dir(dir.path().join("requests"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(notified_path.trim(), entries[0].to_string_lossy());
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&entries[0]).unwrap()).unwrap();
    assert_eq!(json["kind"], "taskNotify");
    assert_eq!(json["device"], "pixel");
    assert_eq!(json["task"]["id"], "test-linux-1");

    // SAFETY: Unlocking `instance.lock` and removing `instance.sock`.
    unsafe {
        let _ = libc::flock(lock_file.as_raw_fd(), libc::LOCK_UN);
    }
    drop(listener);
    let _ = std::fs::remove_file(dir.path().join("instance.sock"));
    assert!(!linux_watch::is_desktop_running(dir.path()));
}
