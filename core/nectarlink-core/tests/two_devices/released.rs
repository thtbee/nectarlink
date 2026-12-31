// SPDX-License-Identifier: MPL-2.0
//! This version against the released 0.1.7, whose command line plays the other device. For
//! weeks after a release most pairs are one new and one old app. CI downloads the program
//! ("Tests against 0.1.7" in ci.yml); without it these can't run.

use std::{
    io::{BufRead, Read},
    path::PathBuf,
    process::{Child, Command, Stdio},
};

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::*;

/// What a command of 0.1.7 may take: it waits 20 seconds itself for the other device.
const COMMAND_LIMIT: Duration = Duration::from_secs(40);

/// A running 0.1.7, stopped when this goes.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Running {
    /// Waits for it to end by itself, successfully.
    async fn ends(&mut self, what: &str) {
        let deadline = tokio::time::Instant::now() + COMMAND_LIMIT;
        let status = loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                break status;
            }
            assert!(tokio::time::Instant::now() < deadline, "0.1.7 didn't finish: {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert!(status.success(), "0.1.7 failed: {what}: {status}");
    }

    /// The lines it prints from now on.
    fn lines(&mut self) -> UnboundedReceiver<String> {
        let out = self.0.stdout.take().expect("its output is piped");
        let (tx, rx) = unbounded_channel();
        // Reads to the end also when nobody listens any more: it must never wait to print.
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(out).lines().map_while(std::result::Result::ok) {
                let _ = tx.send(line);
            }
        });
        rx
    }
}

/// The first of `lines` that `pick` takes.
async fn printed<T>(
    lines: &mut UnboundedReceiver<String>,
    what: &str,
    mut pick: impl FnMut(&str) -> Option<T>,
) -> T {
    with_timeout(what, async {
        loop {
            let line = lines.recv().await.unwrap_or_else(|| panic!("0.1.7 ended before: {what}"));
            if let Some(found) = pick(&line) {
                return found;
            }
        }
    })
    .await
}

fn pairing_link(line: &str) -> Option<String> {
    let at = line.find("nectarlink://pair")?;
    Some(line[at..].trim_end_matches('"').to_owned())
}

/// A device that runs 0.1.7: its folder, with its data, what it receives and its config.
struct Old {
    dir: TempDir,
    /// Said with every command: who it is.
    who: &'static [&'static str],
}

impl Old {
    fn new(who: &'static [&'static str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        // Read by `daemon` only; the paths are in the config's own folder.
        let config = "name = \"Old server\"\nlan = false\n[files]\nfolder = \"inbox\"\n\
                      [clipboard]\nreceive = \"file\"\n";
        std::fs::write(dir.path().join("node.toml"), config).unwrap();
        Old { dir, who }
    }

    fn inbox(&self) -> PathBuf {
        self.dir.path().join("inbox")
    }

    fn start(&self, args: &[&str]) -> Running {
        let program = std::env::var_os("NECTARLINK_0_1_7").expect("NECTARLINK_0_1_7 names the 0.1.7 program");
        let mut command = Command::new(program);
        command.arg("--data-dir").arg(self.dir.path().join("data")).args(self.who).args(args);
        // Its log goes to the test's.
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        Running(command.spawn().unwrap())
    }

    /// Runs one command to its end and gives what it printed.
    async fn run(&self, args: &[&str]) -> String {
        let mut command = self.start(args);
        command.ends(args[0]).await;
        let mut out = String::new();
        command.0.stdout.take().unwrap().read_to_string(&mut out).unwrap();
        out
    }

