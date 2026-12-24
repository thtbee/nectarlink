// SPDX-License-Identifier: GPL-3.0-or-later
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
}

struct TestBell(Arc<World>);

impl Bell for TestBell {
    fn show(&self, on: bool) {
        self.0.found.store(on, SeqCst);
    }

    fn ring(&self, to: &str, ring: &[u8]) -> bool {
        self.0.rung.lock().unwrap().push((to.to_owned(), ring.to_vec()));
        true
    }

    fn works(&self) -> bool {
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
            if let Some(e) = on.cant.lock().unwrap().clone() {
                return Err(e);
            }
            on.runs.fetch_add(1, SeqCst);
            on.starts.fetch_add(1, SeqCst);
            on.broken.store(false, SeqCst);
            Ok(Box::new(TestBell(on.clone())) as Box<dyn Bell>)
        });
        let keys = Box::new(TestKeys(world.clone()));
        let doorbells = Doorbells::new(keys, Box::new(|| {}), serve).unwrap();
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
    assert!(t.hand().ring(PHONE, [1; LEN]) && t.hand().ring(OTHER, [2; LEN]));
    // Bluetooth has the first one back under another name.
    assert!(t.doorbells.hello("four", &[5]));
    t.doorbells.gone("one");
    assert!(t.hand().ring(PHONE, [3; LEN]));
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
}
