// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `iphone-test.exe doorbell`: does Windows ask about pairing again and again when a
//! phone nobody knows wants it (docs/technical/iphone-doorbell.md, check 13)?
//!
//! It keeps the doorbell's service up as NectarLink does, and says what it sees of who
//! comes. Windows tells no program about its own questions, so a person counts those.
//! It knows no iPhone and no key, so every hello is turned away. Devices get a number
//! each; nothing else about them is shown, and nothing is written to a file.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use nectarlink_iphone_radio::doorbell::{Bell, CantServe, Desk, Ids};

/// The service and its two characteristics (docs/protocol/doorbell.md).
pub const IDS: Ids = Ids {
    service: "897a1ec5-cd77-489f-bd2e-103751a0e779",
    ring: "8785472e-418d-4a40-9b58-fb6b884b0af1",
    hello: "345adffc-753d-4349-9086-27e32313c8e3",
};

/// The longest it runs, in minutes, and how long it does by itself.
const MOST_MINUTES: u64 = 10;
/// With `hide`, how long the PC can be found first.
const FOUND_FOR: Duration = Duration::from_secs(60);
/// How often it looks whether Bluetooth still has the service.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How soon Ctrl+C counts.
const TICK: Duration = Duration::from_millis(100);

/// What the command line asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The usual window.
    Window,
    Doorbell(Plan),
    /// Something else: say how it goes, and do nothing.
    Usage,
}

/// How long the service is up, and until when the PC can be found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub lasts: Duration,
    pub found_for: Duration,
}

pub const USAGE: &str = "\
iphone-test.exe                        the usual window
iphone-test.exe doorbell               the doorbell's service, for 10 minutes
iphone-test.exe doorbell 5             for 5 minutes (1 to 10)
iphone-test.exe doorbell hide          the PC can be found for the first minute only";

pub fn asked(args: impl IntoIterator<Item = String>) -> Asked {
    let mut args = args.into_iter();
    match args.next().as_deref() {
        None => return Asked::Window,
        Some("doorbell") => {}
        Some(_) => return Asked::Usage,
    }
    let (mut minutes, mut hides) = (MOST_MINUTES, false);
    for arg in args {
        match (arg.as_str(), arg.parse()) {
            ("hide", _) => hides = true,
            (_, Ok(n)) if (1..=MOST_MINUTES).contains(&n) => minutes = n,
            _ => return Asked::Usage,
        }
    }
    let lasts = Duration::from_secs(minutes * 60);
    Asked::Doorbell(Plan { lasts, found_for: if hides { FOUND_FOR } else { lasts } })
}

/// Something a device did, by what the system calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Did {
    Connected(String),
    Left(String),
    Listens(String),
    StoppedListening(String),
    /// Wrote so many bytes as its hello.
    Hello(String, usize),
}

/// A number for each device, in the order they come.
#[derive(Debug, Default)]
struct Numbers(HashMap<String, usize>);

impl Numbers {
    fn of(&mut self, device: &str) -> usize {
        let next = self.0.len() + 1;
        // The system writes the same one in capitals here and in small letters there.
        *self.0.entry(device.to_lowercase()).or_insert(next)
    }

    fn line(&mut self, did: &Did) -> String {
        match did {
            Did::Connected(from) => format!("device {} connected", self.of(from)),
            Did::Left(from) => format!("device {} is gone", self.of(from)),
            Did::Listens(from) => format!("device {} listens for rings, so it is paired", self.of(from)),
            Did::StoppedListening(from) => format!("device {} stopped listening", self.of(from)),
            Did::Hello(from, bytes) => {
                format!("device {} said hello with {bytes} bytes, and was turned away", self.of(from))
            }
        }
    }
}

/// Hears what comes to the service.
#[derive(Debug)]
pub struct Visitors(pub Sender<Did>);

impl Visitors {
    fn did(&self, what: Did) {
        let _ = self.0.send(what);
    }
}

impl Desk for Visitors {
    fn hello(&self, from: &str, hello: &[u8]) -> bool {
        self.did(Did::Hello(from.to_owned(), hello.len()));
        false
    }

    fn listens(&self, from: &str) {
        self.did(Did::Listens(from.to_owned()));
    }

    fn gone(&self, from: &str) {
        self.did(Did::StoppedListening(from.to_owned()));
    }

    fn may_pair(&self, _code: &str) -> bool {
        false
    }

    fn stopped_pairing(&self) {}
}

/// Why it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    TimeUp,
    Stopped,
    /// Bluetooth went off, or started anew.
    BluetoothGone,
}

