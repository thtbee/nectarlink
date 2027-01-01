// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn without_an_adb_server_the_watch_looks_less_and_less_often() {
    let mut wait = ADB_RETRY_DELAY / 2;
    let waits: Vec<u64> = (0..6)
        .map(|_| {
            wait = next_adb_retry(wait, false);
            wait.as_secs()
        })
        .collect();
    assert_eq!(waits, [2, 4, 8, 16, 16, 16]);
    assert_eq!(
        next_adb_retry(ADB_RETRY_MAX_DELAY, true),
        ADB_RETRY_DELAY,
        "soon again after a watch that worked"
    );
}

#[test]
fn a_phone_port_backs_off_while_adb_wont_forward() {
    let mut wait = ADB_RETRY_DELAY;
    let waits: Vec<u64> = (0..6)
        .map(|_| {
            wait = next_port_delay(wait, false, true, true);
            wait.as_secs()
        })
        .collect();
    assert_eq!(waits, [4, 8, 16, 16, 16, 16], "the usual port, with no adb server");
    assert_eq!(next_port_delay(wait, false, true, false), ADB_RETRY_DELAY, "forwarded again: back to 2 s");
    assert_eq!(next_port_delay(ADB_RETRY_DELAY, false, true, false), ADB_RETRY_DELAY, "nobody listening yet");
    assert_eq!(next_port_delay(Duration::from_secs(16), false, false, true), SPARE_PORT_MAX_DELAY);
    assert_eq!(next_port_delay(Duration::from_secs(16), false, false, false), SPARE_PORT_MAX_DELAY);
    assert_eq!(next_port_delay(Duration::from_secs(16), true, false, false), ADB_RETRY_DELAY);
}

#[tokio::test]
async fn the_watchdog_sleeps_while_everything_is_answered_and_wakes_for_new_frames() {
    let watch = Arc::new(SilenceWatch::default());
    // Nothing sent: no timeout, however long.
    assert!(
        tokio::time::timeout(Duration::from_millis(150), watch.silent_for(Duration::from_millis(20)))
            .await
            .is_err()
    );

    // Frames sent while it waits wake it, and it times out after the limit.
    let w = watch.clone();
    let started = Instant::now();
    let watchdog = tokio::spawn(async move { w.silent_for(Duration::from_millis(60)).await });
    tokio::time::sleep(Duration::from_millis(20)).await;
    watch.sent();
    tokio::time::timeout(Duration::from_secs(5), watchdog).await.expect("woken by the frame").unwrap();
    assert!(started.elapsed() >= Duration::from_millis(80), "it waited the limit after the frame");
}

#[tokio::test]
async fn frames_sent_before_the_watchdog_looks_still_time_out() {
    let watch = SilenceWatch::default();
    watch.sent();
    tokio::time::timeout(Duration::from_secs(5), watch.silent_for(Duration::from_millis(30)))
        .await
        .expect("a frame sent before the watchdog started is timed too");
}

#[tokio::test]
async fn answers_keep_the_tunnel_open_and_an_answered_tunnel_stays_quiet() {
    let watch = Arc::new(SilenceWatch::default());
    // A limit far above the 30 ms between answers, so a slow runner can't miss one.
    let limit = Duration::from_millis(800);
    let w = watch.clone();
    let mut watchdog = tokio::spawn(async move { w.silent_for(limit).await });
    watch.sent();
    // Answers while a frame is still going out restart the wait each time.
    for _ in 0..8 {
        tokio::time::sleep(Duration::from_millis(30)).await;
        watch.answered(true);
    }
    assert!(!watchdog.is_finished(), "answered within the limit every time");
    // Everything answered: the watchdog has nothing to time.
    watch.answered(false);
    assert!(tokio::time::timeout(limit * 3, &mut watchdog).await.is_err());
    // Sent again and never answered: it ends.
    watch.sent();
    tokio::time::timeout(Duration::from_secs(5), watchdog).await.expect("silence ends it").unwrap();
}

#[test]
fn the_log_never_shows_a_phones_serial() {
    assert_eq!(shown_serial("192.168.1.20:37099"), "wireless");
    assert_eq!(
        shown_serial("adb-R5CT12345-abc._adb-tls-connect._tcp"),
        shown_serial("adb-R5CT12345-abc._adb-tls-connect._tcp")
    );
    let usb = shown_serial("R5CT12345");
    assert!(usb.starts_with("usb-") && !usb.contains("R5CT12345"));
}

#[test]
fn a_phone_is_woken_once_in_a_while_and_rarely_after_it_failed() {
    let t0 = Instant::now();
    let mut gate = WakeGate::default();
    assert!(gate.due(t0), "the first time is at once: the cable may have been in when this started");
    gate.note(t0, true);
    assert!(!gate.due(t0 + WAKE_EVERY - Duration::from_secs(1)));
    assert!(gate.due(t0 + WAKE_EVERY));
    gate.note(t0 + WAKE_EVERY, false);
    assert!(!gate.due(t0 + WAKE_EVERY + WAKE_EVERY * 2), "after an error, not for a good while");
    assert!(gate.due(t0 + WAKE_EVERY + WAKE_AFTER_ERROR));
}

#[test]
fn wakes_nothing_answers_slow_down_until_it_answers() {
    // No app, or one that ignores the wake: `am` still says it went through.
    let t0 = Instant::now();
    let mut gate = WakeGate::default();
    let mut now = t0;
    for _ in 1..WAKES_BEFORE_SLOWING {
        gate.note(now, true);
        now += WAKE_EVERY;
        assert!(gate.due(now), "quick at first");
    }
    gate.note(now, true);
    assert!(!gate.due(now + WAKE_EVERY), "then only once in a while");
    assert!(gate.due(now + WAKE_AFTER_ERROR));
    gate.answered();
    assert!(gate.due(now), "an app that answered is woken at once next time");
}