    /// The daemon, once it takes commands. Before that, one would start a node of its own.
    async fn daemon(&self) -> Running {
        let config = self.dir.path().join("node.toml");
        let daemon = self.start(&["daemon", "--config", config.to_str().unwrap()]);
        let deadline = tokio::time::Instant::now() + COMMAND_LIMIT;
        loop {
            let mut status = self.start(&["status"]);
            if status.0.wait().unwrap().success() {
                return daemon;
            }
            assert!(tokio::time::Instant::now() < deadline, "0.1.7's daemon didn't start");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Pairs `new` with it, by the link it shows, and gives its ID.
    async fn pair(&self, new: &TestDevice) -> DeviceId {
        let mut pairing = self.start(&["pair"]);
        let mut lines = pairing.lines();
        let link = printed(&mut lines, "0.1.7 shows a link", pairing_link).await;
        with_timeout("join", new.node.pairing_join(&link)).await.expect("0.1.7 pairs with this version");
        pairing.ends("pair").await;
        new.node.paired_devices().unwrap().pop().expect("paired").id
    }
}

async fn wait_offline(dev: &mut TestDevice, peer: DeviceId) {
    wait_for(dev, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => Some(()),
        _ => None,
    })
    .await
}

/// Waits for a file from the other device and gives what's in it.
async fn received(dev: &mut TestDevice) -> Vec<u8> {
    let paths = wait_for(dev, "a file from 0.1.7", |e| match e {
        NodeEvent::Transfer(t) if t.direction == Direction::Incoming => saved(t),
        _ => None,
    })
    .await;
    std::fs::read(&paths[0]).unwrap()
}

/// Files and text both ways, then again after each side restarted, and files that changed
/// while the old one was away: one that hadn't begun, and one it already had a part of,
/// which begins anew under another ID there (0.1.7 never saw that done).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the 0.1.7 program in NECTARLINK_0_1_7, and NECTARLINK_LOOPBACK_ONLY=0 as it isn't on loopback"]
async fn files_and_text_go_both_ways_with_0_1_7_also_after_restarts() {
    let old = Old::new(&[]);
    let mut running = old.daemon().await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let server = old.pair(&phone).await;
    wait_online(&mut phone, server).await;

    let src = tempfile::tempdir().unwrap();
    let from_new = data(3 * 1024 * 1024 + 17, 17);
    let file = outgoing(src.path(), "from the new one.bin", &from_new);
    let id = phone.node.send_files(server, vec![file]).await.unwrap();
    wait_transfer(&mut phone, &id, "sent to 0.1.7", saved).await;
    assert!(
        std::fs::read(old.inbox().join("from the new one.bin")).unwrap() == from_new,
        "0.1.7 has it whole"
    );

    let from_old = data(2 * 1024 * 1024 + 5, 7);
    let path = src.path().join("from the old one.bin");
    std::fs::write(&path, &from_old).unwrap();
    old.run(&["send", "Pixel", path.to_str().unwrap()]).await;
    assert!(received(&mut phone).await == from_old, "this version has it whole");

    with_timeout("text to 0.1.7", phone.node.send_clipboard(server, "new to old ✓".into())).await.unwrap();
    let clips = std::fs::read_to_string(old.inbox().join("clipboard.txt")).unwrap();
    assert!(clips.contains("new to old ✓"), "{clips}");
    old.run(&["clip", "Pixel", "old to new ✓"]).await;
    assert_eq!(phone.platform.clipboard.lock().unwrap().last().map(String::as_str), Some("old to new ✓"));

    // Part of this one is over there when the old one goes away.
    let begun = outgoing(src.path(), "begun.bin", &data(96 * 1024 * 1024, 3));
    let begun_id = phone.node.send_files(server, vec![begun]).await.unwrap();
    // Paused as soon as it runs: an optimized build could send it all before a first progress report.
    wait_transfer(&mut phone, &begun_id, "sending", |t| (t.state == TransferState::Running).then_some(()))
        .await;
    phone.node.pause_transfer(&begun_id);
    wait_transfer(&mut phone, &begun_id, "paused", |t| (t.state == TransferState::Paused).then_some(()))
        .await;
    old.run(&["stop"]).await;
    running.ends("daemon").await;
    wait_offline(&mut phone, server).await;
    phone.node.resume_transfer(&begun_id);
    wait_transfer(&mut phone, &begun_id, "waiting", |t| (t.state == TransferState::Waiting).then_some(()))
        .await;

    // This one hasn't begun. Both are saved again before the old one is back.
    let queued = outgoing(src.path(), "queued.txt", b"as it was");
    let queued_id = phone.node.send_files(server, vec![queued]).await.unwrap();
    let begun_now = data(1024 * 1024 + 9, 11);
    std::fs::write(src.path().join("begun.bin"), &begun_now).unwrap();
    std::fs::write(src.path().join("queued.txt"), b"as it is by now").unwrap();

    let running = old.daemon().await;
    let (mut begun_there, mut queued_there) = (false, false);
    while !begun_there || !queued_there {
        let t = wait_for(&mut phone, "both files on their way again", |e| match e {
            NodeEvent::Transfer(t) if t.direction == Direction::Outgoing => Some(t.clone()),
            _ => None,
        })
        .await;
        match &t.state {
            TransferState::Cancelled => panic!("nobody cancelled {:?}", t.names),
            TransferState::Failed(why) => panic!("{:?} failed: {why:?}", t.names),
            TransferState::Done { .. } if t.id == queued_id => queued_there = true,
            TransferState::Done { .. } => {
                assert_eq!(t.id, begun_id, "here it's still the same send");
                begun_there = true;
            }
            _ => {}
        }
    }
    assert!(std::fs::read(old.inbox().join("begun.bin")).unwrap() == begun_now, "0.1.7 has the new contents");
    assert_eq!(std::fs::read(old.inbox().join("queued.txt")).unwrap(), b"as it is by now");
    let mut names: Vec<String> = std::fs::read_dir(old.inbox())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    assert_eq!(names, ["begun.bin", "clipboard.txt", "from the new one.bin", "queued.txt"], "nothing twice");

    // Now this version restarts.
    phone.node.shutdown().await;
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    wait_online_after_start(&mut phone, server).await;
    with_timeout("ring", phone.node.ring(server, true)).await.expect("0.1.7 answers");
    old.run(&["send", "Pixel", path.to_str().unwrap()]).await;
    assert!(received(&mut phone).await == from_old, "whole after the restart too");
    old.run(&["clip", "Pixel", "still there"]).await;
    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["still there"]);
    let listed = old.run(&["devices"]).await;
    assert!(listed.contains("Pixel") && listed.contains("online"), "what 0.1.7 lists: {listed}");
    drop(running);
}