fn clock(since: Duration) -> String {
    format!("{:02}:{:02}", since.as_secs() / 60, since.as_secs() % 60)
}

/// Keeps the service up as `plan` says, or until `stop`, and says what happens. The
/// service is gone when this returns.
pub fn keep_up(
    plan: Plan,
    serve: impl FnOnce(Arc<dyn Desk>) -> Result<Box<dyn Bell>, CantServe>,
    visitors: Visitors,
    came: &Receiver<Did>,
    stop: &AtomicBool,
    mut say: impl FnMut(&str),
) -> Result<Ended, CantServe> {
    let bell = serve(Arc::new(visitors))?;
    bell.show(true);
    let started = Instant::now();
    let mut say = |text: &str| say(&format!("{}  {text}", clock(started.elapsed())));
    say(&format!("the service is up, for {} minutes at most", plan.lasts.as_secs().div_ceil(60)));
    let (mut found, mut looked) = (true, started);
    let mut numbers = Numbers::default();
    let ended = loop {
        if stop.load(Ordering::SeqCst) {
            break Ended::Stopped;
        }
        if started.elapsed() >= plan.lasts {
            break Ended::TimeUp;
        }
        if found && started.elapsed() >= plan.found_for {
            found = false;
            bell.show(false);
            say("the PC can't be found any more, only connected to");
        }
        if looked.elapsed() >= LOOK_EVERY {
            looked = Instant::now();
            if !bell.works() {
                break Ended::BluetoothGone;
            }
        }
        match came.recv_timeout(TICK) {
            Ok(did) => say(&numbers.line(&did)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(TICK),
        }
    };
    drop(bell);
    say(match ended {
        Ended::TimeUp => "time is up, the service is gone",
        Ended::Stopped => "stopped, the service is gone",
        Ended::BluetoothGone => "Bluetooth was turned off or started anew, the service is gone",
    });
    Ok(ended)
}

/// What to say when there can't be a service.
pub fn describe(cant: &CantServe) -> String {
    match cant {
        CantServe::Missing => "This PC has no Bluetooth that phones can connect to.".into(),
        CantServe::Off => "Bluetooth is off. Turn it on and start this again.".into(),
        CantServe::Failed(why) => format!("Windows didn't take the service: {why}"),
    }
}

/// What the pairings Windows kept mean, by how many there were before and are now.
pub fn pairings(before: Option<usize>, now: Option<usize>) -> &'static str {
    match (before, now) {
        (Some(before), Some(now)) if now > before => {
            "Windows kept a new pairing. Remove the phone in Settings, Bluetooth & devices."
        }
        (Some(_), Some(_)) => "Windows kept no new pairing.",
        _ => "Look in Settings, Bluetooth & devices, whether the phone is there, and remove it.",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, mpsc::channel};

    use super::*;

    fn ask(line: &str) -> Asked {
        asked(line.split_whitespace().map(str::to_owned))
    }

    fn minutes(lasts: u64, found_for: u64) -> Asked {
        let of = |minutes| Duration::from_secs(minutes * 60);
        Asked::Doorbell(Plan { lasts: of(lasts), found_for: of(found_for) })
    }

    #[test]
    fn nothing_is_served_unless_asked_for() {
        assert_eq!(ask(""), Asked::Window);
        assert_eq!(ask("doorbell"), minutes(10, 10));
        assert_eq!(ask("doorbell 3"), minutes(3, 3));
        assert_eq!(ask("doorbell hide 5"), minutes(5, 1));
        for wrong in ["bell", "doorbell 0", "doorbell 11", "doorbell -1", "doorbell now", "--help"] {
            assert_eq!(ask(wrong), Asked::Usage, "{wrong}");
        }
    }

    #[test]
    fn the_ids_are_the_protocols() {
        let page = include_str!("../../../docs/protocol/doorbell.md");
        for (what, id) in [("Service", IDS.service), ("Ring", IDS.ring), ("Hello", IDS.hello)] {
            assert!(page.contains(&format!("| {what} | `{id}` |")), "{what}");
        }
    }

    #[derive(Default)]
    struct Air {
        shown: Mutex<Vec<bool>>,
        broken: AtomicBool,
        gone: AtomicBool,
    }

    struct PretendBell(Arc<Air>);

    impl Bell for PretendBell {
        fn show(&self, on: bool) {
            self.0.shown.lock().unwrap().push(on);
        }
        fn ring(&self, _: &str, _: &[u8]) -> bool {
            false
        }
        fn works(&self) -> bool {
            !self.0.broken.load(Ordering::SeqCst)
        }
    }

    impl Drop for PretendBell {
        fn drop(&mut self) {
            self.0.gone.store(true, Ordering::SeqCst);
        }
    }

    /// Runs it with a pretend Bluetooth, where `visits` happens first.
    fn run(plan: Plan, air: &Arc<Air>, stop: &AtomicBool, visits: impl FnOnce(&dyn Desk)) -> (Ended, String) {
        let (say, came) = channel();
        let mut said = String::new();
        let serve = |desk: Arc<dyn Desk>| {
            visits(&*desk);
            Ok(Box::new(PretendBell(air.clone())) as Box<dyn Bell>)
        };
        let ended = keep_up(plan, serve, Visitors(say), &came, stop, |line| {
            said.push_str(line);
            said.push('\n');
        });
        (ended.unwrap(), said)
    }

    const SHORT: Plan = Plan { lasts: Duration::from_millis(900), found_for: Duration::from_millis(400) };

    #[test]
    fn it_ends_by_itself_and_takes_the_service_away() {
        let air = Arc::new(Air::default());
        let (ended, said) = run(SHORT, &air, &AtomicBool::new(false), |_| {});
        assert_eq!(ended, Ended::TimeUp);
        assert!(air.gone.load(Ordering::SeqCst));
        assert_eq!(*air.shown.lock().unwrap(), [true, false], "found at first, then hidden");
        assert!(said.ends_with("time is up, the service is gone\n"), "{said}");
    }

    #[test]
    fn ctrl_c_ends_it_at_once() {
        let air = Arc::new(Air::default());
        let plan = Plan { lasts: Duration::from_secs(600), found_for: Duration::from_secs(600) };
        let started = Instant::now();
        let (ended, said) = run(plan, &air, &AtomicBool::new(true), |_| {});
        assert_eq!(ended, Ended::Stopped);
        assert!(air.gone.load(Ordering::SeqCst) && started.elapsed() < Duration::from_secs(2));
        assert!(said.contains("stopped, the service is gone"), "{said}");
    }

    #[test]
    fn it_ends_when_bluetooth_is_turned_off() {
        let air = Arc::new(Air::default());
        air.broken.store(true, Ordering::SeqCst);
        let plan = Plan { lasts: Duration::from_secs(60), found_for: Duration::from_secs(60) };
        let (ended, _) = run(plan, &air, &AtomicBool::new(false), |_| {});
        assert_eq!(ended, Ended::BluetoothGone);
        assert!(air.gone.load(Ordering::SeqCst));
    }

    #[test]
    fn each_device_is_a_number_and_nothing_else() {
        let phone = "BluetoothLE#BluetoothLE00:11:22:33:44:55-a4:83:e7:12:34:56";
        let other = "BluetoothLE#BluetoothLE00:11:22:33:44:55-0c:0c:0c:0c:0c:0c";
        let (_, said) = run(SHORT, &Arc::default(), &AtomicBool::new(false), |desk| {
            desk.listens(phone);
            desk.listens(other);
            assert!(!desk.hello(&phone.to_uppercase(), b"sixteen bytes ok"), "nobody is known");
            assert!(!desk.may_pair("123456"));
            desk.gone(phone);
        });
        let told: Vec<&str> =
            said.lines().filter_map(|line| line.split_once("  device ")).map(|l| l.1).collect();
        assert_eq!(
            told,
            [
                "1 listens for rings, so it is paired",
                "2 listens for rings, so it is paired",
                "1 said hello with 16 bytes, and was turned away",
                "1 stopped listening",
            ]
        );
        for secret in ["a4:83", "A4:83", "0c:0c", "00:11", "sixteen"] {
            assert!(!said.contains(secret), "{said}");
        }
        assert!(said.is_ascii(), "the console shows nothing else for sure");
    }

    #[test]
    fn why_theres_no_service_is_said() {
        let (say, came) = channel();
        let stop = AtomicBool::new(false);
        let cant = keep_up(SHORT, |_| Err(CantServe::Off), Visitors(say), &came, &stop, |_| {});
        assert_eq!(cant, Err(CantServe::Off));
        assert!(describe(&CantServe::Off).contains("Bluetooth is off"));
    }

    #[test]
    fn a_pairing_that_stays_is_told() {
        assert!(pairings(Some(3), Some(4)).starts_with("Windows kept a new pairing"));
        assert_eq!(pairings(Some(3), Some(3)), "Windows kept no new pairing.");
        assert!(pairings(None, Some(3)).starts_with("Look in Settings"));
    }
}
