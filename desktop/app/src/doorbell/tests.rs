// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The service's comings and goings with a pretend Bluetooth.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use super::*;

const PHONE: DeviceId = DeviceId([5; 32]);
const OTHER: DeviceId = DeviceId([6; 32]);
const WITHIN: Duration = Duration::from_secs(10);

/// The PC's Bluetooth, and what the core knows.
#[derive(Default)]
struct World {
    cant: Mutex<Option<CantServe>>,
    broken: AtomicBool,
    /// Services running, and started ever.
    runs: AtomicUsize,
    starts: AtomicUsize,
    found: AtomicBool,
    rung: Mutex<Vec<(String, Vec<u8>)>>,
    set: Mutex<Vec<DeviceId>>,
    /// Bluetooth takes a ring and never comes back, until this is false again.
    hangs: AtomicBool,
    /// The same for the rings of the first service alone.
    hangs_first: AtomicBool,
    /// The iPhones the core heard can be rung, and whether that was so.
    ready: Mutex<Vec<(DeviceId, bool)>>,
    /// The way back into the app, to look.
    doorbells: Mutex<std::sync::Weak<Doorbells>>,
    /// It has nobody who listens.
    deaf: AtomicBool,
    /// Rings the core heard never went out.
    missed: Mutex<Vec<DeviceId>>,
    /// How often the user was shown a question.
    shown: AtomicUsize,
}

/// What a system call does that waits for an answer, as D-Bus does: it can't
/// be made where async code runs.
fn waits() {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {});
}

/// With which service of all it is.
struct TestBell(Arc<World>, usize);

impl Bell for TestBell {
    fn show(&self, on: bool) {
        self.0.found.store(on, SeqCst);
    }

    fn ring(&self, to: &str, ring: &[u8]) -> bool {
        waits();
        let hangs = if self.1 == 0 { &self.0.hangs_first } else { &self.0.hangs };
        while hangs.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.0.rung.lock().unwrap().push((to.to_owned(), ring.to_vec()));
        !self.0.deaf.load(SeqCst)
    }

    fn works(&self) -> bool {
        waits();
        !self.0.broken.load(SeqCst)
    }
}

impl Drop for TestBell {
    fn drop(&mut self) {
        self.0.found.store(false, SeqCst);
        self.0.runs.fetch_sub(1, SeqCst);
    }
}

struct TestKeys(Arc<World>);

impl Keys for TestKeys {
    /// The first byte says who.
    fn whose(&self, hello: &[u8]) -> Option<DeviceId> {
        let phone = [PHONE, OTHER].into_iter().find(|p| p.0[0] == hello[0])?;
        let mut set = self.0.set.lock().unwrap();
        if !set.contains(&phone) {
            set.push(phone);
        }
        Some(phone)
    }

    fn any(&self) -> bool {
        !self.0.set.lock().unwrap().is_empty()
    }

    fn ready(&self, phone: &DeviceId) {
        let doorbells = self.0.doorbells.lock().unwrap().upgrade();
        let there = doorbells.is_some_and(|d| d.now().here.contains_key(phone));
        self.0.ready.lock().unwrap().push((*phone, there));
    }

    fn missed(&self, phone: &DeviceId) {
        self.0.missed.lock().unwrap().push(*phone);
    }
}

struct Test {
    world: Arc<World>,
    doorbells: Arc<Doorbells>,
}

impl Test {
    fn new(world: World) -> Test {
        let world = Arc::new(world);
        let on = world.clone();
        let serve: Serve = Box::new(move |_| {
            waits();
            if let Some(e) = on.cant.lock().unwrap().clone() {
                return Err(e);
            }
            on.runs.fetch_add(1, SeqCst);
            let which = on.starts.fetch_add(1, SeqCst);
            on.broken.store(false, SeqCst);
            Ok(Box::new(TestBell(on.clone(), which)) as Box<dyn Bell>)
        });
        let keys = Box::new(TestKeys(world.clone()));
        let seen = world.clone();
        let asks = Box::new(move || {
            seen.shown.fetch_add(1, SeqCst);
        });
        let doorbells = Doorbells::new(keys, Box::new(|| {}), asks, serve).unwrap();
        *world.doorbells.lock().unwrap() = Arc::downgrade(&doorbells);
        Test { world, doorbells }
    }