/// A phone call that rings and ends during an app's call. 0.1.7 keeps one call and takes the
/// app's as over with the phone's, so it has to hear of the app's again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the 0.1.7 program in NECTARLINK_0_1_7, and NECTARLINK_LOOPBACK_ONLY=0 as it isn't on loopback"]
async fn a_0_1_7_pc_hears_that_the_apps_call_goes_on() {
    use nectarlink_core::CallState;

    let old = Old::new(&["--name", "Old PC", "--no-lan"]);
    let phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_STATE]).await;
    old.pair(&phone).await;
    // `pair` stays for the first connection only.
    let mut pc_shows = old.start(&["calls"]);
    let mut lines = pc_shows.lines();
    let in_app = CallState {
        id: "app:1".into(),
        state: "active".into(),
        incoming: true,
        number: None,
        name: Some("Sam".into()),
        photo: None,
        missed: false,
        since: Some(1),
        controls: None,
        app: Some("WhatsApp".into()),
        quiet: None,
        silenced: false,
    };
    let own = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        name: Some("Ada".into()),
        since: None,
        app: None,
        ..in_app.clone()
    };
    let call_shown = |line: &str| line.strip_prefix("Pixel: incoming call ").map(str::to_owned);
    // Said again until it's shown: it isn't sent before 0.1.7 is connected and takes calls.
    let deadline = tokio::time::Instant::now() + COMMAND_LIMIT;
    loop {
        phone.node.call_changed(in_app.clone()).await.unwrap();
        let shown = async {
            while let Some(line) = lines.recv().await {
                if let Some(shown) = call_shown(&line) {
                    return shown;
                }
            }
            panic!("0.1.7 ended before it showed a call");
        };
        if let Ok(shown) = tokio::time::timeout(Duration::from_millis(500), shown).await {
            assert!(shown.starts_with("app:1 active"), "{shown}");
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "0.1.7 never showed the app's call");
    }

    for call in [own.clone(), CallState { state: "ended".into(), missed: true, ..own }] {
        phone.node.call_changed(call).await.unwrap();
    }
    // The app's call may come a few times from above.
    printed(&mut lines, "the phone's call", |line| {
        call_shown(line).filter(|shown| shown.starts_with("c1 ringing"))
    })
    .await;
    for expected in ["c1 ended", "app:1 active"] {
        let shown = printed(&mut lines, expected, call_shown).await;
        assert!(shown.starts_with(expected), "0.1.7 shows {shown:?}, not {expected:?}");
    }
}

/// The largest messages a 0.1.7 phone's command line can send: a folder too full for one
/// frame, so its first page fills it as far as 0.1.7 does. A frame that size is weighed
/// before it's read, and an honest one has to pass.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the 0.1.7 program in NECTARLINK_0_1_7, and NECTARLINK_LOOPBACK_ONLY=0 as it isn't on loopback"]
async fn the_large_answers_of_a_0_1_7_phone_are_taken() {
    const FILES: usize = 12_000;

    let old = Old::new(&["--name", "Old phone", "--no-lan", "--as-phone"]);
    let root = old.dir.path().join("storage");
    let full = root.join("Full");
    std::fs::create_dir_all(&full).unwrap();
    for i in 0..FILES {
        std::fs::write(
            full.join(format!("A picture with quite a long name, as cameras give them {i:05}.jpg")),
            b"",
        )
        .unwrap();
    }
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = old.pair(&pc).await;
    pc.node.set_device_toggle(phone, "storage", true).unwrap();
    // Off on a phone until its owner turns it on.
    old.run(&["toggle", "Desktop", "storage", "on"]).await;

    let _shares = old.start(&["--storage-root", root.to_str().unwrap(), "demo", "--messages", "500"]);
    // Refused until it's connected and says what it shares.
    let deadline = tokio::time::Instant::now() + COMMAND_LIMIT;
    let folder = loop {
        match with_timeout("list the full folder", pc.node.storage_list(phone, "Full")).await {
            Ok(folder) => break folder,
            Err(e) => assert!(tokio::time::Instant::now() < deadline, "the full folder: {e:?}"),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert_eq!(folder.len(), FILES);
    let threads = with_timeout("conversations", pc.node.sms_threads(phone, 100)).await.unwrap();
    let sam = threads.iter().find(|t| t.names == ["Sam Rivera"]).expect("the demo's long conversation");
    let messages = with_timeout("messages", pc.node.sms_messages(phone, sam.id.clone(), None, 100)).await;
    assert_eq!(messages.unwrap().len(), 100);
    // It only lists its latest, and would answer with those again: it isn't asked for more.
    let before = nectarlink_core::SmsPlace { date: sam.date, id: sam.id.clone() };
    let older = with_timeout("older", pc.node.sms_threads_before(phone, before, 60)).await;
    assert!(matches!(older, Err(nectarlink_core::Error::Unsupported)), "{older:?}");
    let found = with_timeout("search", pc.node.sms_search(phone, "the".into(), None, 60)).await;
    assert!(matches!(found, Err(nectarlink_core::Error::Unsupported)), "{found:?}");
}