#[test]
fn waking_names_the_apps_own_protected_components_and_reads_am_errors() {
    let process = Wake::Process.command();
    assert!(
        process.starts_with("am broadcast -n app.nectarlink/app.nectarlink.android.service.UsbWakeReceiver")
    );
    assert!(Wake::Service.command().starts_with("am start-foreground-service -n app.nectarlink/"));
    assert!(Wake::Service.command().contains("--ez app.nectarlink.extra.FOREGROUND_START true"));
    // Nothing but letters, digits and the punctuation a shell reads as one word.
    for command in [process, Wake::Service.command()] {
        assert!(command.chars().all(|c| c.is_ascii_alphanumeric() || " ._/=-:".contains(c)), "{command}");
    }
    assert!(wake_went_through("Broadcast completed: result=0\n"));
    assert!(wake_went_through("Starting service: Intent { act=app.nectarlink.action.USB_WAKE }"));
    assert!(!wake_went_through("Error: Not found; no service started."));
    assert!(!wake_went_through("java.lang.SecurityException: Permission Denial"));
}

fn hello(usb_only: bool, nonce: Option<&str>) -> UsbHello {
    UsbHello { v: 1, id: "x".into(), name: "n".into(), usb_only, nonce: nonce.map(str::to_owned) }
}

#[test]
fn a_hello_without_the_usb_only_flag_reads_as_off() {
    let old: UsbHello = serde_json::from_str(r#"{"v":1,"id":"x","name":"Pixel"}"#).unwrap();
    assert!(!old.usb_only);
    let off = serde_json::to_string(&hello(false, None)).unwrap();
    assert!(!off.contains("usb_only"), "older apps get what they always got: {off}");
    let on = serde_json::to_string(&hello(true, None)).unwrap();
    assert!(on.contains(r#""usb_only":true"#));
}

#[test]
fn a_hello_reads_with_and_without_a_nonce() {
    let id = DeviceId([7; 32]).to_string();
    let old = parse_hello(format!(r#"{{"v":1,"id":"{id}","name":" Desktop "}}"#).as_bytes()).unwrap();
    assert_eq!(
        old,
        PeerHello { id: DeviceId([7; 32]), name: "Desktop".into(), usb_only: false, nonce: None }
    );
    let nonce = "00112233445566778899aabbccddeeff";
    let new = parse_hello(
        format!(r#"{{"v":1,"id":"{id}","name":"Desktop","nonce":"{nonce}","later":[1,2]}}"#).as_bytes(),
    )
    .unwrap();
    assert_eq!(new.nonce.as_deref(), Some(nonce), "and a field from a later version is ignored");

    let without = serde_json::to_string(&hello(false, None)).unwrap();
    assert!(!without.contains("nonce"), "a hello without one is what it always was: {without}");
    let with = serde_json::to_string(&hello(false, Some(nonce))).unwrap();
    assert!(with.contains(&format!(r#""nonce":"{nonce}""#)), "{with}");
}

const PC: DeviceId = DeviceId([1; 32]);
const OTHER_PC: DeviceId = DeviceId([2; 32]);
const PHONE: DeviceId = DeviceId([3; 32]);

#[test]
fn a_nonce_is_good_once() {
    let nonces = UsbNonces::default();
    let t0 = Instant::now();
    let nonce = new_nonce();
    assert!(nonces.allow(PC, &nonce, t0));
    assert!(!nonces.take(&PC, "ffeeddccbbaa99887766554433221100", t0), "one it wasn't given");
    assert!(nonces.take(&PC, &nonce.to_uppercase(), t0 + Duration::from_secs(1)), "hex in either case");
    assert!(!nonces.take(&PC, &nonce, t0 + Duration::from_secs(1)), "used up");
}

#[test]
fn a_nonce_is_only_good_for_the_pc_it_was_given_for() {
    let nonces = UsbNonces::default();
    let t0 = Instant::now();
    let nonce = new_nonce();
    assert!(nonces.allow(PC, &nonce, t0));
    assert!(!nonces.take(&OTHER_PC, &nonce, t0), "a hello naming another PC");
    assert!(nonces.take(&PC, &nonce, t0), "and it wasn't used up by that");
}

#[test]
fn a_nonce_given_twice_is_still_good_once() {
    // The PC asks each Android user's app in turn; one that answers twice keeps it once.
    let nonces = UsbNonces::default();
    let t0 = Instant::now();
    let nonce = new_nonce();
    assert!(nonces.allow(PC, &nonce, t0));
    assert!(nonces.allow(PC, &nonce, t0 + Duration::from_secs(1)));
    assert!(nonces.take(&PC, &nonce, t0 + Duration::from_secs(2)));
    assert!(!nonces.take(&PC, &nonce, t0 + Duration::from_secs(2)), "used up");
}

#[test]
fn a_nonce_expires() {
    let nonces = UsbNonces::default();
    let t0 = Instant::now();
    let (early, late) = (new_nonce(), new_nonce());
    assert!(nonces.allow(PC, &early, t0));
    assert!(nonces.allow(PC, &late, t0 + Duration::from_secs(60)));
    assert!(!nonces.take(&PC, &early, t0 + NONCE_TTL), "too old");
    assert!(nonces.take(&PC, &late, t0 + NONCE_TTL), "still fresh");
}

#[test]
fn only_a_few_nonces_are_kept() {
    let nonces = UsbNonces::default();
    let t0 = Instant::now();
    let given: Vec<String> = (0..=MAX_NONCES).map(|_| new_nonce()).collect();
    for nonce in &given {
        assert!(nonces.allow(PC, nonce, t0));
    }
    assert!(!nonces.take(&PC, &given[0], t0), "the oldest made room");
    for nonce in &given[1..] {
        assert!(nonces.take(&PC, nonce, t0));
    }
}

#[test]
fn only_a_nonce_shaped_string_is_one() {
    let nonces = UsbNonces::default();
    let t0 = Instant::now();
    for bad in ["", "0011", "+0112233445566778899aabbccddeeff", "00112233445566778899aabbccddeefg", "\u{e9}"]
    {
        assert!(!nonces.allow(PC, bad, t0), "{bad:?}");
        assert!(!nonces.take(&PC, bad, t0), "{bad:?}");
    }
    let nonce = new_nonce();
    assert_eq!(nonce.len(), NONCE_BYTES * 2);
    assert!(nonce.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)), "{nonce}");
    assert_ne!(nonce, new_nonce());
}

#[test]
fn an_older_app_gets_the_nonce_on_its_wake_broadcast() {
    let nonce = new_nonce();
    let command = nonce_command(&nonce);
    assert!(command.starts_with(&Wake::Process.command()), "{command}");
    assert!(command.ends_with(&format!(" --es nonce {nonce}")), "{command}");
    assert!(command.chars().all(|c| c.is_ascii_alphanumeric() || " ._/=-:".contains(c)), "{command}");
}

#[test]
fn the_probe_asks_the_apps_provider_for_this_pc() {
    let nonce = new_nonce();
    assert_eq!(
        probe_command(None, &PC, &nonce),
        format!("content query --uri content://app.nectarlink.adbprobe/usb/{PC}/{nonce}")
    );
    let command = probe_command(Some(10), &PC, &nonce);
    assert_eq!(
        command,
        format!("content query --user 10 --uri content://app.nectarlink.adbprobe/usb/{PC}/{nonce}")
    );
    assert!(command.chars().all(|c| c.is_ascii_alphanumeric() || " ._/:-".contains(c)), "{command}");
}

/// What `content query` printed on an API 37 emulator for a provider it couldn't find:
/// no such app or provider, a user without the app, or the app's own provider while the
/// phone is locked after a restart.
const NOT_FOUND: &str = "Error while accessing provider:app.nectarlink.adbprobe\njava.lang.IllegalStateException: Could not find provider: app.nectarlink.adbprobe\n\tat com.android.commands.content.Content$Command.execute(Content.java:519)\n\tat com.android.commands.content.Content.main(Content.java:735)\n";

#[test]
fn the_probes_answer_reads_from_contents_output() {
    assert_eq!(probe_answer(&format!("Row: 0 phone={PHONE}\n")), Some(PHONE));
    assert_eq!(probe_answer(&format!("Row: 0 phone={PHONE}")), Some(PHONE), "no newline");
    assert_eq!(probe_signature(&format!("Row: 0 phone={PHONE}\n")), None, "0.1.7");
    let signed = format!("Row: 0 phone={PHONE}, sig=00ff12\r\n");
    assert_eq!((probe_answer(&signed), probe_signature(&signed)), (Some(PHONE), Some("00ff12")));
    for none in [
        "No result found.\n",
        "Row: 0 phone=NULL\n",
        "Row: 0 phone=ybndrfg8\n",
        NOT_FOUND,
        "",
        "/system/bin/sh: content: not found\n",
    ] {
        assert_eq!(probe_answer(none), None, "{none:?}");
    }
}

/// What `owner_command` printed for the app with the provider (a build of it as 0.1.6,
/// 106999), on API 37, 30, 29 and 26 emulators.
const OWNED_37: &str = "  [app.nectarlink.adbprobe]:\n    Provider{989daed app.nectarlink/.android.usb.AdbProbeProvider}\n--\n    versionCode=106999 minSdk=26 targetSdk=37\n    minExtensionVersions=[]\n";
const OWNED_29: &str = "  [app.nectarlink.adbprobe]:\n    Provider{c5f09f5 app.nectarlink/.android.usb.AdbProbeProvider}\n--\n    versionCode=106999 minSdk=26 targetSdk=37\n    versionName=0.1.6\n";
const OWNED_26: &str = "  [app.nectarlink.adbprobe]:\n    Provider{4c945b3 app.nectarlink/.android.usb.AdbProbeProvider}\n--\n    versionCode=106999 minSdk=26 targetSdk=37\n    versionName=0.1.6\n";
const OWNED_30: &str = "  [app.nectarlink.adbprobe]:\n    Provider{839dfb3 app.nectarlink/.android.usb.AdbProbeProvider}\n--\n    versionCode=106999 minSdk=26 targetSdk=37\n    versionName=0.1.6\n";
const OWNED: &str = OWNED_37;
/// What it printed for the 0.1.6 release, which has no provider, on an API 30 emulator.
const NOT_OWNED: &str = "    versionCode=106999 minSdk=26 targetSdk=37\n    versionName=0.1.6\n";

#[test]
fn the_providers_owner_reads_from_dumpsys() {
    assert_eq!(
        owner_command(),
        "dumpsys package app.nectarlink | grep -A1 -F -e '[app.nectarlink.adbprobe]:' -e 'versionCode='"
    );
    for owned in [OWNED_37, OWNED_30, OWNED_29, OWNED_26] {
        assert_eq!(probe_owner(owned), ProbeOwner::App, "{owned:?}");
        assert_eq!(probe_owner(&owned.replace('\n', "\r\n")), ProbeOwner::App, "CRLF: {owned:?}");
    }
    assert_eq!(probe_owner(NOT_OWNED), ProbeOwner::OlderApp);
    // Another package has the authority: dumpsys lists it only under that package, and
    // never under this one.
    for owner in [" evil.app/", " app.nectarlink.evil/"] {
        let other = OWNED.replace(" app.nectarlink/", owner);
        assert_eq!(probe_owner(&other), ProbeOwner::Unknown, "{owner}");
    }
    // Cut off after the owner: still only the provider's answer vouches.
    let cut = OWNED.split("--").next().unwrap();
    assert_eq!(probe_owner(cut), ProbeOwner::App);
    // No such package, or adb failed.
    for unknown in ["", "Unable to find package: app.nectarlink\n", NOT_FOUND] {
        assert_eq!(probe_owner(unknown), ProbeOwner::Unknown, "{unknown:?}");
    }
}

#[test]
fn output_in_another_form_is_never_taken_for_an_older_app() {
    // The authority without its owner on the next line (grep printed no context, or
    // dumpsys prints the provider differently), or mentioned anywhere else.
    let header_only =
        OWNED.replace("    Provider{989daed app.nectarlink/.android.usb.AdbProbeProvider}\n", "");
    let renamed = OWNED.replace("Provider{", "ParsedProvider{");
    let stray = format!("{NOT_OWNED}  app.nectarlink.adbprobe\n");
    // A version that has the provider, without the authority (grep matched only one
    // pattern, say), or a version that doesn't read.
    let newer = NOT_OWNED.replace("versionCode=106999", "versionCode=107000");
    let much_newer = NOT_OWNED.replace("versionCode=106999", "versionCode=203001999");
    let unreadable = NOT_OWNED.replace("versionCode=106999", "versionCode=?");
    let one_newer = format!("{NOT_OWNED}    versionCode=107001 minSdk=26 targetSdk=37\n");
    for odd in [header_only, renamed, stray, newer, much_newer, unreadable, one_newer] {
        assert_eq!(probe_owner(&odd), ProbeOwner::Unknown, "{odd:?}");
    }
    // The last version without the provider, and much older ones.
    for version in ["106999", "106001", "105999", "1"] {
        let older = NOT_OWNED.replace("106999", version);
        assert_eq!(probe_owner(&older), ProbeOwner::OlderApp, "{version}");
    }
}

#[test]
fn android_users_read_from_pm() {
    let output = "Users:\n\tUserInfo{0:Owner:4c13} running\n\tUserInfo{10:Work:1020}\n\tUserInfo{11:Clone:1000}\n\tUserInfo{10:Work:1020}\n";
    assert_eq!(parse_users(output), vec![0, 10, 11]);
    assert_eq!(parse_users("UserInfo{x:Bad} UserInfo{12} UserInfo{13:Ok:0}"), vec![13]);
    assert!(parse_users("").is_empty());
}

/// Runs [`prove_tunnel`] against a phone behind `adb shell` that prints `answers`
/// (by command prefix), and returns what it said and the commands it was sent.
fn prove(answers: &[(&str, &str)]) -> (TunnelProof, Vec<String>) {
    let mut asked = Vec::new();
    let shell = |command: String| {
        let out = answers.iter().find(|(cmd, _)| command.starts_with(cmd)).map(|(_, out)| (*out).to_owned());
        asked.push(command);
        std::future::ready(out)
    };
    let proof = tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(prove_tunnel(
        shell,
        &PC,
        "00112233445566778899aabbccddeeff",
        &PHONE,
    ));
    (proof, asked)
}

const USERS: &str = "Users:\n\tUserInfo{0:Owner:4c13} running\n\tUserInfo{10:Work:1020}\n";

#[test]
fn the_phone_that_answers_the_probe_is_vouched_for() {
    let row = format!("Row: 0 phone={PHONE}\n");
    let (proof, asked) = prove(&[("dumpsys", OWNED), ("content query --uri", &row)]);
    assert_eq!(proof, TunnelProof::Vouched);
    assert_eq!(asked.len(), 2, "two commands for a phone with one user: {asked:?}");
}

#[test]
fn a_work_profiles_app_is_found_in_its_user() {
    let row = format!("Row: 0 phone={PHONE}\n");
    let other = format!("Row: 0 phone={OTHER_PC}\n");
    let (proof, asked) = prove(&[
        ("dumpsys", OWNED),
        ("content query --uri", &other),
        ("pm list users", USERS),
        ("content query --user 0 ", &other),
        ("content query --user 10 ", &row),
    ]);
    assert_eq!(proof, TunnelProof::Vouched);
    assert_eq!(asked.len(), 5, "{asked:?}");
}

#[test]
fn a_listener_the_phones_app_isnt_is_refused() {
    // Something else took the tunnel's port: the app answers, as another device.
    let other = format!("Row: 0 phone={OTHER_PC}\n");
    let (proof, _) = prove(&[("dumpsys", OWNED), ("content query", &other), ("pm list users", USERS)]);
    assert_eq!(proof, TunnelProof::Refused);
    // In one user, while another doesn't answer.
    let (proof, _) = prove(&[
        ("dumpsys", OWNED),
        ("content query --uri", &other),
        ("pm list users", USERS),
        ("content query --user 10 ", NOT_FOUND),
    ]);
    assert_eq!(proof, TunnelProof::Refused);
}

#[test]
fn an_app_with_the_probe_that_cant_answer_gives_no_answer_not_an_older_app() {
    // The app answers nothing (its core is down), the phone is locked after a restart
    // (the provider reads as missing), adb fails or prints nothing: never the wake
    // broadcast's nonce, which trusts any listener, and worth asking again.
    for failed in ["No result found.\n", NOT_FOUND, "", "error: closed\n"] {
        let (proof, asked) =
            prove(&[("dumpsys", OWNED), ("content query", failed), ("pm list users", USERS)]);
        assert_eq!(proof, TunnelProof::NoAnswer, "{failed:?}");
        assert_eq!(asked.len(), 5, "the owner, then each user: {asked:?}");
    }
    let (proof, _) = prove(&[("dumpsys", OWNED)]);
    assert_eq!(proof, TunnelProof::NoAnswer, "adb fails after dumpsys");
}

#[test]
fn only_an_app_adb_shows_without_the_probe_is_older() {
    let (proof, asked) = prove(&[("dumpsys", NOT_OWNED)]);
    assert_eq!(proof, TunnelProof::Unsupported);
    assert_eq!(asked.len(), 1, "a provider someone else may own isn't asked: {asked:?}");
    // No app, or adb failing: nothing is vouched for, and no provider is asked.
    for unknown in [Some(""), None] {
        let answers: Vec<(&str, &str)> = unknown.map(|out| ("dumpsys", out)).into_iter().collect();
        let (proof, asked) = prove(&answers);
        assert_eq!(proof, TunnelProof::NoAnswer, "{unknown:?}");
        assert_eq!(asked.len(), 1, "{asked:?}");
    }
}

#[test]
fn only_a_few_users_are_probed() {
    let many: String = (0..20).map(|u| format!("\tUserInfo{{{u}:U:0}}\n")).collect();
    let (proof, asked) = prove(&[("dumpsys", OWNED), ("pm list users", &many)]);
    assert_eq!(proof, TunnelProof::NoAnswer);
    assert_eq!(asked.len(), 3 + MAX_PROBED_USERS, "{asked:?}");
}

#[test]
fn a_listener_with_no_answer_is_asked_about_again_a_few_times() {
    let nonce = || "00112233445566778899aabbccddeeff".to_owned();
    let mut unanswered = 0;
    for _ in 1..MAX_UNANSWERED_PROBES {
        let pass = pass_after(TunnelProof::NoAnswer, nonce(), PHONE, &mut unanswered);
        assert_eq!(pass, TunnelPass::None, "the next tunnel asks again");
    }
    let pass = pass_after(TunnelProof::NoAnswer, nonce(), PHONE, &mut unanswered);
    assert_eq!(pass, TunnelPass::Refused(PHONE), "then it runs without pairing");
    // Answering as another device is final at once; vouching starts the count again.
    let mut unanswered = 0;
    assert_eq!(pass_after(TunnelProof::Refused, nonce(), PHONE, &mut unanswered), TunnelPass::Refused(PHONE));
    let mut unanswered = MAX_UNANSWERED_PROBES - 1;
    assert_eq!(
        pass_after(TunnelProof::Vouched, nonce(), PHONE, &mut unanswered),
        TunnelPass::Nonce { nonce: nonce(), phone: Some(PHONE) }
    );
    assert_eq!(unanswered, 0);
    let mut unanswered = MAX_UNANSWERED_PROBES - 1;
    assert_eq!(
        pass_after(TunnelProof::Unsupported, nonce(), PHONE, &mut unanswered),
        TunnelPass::Nonce { nonce: nonce(), phone: None }
    );
    assert_eq!(unanswered, 0);
}

#[test]
fn a_tunnel_pairs_only_with_the_phone_adb_vouched_for() {
    let nonce = || "00112233445566778899aabbccddeeff".to_owned();
    assert_eq!(TunnelPass::None.vouches_for(&PHONE), None, "not asked: ask first");
    assert_eq!(TunnelPass::Nonce { nonce: nonce(), phone: Some(PHONE) }.vouches_for(&PHONE), Some(true));
    assert_eq!(
        TunnelPass::Nonce { nonce: nonce(), phone: Some(PHONE) }.vouches_for(&OTHER_PC),
        Some(false),
        "another listener answered this time"
    );
    assert_eq!(
        TunnelPass::Nonce { nonce: nonce(), phone: None }.vouches_for(&PHONE),
        Some(true),
        "an older app"
    );
    assert_eq!(TunnelPass::Refused(PHONE).vouches_for(&PHONE), Some(false));
    assert_eq!(TunnelPass::Refused(PHONE).vouches_for(&OTHER_PC), None, "someone new: ask again");
    assert_eq!(
        TunnelPass::Nonce { nonce: nonce(), phone: None }.nonce(),
        Some("00112233445566778899aabbccddeeff")
    );
    assert_eq!(TunnelPass::Refused(PHONE).nonce(), None);
}

#[test]
fn only_a_tunnel_adb_vouched_for_counts_as_adb() {
    // What the worker's tunnel makes of the pass it opened with, the device that
    // answered its hello, and whether this PC is paired with that device: `None` is
    // "ask adb first".
    let nonce = || "00112233445566778899aabbccddeeff".to_owned();
    let vouched = TunnelPass::Nonce { nonce: nonce(), phone: Some(PHONE) };
    let older = TunnelPass::Nonce { nonce: nonce(), phone: None };
    let cases = [
        (&vouched, PHONE, false, Some(true)),
        (&vouched, OTHER_PC, false, Some(false)),
        (&older, OTHER_PC, false, Some(true)),
        (&TunnelPass::Refused(PHONE), PHONE, false, Some(false)),
        (&TunnelPass::Refused(PHONE), OTHER_PC, false, None),
        (&TunnelPass::None, PHONE, false, None),
        (&TunnelPass::None, PHONE, true, Some(true)),
        (&TunnelPass::Refused(PHONE), PHONE, true, Some(false)),
    ];
    for (pass, answered, paired, adb) in cases {
        assert_eq!(
            counts_as_adb(pass, &answered, paired),
            adb,
            "{pass:?} answered by {answered}, paired {paired}"
        );
    }
}

/// Tests that bind real ports run one at a time, or one's probing takes another's port.
static PORTS: Mutex<()> = Mutex::new(());

/// A port with the next `USB_PORT_COUNT` ports after it free on loopback right now.
/// From below the ephemeral ranges, where the other tests' sockets can't take one
/// between this check and the test's bind.
fn free_port_range() -> u16 {
    (20_000u16..32_000)
        .step_by(usize::from(USB_PORT_COUNT) + 1)
        .find(|&base| {
            (base..=base + USB_PORT_COUNT)
                .all(|p| std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, p)).is_ok())
        })
        .expect("a free port range")
}

fn port_of(listener: &std::net::TcpListener) -> u16 {
    listener.local_addr().unwrap().port()
}

#[test]
fn a_second_profile_takes_the_next_port() {
    let _ports = PORTS.lock().unwrap_or_else(|e| e.into_inner());
    let base = free_port_range();
    let first = bind_phone_listener(base).expect("the usual port");
    assert_eq!(port_of(&first), base);
    let second = bind_phone_listener(base).expect("the next one");
    assert_eq!(port_of(&second), base + 1);
}

#[test]
fn no_listener_when_every_profile_port_is_taken() {
    let _ports = PORTS.lock().unwrap_or_else(|e| e.into_inner());
    let base = free_port_range();
    let taken: Vec<_> = (0..USB_PORT_COUNT).map(|_| bind_phone_listener(base).expect("free")).collect();
    let mut ports: Vec<u16> = taken.iter().map(port_of).collect();
    ports.sort_unstable();
    assert_eq!(ports, (base..base + USB_PORT_COUNT).collect::<Vec<_>>());
    // A port outside the range would never be reached by the PC: none at all instead.
    assert!(bind_phone_listener(base).is_none());
}

#[test]
fn port_zero_binds_any_free_port() {
    let _ports = PORTS.lock().unwrap_or_else(|e| e.into_inner());
    let listener = bind_phone_listener(0).expect("any port");
    assert_ne!(port_of(&listener), 0);
}

#[test]
fn a_second_profile_is_paired_by_hand_once_one_is_paired() {
    let mut profiles = SerialProfiles::default();
    assert!(!profiles.another_is_paired(DEFAULT_USB_PORT), "nothing paired yet: pairing may start");
    profiles.paired.insert(DEFAULT_USB_PORT, DeviceId([1; 32]));
    assert!(!profiles.another_is_paired(DEFAULT_USB_PORT), "the paired profile itself");
    assert!(profiles.another_is_paired(DEFAULT_USB_PORT + 1), "the work profile next to it");
}

#[test]
fn emulators_are_not_auto_paired() {
    assert!(!auto_pairs("emulator-5554"));
    assert!(!auto_pairs(" emulator-5556 "));
    assert!(auto_pairs("R58M123ABC"));
    assert!(auto_pairs("192.168.1.20:37099"));
    assert!(auto_pairs("adb-R58M123ABC-xyz._adb-tls-connect._tcp"));
}

#[test]
fn a_plugged_in_phone_stays_while_wireless_debugging_shows_up_beside_it() {
    // #1272: Wi-Fi came on and adb also listed the phone over Wireless debugging.
    let active = ["R58M123ABC".to_owned()];
    let devices = nectarlink_adb::parse_devices_l(
        "List of devices attached\n\
             R58M123ABC device product:a24 model:SM_A245F transport_id:1\n\
             adb-R58M123ABC-xyz._adb-tls-connect._tcp device product:a24 model:SM_A245F transport_id:2\n",
    );
    assert!(gone_usb_serials(active.iter(), &devices).is_empty());
    // And when the wireless one goes again.
    let devices = nectarlink_adb::parse_devices_l("R58M123ABC device transport_id:1\n");
    assert!(gone_usb_serials(active.iter(), &devices).is_empty());
}

#[test]
fn a_phone_unplugged_or_offline_is_gone() {
    let active = ["R58M123ABC".to_owned(), "emulator-5554".to_owned()];
    let unplugged = nectarlink_adb::parse_devices_l("emulator-5554 device transport_id:3\n");
    assert_eq!(gone_usb_serials(active.iter(), &unplugged), vec!["R58M123ABC".to_owned()]);
    let offline = nectarlink_adb::parse_devices_l("R58M123ABC offline\nemulator-5554 device\n");
    assert_eq!(gone_usb_serials(active.iter(), &offline), vec!["R58M123ABC".to_owned()]);
    let unauthorized = nectarlink_adb::parse_devices_l("R58M123ABC unauthorized\nemulator-5554 device\n");
    assert_eq!(gone_usb_serials(active.iter(), &unauthorized), vec!["R58M123ABC".to_owned()]);
}

/// A connected loopback TCP pair: (the relay's end, the far end).
async fn tcp_pair() -> (TcpStream, TcpStream) {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let (near, far) = tokio::join!(TcpStream::connect(listener.local_addr().unwrap()), listener.accept());
    (near.unwrap(), far.unwrap().0)
}

/// How fast a tunnel carries datagrams each way, and in how many TCP reads
/// they reach the far end. Opt-in:
/// `cargo test --release -p nectarlink-core --lib usb::tests::relay_throughput -- --ignored --nocapture`.
#[ignore = "benchmark"]
#[tokio::test(flavor = "multi_thread")]
async fn relay_throughput() {
    use std::sync::atomic::AtomicUsize;
    const DATAGRAMS: usize = 200_000;
    const SIZE: usize = 1400;
    // In flight at most: under the 64 KiB a UDP socket buffers by default on
    // Windows, so none is dropped (QUIC's congestion window does this for real).
    const WINDOW: usize = 32;
    let (near, mut far) = tcp_pair().await;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let bridge = udp.local_addr().unwrap();
    let relay = tokio::spawn(relay_until_silent(
        near,
        udp,
        SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
        |_| true,
        None,
        CancellationToken::new(),
        Duration::from_secs(3600),
    ));

    // UDP into the tunnel.
    let peer = Arc::new(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap());
    let arrived = Arc::new(AtomicUsize::new(0));
    let start = Instant::now();
    let send = {
        let (peer, arrived) = (peer.clone(), arrived.clone());
        tokio::spawn(async move {
            let datagram = vec![7u8; SIZE];
            for sent in 0..DATAGRAMS {
                while sent - arrived.load(Ordering::Relaxed) >= WINDOW {
                    tokio::task::yield_now().await;
                }
                peer.send_to(&datagram, bridge).await.unwrap();
            }
        })
    };
    let (mut reads, mut bytes) = (0usize, 0usize);
    let mut buf = vec![0u8; 1 << 20];
    while bytes < DATAGRAMS * (SIZE + 2) {
        let n = far.read(&mut buf).await.unwrap();
        assert!(n > 0);
        reads += 1;
        bytes += n;
        arrived.store(bytes / (SIZE + 2), Ordering::Relaxed);
    }
    let up = start.elapsed();
    send.await.unwrap();
    println!(
        "[BENCH] UDP to TCP: {DATAGRAMS} datagrams in {up:?} = {:.0} MiB/s, {:.1} datagrams per TCP read",
        (DATAGRAMS * SIZE) as f64 / up.as_secs_f64() / (1 << 20) as f64,
        DATAGRAMS as f64 / reads as f64,
    );

    // TCP into the tunnel, to the address the datagrams came from.
    let got = Arc::new(AtomicUsize::new(0));
    let start = Instant::now();
    let write = {
        let got = got.clone();
        tokio::spawn(async move {
            let mut frame = Vec::with_capacity(SIZE + 2);
            frame.extend_from_slice(&(SIZE as u16).to_be_bytes());
            frame.extend_from_slice(&[9u8; SIZE]);
            let mut chunk = Vec::new();
            let mut written = 0;
            while written < DATAGRAMS {
                while written - got.load(Ordering::Relaxed) >= WINDOW / 2 {
                    tokio::task::yield_now().await;
                }
                chunk.clear();
                let n = (WINDOW / 2).min(DATAGRAMS - written);
                for _ in 0..n {
                    chunk.extend_from_slice(&frame);
                }
                far.write_all(&chunk).await.unwrap();
                written += n;
            }
            far
        })
    };
    let mut buf = vec![0u8; 65536];
    let _ = tokio::time::timeout(Duration::from_secs(30), async {
        while got.load(Ordering::Relaxed) < DATAGRAMS {
            peer.recv_from(&mut buf).await.unwrap();
            got.fetch_add(1, Ordering::Relaxed);
        }
    })
    .await;
    let got = got.load(Ordering::Relaxed);
    let down = start.elapsed();
    println!(
        "[BENCH] TCP to UDP: {got} of {DATAGRAMS} datagrams in {down:?} = {:.0} MiB/s",
        (got * SIZE) as f64 / down.as_secs_f64() / (1 << 20) as f64
    );
    write.abort();
    relay.abort();
}

#[tokio::test]
async fn a_tunnel_whose_far_end_stops_answering_is_closed() {
    let (near, _silent_far_end) = tcp_pair().await;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let bridge = udp.local_addr().unwrap();
    let relay = tokio::spawn(relay_until_silent(
        near,
        udp,
        SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
        |_| true,
        None,
        CancellationToken::new(),
        Duration::from_millis(300),
    ));

    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    sender.send_to(b"ping", bridge).await.unwrap();

    tokio::time::timeout(Duration::from_secs(5), relay)
        .await
        .expect("the silent tunnel should have been closed")
        .unwrap();
}

#[tokio::test]
async fn a_tunnel_stuck_writing_after_its_last_answer_is_closed() {
    let (near, mut far) = tcp_pair().await;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let bridge = udp.local_addr().unwrap();
    // Answers need somewhere to go: Windows reports a closed port on the socket itself.
    let sink = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let relay = tokio::spawn(relay_until_silent(
        near,
        udp,
        sink.local_addr().unwrap(),
        |_| true,
        None,
        CancellationToken::new(),
        Duration::from_millis(600),
    ));

    // The far end stops reading, so the relay's writes fill the socket and block.
    // (Under 9 KiB: macOS refuses larger datagrams by default.)
    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let frame = vec![0u8; 8 * 1024];
    let flood = tokio::spawn(async move {
        loop {
            let _ = sender.send_to(&frame, bridge).await;
            tokio::task::yield_now().await;
        }
    });
    // It keeps answering while that happens, so the tunnel isn't silent yet. Its
    // last word lands while the relay is stuck in a write.
    for _ in 0..8 {
        far.write_all(&[0, 1, 7]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let closed = tokio::time::timeout(Duration::from_secs(5), relay).await;
    flood.abort();
    closed.expect("a tunnel stuck writing should have been closed").unwrap();
}

#[tokio::test]
async fn a_tunnel_that_keeps_answering_stays_open() {
    let (near, mut far) = tcp_pair().await;
    // The far end answers every frame with a frame.
    tokio::spawn(async move {
        let mut len = [0u8; 2];
        while far.read_exact(&mut len).await.is_ok() {
            let mut body = vec![0u8; u16::from_be_bytes(len) as usize];
            if far.read_exact(&mut body).await.is_err() || far.write_all(&[0, 1, 7]).await.is_err() {
                return;
            }
        }
    });
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let bridge = udp.local_addr().unwrap();
    let mut relay = tokio::spawn(relay_until_silent(
        near,
        udp,
        SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
        |_| true,
        None,
        CancellationToken::new(),
        Duration::from_millis(300),
    ));

    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let sending = async {
        for _ in 0..15 {
            sender.send_to(b"ping", bridge).await.unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    sending.await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut relay).await.is_err(),
        "a tunnel that is being answered must not be closed"
    );
    relay.abort();
}

/// The phone's packets take the cable while the PC's answers take the Wi-Fi: the cable
/// carries frames one way only, and neither end takes it for dead (#1692).
#[tokio::test]
async fn a_tunnel_used_one_way_only_stays_open() {
    let (phone_end, pc_end) = tcp_pair().await;
    let limit = Duration::from_millis(800);
    let start = async |stream: TcpStream| {
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let bridge = udp.local_addr().unwrap();
        let own = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let own_addr = own.local_addr().unwrap();
        let cancel = CancellationToken::new();
        let relay = relay_until_silent(stream, udp, own_addr, |_| true, None, cancel, limit);
        (tokio::spawn(relay), own, bridge)
    };
    let (mut phone, phone_udp, phone_bridge) = start(phone_end).await;
    let (mut pc, pc_udp, _) = start(pc_end).await;

    let mut buf = [0u8; 16];
    let until = Instant::now() + limit * 4;
    while Instant::now() < until {
        phone_udp.send_to(b"video", phone_bridge).await.unwrap();
        let (n, _) = tokio::time::timeout(Duration::from_secs(5), pc_udp.recv_from(&mut buf))
            .await
            .expect("the PC gets the phone's packets")
            .unwrap();
        assert_eq!(&buf[..n], b"video");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    for relay in [&mut phone, &mut pc] {
        assert!(tokio::time::timeout(Duration::from_millis(50), relay).await.is_err(), "still open");
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(50), phone_udp.recv_from(&mut buf)).await.is_err(),
        "the empty frames stay in the tunnel"
    );
    phone.abort();
    pc.abort();
}

/// One empty frame for what came, not one after another.
#[tokio::test]
async fn an_idle_tunnel_says_nothing_after_its_answer() {
    let (near, mut far) = tcp_pair().await;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let sink = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let relay = tokio::spawn(relay_until_silent(
        near,
        udp,
        sink.local_addr().unwrap(),
        |_| true,
        None,
        CancellationToken::new(),
        Duration::from_millis(400),
    ));
    far.write_all(b"\0\x02hi").await.unwrap();
    let mut frame = [7u8; 2];
    tokio::time::timeout(Duration::from_secs(5), far.read_exact(&mut frame))
        .await
        .expect("answered")
        .unwrap();
    assert_eq!(frame, [0, 0]);
    // An empty frame back isn't answered, and nothing else goes out or closes.
    far.write_all(&[0, 0]).await.unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(1), far.read_exact(&mut frame)).await.is_err());
    assert!(!relay.is_finished());
    relay.abort();
}

/// Any program on the device can send to the bridge's port.
#[tokio::test]
async fn a_stranger_on_the_device_does_not_get_the_tunnels_packets() {
    let (near, mut far) = tcp_pair().await;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let bridge = udp.local_addr().unwrap();
    let own = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let stranger = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let own_addr = own.local_addr().unwrap();
    let relay = tokio::spawn(relay_until_silent(
        near,
        udp,
        own_addr,
        move |from| from == own_addr,
        None,
        CancellationToken::new(),
        Duration::from_secs(30),
    ));
    stranger.send_to(b"not yours", bridge).await.unwrap();
    own.send_to(b"mine", bridge).await.unwrap();
    let mut frame = [0u8; 6];
    far.read_exact(&mut frame).await.unwrap();
    assert_eq!(&frame, b"\0\x04mine", "only its own goes into the tunnel");
    stranger.send_to(b"again", bridge).await.unwrap();
    far.write_all(b"\0\x02ok").await.unwrap();
    let mut buf = [0u8; 16];
    let answer = tokio::time::timeout(Duration::from_secs(5), own.recv_from(&mut buf)).await;
    assert_eq!(answer.expect("the answer comes here").unwrap().0, 2);
    relay.abort();
}

/// A greeting that was ignored together with its copy over Wi-Fi is handed over again,
/// until something answers it.
#[tokio::test]
async fn an_unanswered_greeting_comes_again_once_another_was_ignored() {
    let (near, mut far) = tcp_pair().await;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let bridge = udp.local_addr().unwrap();
    let own = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let (ignored, on_ignored) = tokio::sync::watch::channel(0u64);
    let relay = tokio::spawn(relay_until_silent(
        near,
        udp,
        own.local_addr().unwrap(),
        |_| true,
        Some(on_ignored),
        CancellationToken::new(),
        Duration::from_secs(30),
    ));
    let mut buf = [0u8; 16];
    let mut next = async |wait: u64| {
        let got = tokio::time::timeout(Duration::from_millis(wait), own.recv_from(&mut buf)).await;
        got.ok().map(|got| buf[..got.unwrap().0].to_vec())
    };
    // An Initial, and a datagram of a connection that's up.
    far.write_all(b"\0\x03\xc3hi\0\x02\x40x").await.unwrap();
    assert_eq!(next(5000).await.as_deref(), Some(&b"\xc3hi"[..]));
    assert_eq!(next(5000).await.as_deref(), Some(&b"\x40x"[..]));
    ignored.send_modify(|n| *n += 1);
    assert_eq!(next(5000).await.as_deref(), Some(&b"\xc3hi"[..]), "the greeting, and only it");
    assert_eq!(next(5000).await.as_deref(), Some(&b"\xc3hi"[..]), "once more for a busy machine");
    own.send_to(b"yes", bridge).await.unwrap();
    let mut frame = [0u8; 5];
    far.read_exact(&mut frame).await.unwrap();
    ignored.send_modify(|n| *n += 1);
    assert_eq!(next(400).await, None, "it was answered");
    relay.abort();
}

/// The PC's tunnel probe dials through the bridge from a socket of its own and closes
/// it, and the phone's last word to the probe comes back after that. Windows reports
/// the closed port on the bridge's next receive; the tunnel stays up for the dial that
/// comes next.
#[tokio::test]
async fn a_tunnel_outlives_an_answer_to_a_socket_that_closed() {
    let (near, mut far) = tcp_pair().await;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let bridge = udp.local_addr().unwrap();
    let mut relay = tokio::spawn(relay_until_silent(
        near,
        udp,
        SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
        |_| true,
        None,
        CancellationToken::new(),
        Duration::from_secs(30),
    ));
    async fn read_frame(far: &mut TcpStream) -> Vec<u8> {
        let mut len = [0u8; 2];
        far.read_exact(&mut len).await.unwrap();
        let mut body = vec![0u8; u16::from_be_bytes(len) as usize];
        far.read_exact(&mut body).await.unwrap();
        body
    }

    let probe = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    probe.send_to(b"probe", bridge).await.unwrap();
    assert_eq!(read_frame(&mut far).await, b"probe");
    drop(probe);
    // The answer goes to the probe's port, closed by now.
    far.write_all(&[0, 4]).await.unwrap();
    far.write_all(b"late").await.unwrap();
    // Room for the closed port to be reported, if it is.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut relay).await.is_err(),
        "the tunnel closed over an answer to a socket that had closed"
    );

    let dial = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    dial.send_to(b"dial", bridge).await.unwrap();
    let carried = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut far)).await;
    assert_eq!(carried.expect("the next dial goes through"), b"dial");
    far.write_all(&[0, 2]).await.unwrap();
    far.write_all(b"ok").await.unwrap();
    let mut buf = [0u8; 16];
    let (n, _) = tokio::time::timeout(Duration::from_secs(5), dial.recv_from(&mut buf))
        .await
        .expect("the answer reaches the dial")
        .unwrap();
    assert_eq!(&buf[..n], b"ok");
    relay.abort();
}

#[tokio::test]
async fn usb_poke_wakes_adb_retry_sleep_immediately() {
    let cancel = CancellationToken::new();
    let poke = tokio::sync::watch::Sender::new(0u64);
    let (mut poked, mut another) = (poke.subscribe(), poke.subscribe());
    poke.send_modify(|n| *n += 1);
    let woke = tokio::time::timeout(
        Duration::from_millis(200),
        wait_retry_or_poke(&cancel, &mut poked, Duration::from_secs(30)),
    )
    .await
    .expect("poke must wake retry sleep without waiting the full delay");
    assert!(woke);
    let woke = tokio::time::timeout(
        Duration::from_millis(200),
        wait_retry_or_poke(&cancel, &mut another, Duration::from_secs(30)),
    );
    assert!(woke.await.expect("one poke wakes everyone who waits"));

    cancel.cancel();
    assert!(!wait_retry_or_poke(&cancel, &mut poked, Duration::from_secs(30)).await);
}