    fn hand(&self) -> Hand {
        Hand(self.doorbells.clone())
    }

    fn eventually(&self, what: &str, done: impl Fn(&World) -> bool) {
        let until = Instant::now() + WITHIN;
        while !done(&self.world) {
            assert!(Instant::now() < until, "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Test {
    /// Until the system has taken the last ring.
    fn until_free(&self) {
        self.eventually("the ring is out", |_| self.doorbells.now().ringing.is_none());
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        self.doorbells.job(Job::End);
    }
}

#[test]
fn nothing_runs_until_an_iphone_asks() {
    let t = Test::new(World::default());
    t.doorbells.job(Job::Look);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(t.world.starts.load(SeqCst), 0);
    assert!(!t.hand().ring(PHONE, [0; LEN]));

    assert_eq!(t.hand().show(PHONE), Ok(()));
    assert!(t.world.found.load(SeqCst), "it can be found");
    assert!(t.doorbells.hello("one", &[5]), "it's the one that asked");
    t.eventually("the core knows it can ring", |w| *w.ready.lock().unwrap() == [(PHONE, true)]);
    t.eventually("not found by others any more", |w| !w.found.load(SeqCst));
    assert_eq!((t.world.runs.load(SeqCst), t.world.starts.load(SeqCst)), (1, 1), "it goes on");

    // It ends with the last doorbell.
    t.world.set.lock().unwrap().clear();
    t.hand().forget(PHONE);
    t.eventually("the end", |w| w.runs.load(SeqCst) == 0);
}

#[test]
fn each_iphone_gets_its_own_ring_while_its_there() {
    let t = Test::new(World { set: Mutex::new(vec![PHONE, OTHER]), ..World::default() });
    t.eventually("the service", |w| w.runs.load(SeqCst) == 1);
    assert!(!t.world.found.load(SeqCst));
    assert!(!t.hand().ring(PHONE, [1; LEN]), "it isn't there");
    assert!(t.doorbells.hello("one", &[5]) && t.doorbells.hello("two", &[6]));
    assert!(!t.doorbells.hello("three", &[7]), "nobody this PC knows");
    let rung = |n: usize| t.eventually("a ring", |w| w.rung.lock().unwrap().len() == n);
    assert!(t.hand().ring(PHONE, [1; LEN]));
    rung(1);
    t.until_free();
    assert!(t.hand().ring(OTHER, [2; LEN]));
    rung(2);
    t.until_free();
    // Bluetooth has the first one back under another name.
    assert!(t.doorbells.hello("four", &[5]));
    t.doorbells.gone("one");
    assert!(t.hand().ring(PHONE, [3; LEN]));
    rung(3);
    t.until_free();
    t.doorbells.gone("four");
    assert!(!t.hand().ring(PHONE, [4; LEN]));
    let rung = t.world.rung.lock().unwrap().clone();
    let rung: Vec<(&str, u8)> = rung.iter().map(|(to, ring)| (to.as_str(), ring[0])).collect();
    assert_eq!(rung, [("one", 1), ("two", 2), ("four", 3)]);
}

#[test]
fn it_comes_back_with_bluetooth() {
    let t = Test::new(World { set: Mutex::new(vec![PHONE]), ..World::default() });
    t.eventually("the service", |w| w.runs.load(SeqCst) == 1);
    assert!(t.doorbells.hello("one", &[5]));
    *t.world.cant.lock().unwrap() = Some(CantServe::Off);
    t.world.broken.store(true, SeqCst);
    t.doorbells.job(Job::Look);
    t.eventually("its end", |w| w.runs.load(SeqCst) == 0);
    assert!(t.doorbells.now().here.is_empty());
    assert_eq!(t.hand().show(OTHER), Err(NoBluetooth::Off));
    *t.world.cant.lock().unwrap() = Some(CantServe::Failed("x".into()));
    assert_eq!(t.hand().show(OTHER), Err(NoBluetooth::Missing));
    *t.world.cant.lock().unwrap() = None;
    t.doorbells.job(Job::Look);
    t.eventually("the service again", |w| w.runs.load(SeqCst) == 1);
}

/// A number is only asked about while an iPhone is being set up here.
#[test]
fn pairing_asks_the_user_during_setup_only() {
    let t = Test::new(World { set: Mutex::new(vec![OTHER]), ..World::default() });
    assert!(!t.doorbells.may_pair("000042"));
    assert_eq!(t.hand().show(PHONE), Ok(()));
    assert!(!t.doorbells.may_pair(""), "without a number it could be anyone's");
    assert!(t.doorbells.now().question.is_none());
    assert_eq!(t.world.shown.load(SeqCst), 0, "no window comes up for those");
    for same in [true, false] {
        let asked = {
            let doorbells = t.doorbells.clone();
            std::thread::spawn(move || doorbells.may_pair("000042"))
        };
        let until = Instant::now() + WITHIN;
        while t.doorbells.now().question.as_ref().is_none_or(|q| q.code != "000042") {
            assert!(Instant::now() < until, "nobody was asked");
            std::thread::sleep(Duration::from_millis(5));
        }
        t.doorbells.answer(same);
        assert_eq!(asked.join().unwrap(), same);
        assert!(t.doorbells.now().question.is_none());
    }
    assert_eq!(t.world.shown.load(SeqCst), 2, "each brings the window up");
}

/// The iPhone gave up while its number was on screen: that goes, and a yes that
/// comes too late counts for nothing.
#[test]
fn a_question_goes_when_the_system_stops_asking() {
    let t = Test::new(World::default());
    assert_eq!(t.hand().show(PHONE), Ok(()));
    let asked = {
        let doorbells = t.doorbells.clone();
        std::thread::spawn(move || doorbells.may_pair("000042"))
    };
    t.eventually("the question", |_| t.doorbells.now().question.is_some());
    let stopped = Instant::now();
    t.doorbells.stopped_pairing();
    assert!(t.doorbells.now().question.is_none());
    t.doorbells.answer(true);
    assert!(!asked.join().unwrap());
    assert!(stopped.elapsed() < Duration::from_secs(5), "not when its time is up");
    assert!(t.doorbells.now().setting_up.is_some(), "the iPhone can try again");
}

/// The core rings from its async code, where waiting for a system call ends the
/// app. A Bluetooth that hangs holds up neither the core nor the next service.
#[tokio::test]
async fn a_ring_waits_for_nothing() {
    let t = Test::new(World { set: Mutex::new(vec![PHONE]), ..World::default() });
    t.eventually("the service", |w| w.runs.load(SeqCst) == 1);
    assert!(t.doorbells.hello("one", &[5]));
    t.world.hangs_first.store(true, SeqCst);
    t.world.hangs.store(true, SeqCst);
    let asked = Instant::now();
    assert!(t.hand().ring(PHONE, [1; LEN]));
    for _ in 0..3 {
        assert!(!t.hand().ring(PHONE, [2; LEN]), "one at a time");
    }
    assert!(asked.elapsed() < Duration::from_secs(2));
    // Bluetooth is off and on again meanwhile.
    t.world.broken.store(true, SeqCst);
    t.doorbells.job(Job::Look);
    t.eventually("a new service", |w| w.starts.load(SeqCst) == 2);
    t.eventually("nobody waits for that ring", |w| *w.missed.lock().unwrap() == [PHONE]);
    // The iPhone is back under the same name, and rung again.
    t.eventually("it's there", |_| t.doorbells.now().bell.is_some() && t.doorbells.hello("one", &[5]));
    assert!(t.hand().ring(PHONE, [3; LEN]));
    // Now the first one fails. That says nothing about the new service.
    t.world.deaf.store(true, SeqCst);
    t.world.hangs_first.store(false, SeqCst);
    t.eventually("the late one is back", |w| w.rung.lock().unwrap().len() == 1);
    std::thread::sleep(Duration::from_millis(100));
    assert!(t.doorbells.now().here.contains_key(&PHONE), "still there");
    assert_eq!(t.doorbells.now().ringing, Some(PHONE), "the new ring is still out");
    assert_eq!(t.world.missed.lock().unwrap().len(), 1);
    t.world.deaf.store(false, SeqCst);
    t.world.hangs.store(false, SeqCst);
    t.until_free();
    let rung = t.world.rung.lock().unwrap().iter().map(|(_, ring)| ring[0]).collect::<Vec<_>>();
    assert_eq!(rung, [1, 3]);
    assert!(t.doorbells.now().here.contains_key(&PHONE));
}

/// Bluetooth goes in the middle of everything: nothing hangs, nothing is left
/// on screen, and nobody counts as there.
#[test]
fn bluetooth_that_goes_away_takes_everything_with_it() {
    let t = Test::new(World { set: Mutex::new(vec![OTHER]), ..World::default() });
    assert_eq!(t.hand().show(PHONE), Ok(()));
    let asked = {
        let doorbells = t.doorbells.clone();
        std::thread::spawn(move || doorbells.may_pair("000042"))
    };
    t.eventually("the question", |_| t.doorbells.now().question.is_some());
    *t.world.cant.lock().unwrap() = Some(CantServe::Missing);
    t.world.broken.store(true, SeqCst);
    let gone = Instant::now();
    t.doorbells.job(Job::Look);
    assert!(!asked.join().unwrap(), "nobody said yes");
    assert!(gone.elapsed() < Duration::from_secs(5), "not when its time is up");
    t.eventually("the end", |w| w.runs.load(SeqCst) == 0);
    assert!(t.doorbells.now().question.is_none());
    assert!(!t.hand().ring(PHONE, [1; LEN]));
    assert_eq!(t.hand().show(PHONE), Err(NoBluetooth::Missing));
}

/// Bluetooth says that nobody listens: the iPhone isn't there then.
#[test]
fn an_iphone_that_doesnt_listen_isnt_there() {
    let t = Test::new(World { set: Mutex::new(vec![PHONE]), ..World::default() });
    t.eventually("the service", |w| w.runs.load(SeqCst) == 1);
    assert!(t.doorbells.hello("one", &[5]));
    t.world.deaf.store(true, SeqCst);
    assert!(t.hand().ring(PHONE, [1; LEN]));
    t.eventually("it's gone", |_| t.doorbells.now().here.is_empty());
    t.eventually("the core knows", |w| *w.missed.lock().unwrap() == [PHONE]);
}

/// The iPhone gave up in the middle of its setup, or was unpaired: the PC can't
/// be found any more, and one that sets it up meanwhile still can.
#[test]
fn a_setup_that_ends_early_ends_here_too() {
    let t = Test::new(World { set: Mutex::new(vec![OTHER]), ..World::default() });
    assert_eq!(t.hand().show(PHONE), Ok(()));
    let asked = {
        let doorbells = t.doorbells.clone();
        std::thread::spawn(move || doorbells.may_pair("000042"))
    };
    t.eventually("the question", |_| t.doorbells.now().question.is_some());
    t.hand().forget(OTHER);
    assert!(t.doorbells.now().setting_up.is_some(), "that was another one");
    t.hand().forget(PHONE);
    assert!(!asked.join().unwrap());
    t.eventually("nobody finds it", |w| !w.found.load(SeqCst));
    assert!(t.doorbells.now().setting_up.is_none());
}
