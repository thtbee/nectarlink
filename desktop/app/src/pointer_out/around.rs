// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where the devices around the monitors are, and the edges that send the mouse
//! over to them.

use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU32, Ordering},
};

use super::lock;
use crate::pointer_flow::{Edges, Place};

pub(super) struct Around {
    places: Mutex<Vec<Place>>,
    /// Worked out from them; `None` until the first time.
    edges: Mutex<Option<Arc<Edges>>>,
    /// Counts their changes, for the hook to know its copy is old.
    changes: AtomicU32,
    /// Who works them out. The system can take seconds to say where the
    /// monitors are, and nothing that others wait for is locked meanwhile.
    turn: Mutex<()>,
}

impl Around {
    pub(super) const fn new() -> Self {
        Around {
            places: Mutex::new(Vec::new()),
            edges: Mutex::new(None),
            changes: AtomicU32::new(0),
            turn: Mutex::new(()),
        }
    }

    pub(super) fn places(&self) -> MutexGuard<'_, Vec<Place>> {
        lock(&self.places)
    }

    /// Whether these are news.
    pub(super) fn set(&self, places: Vec<Place>) -> bool {
        let mut current = self.places();
        let news = *current != places;
        *current = places;
        news
    }

    pub(super) fn edges(&self) -> Arc<Edges> {
        lock(&self.edges).clone().unwrap_or_default()
    }

    pub(super) fn changes(&self) -> u32 {
        self.changes.load(Ordering::Acquire)
    }

    /// The next ones are news, the same or not.
    pub(super) fn forget_edges(&self) {
        *lock(&self.edges) = None;
    }

    /// Works the edges out again with `read`, which may take its time, and
    /// hands them to `tell` if they're news. Then `act` hears whether there are
    /// any. One at a time, each with the places as they are when it's its turn:
    /// after a change of them the last one to finish has it.
    pub(super) fn work_out(
        &self,
        read: impl FnOnce(&[Place]) -> Edges,
        tell: impl FnOnce(Arc<Edges>),
        act: impl FnOnce(bool),
    ) {
        let _turn = lock(&self.turn);
        let places = self.places().clone();
        let now = read(&places);
        let any = !now.list.is_empty();
        let news = {
            let mut edges = lock(&self.edges);
            (edges.as_deref() != Some(&now)).then(|| {
                let now = Arc::new(now);
                *edges = Some(now.clone());
                self.changes.fetch_add(1, Ordering::Release);
                now
            })
        };
        if let Some(now) = news {
            tell(now);
        }
        act(any);
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, thread, time::Duration};

    use nectarlink_core::DeviceId;

    use super::*;
    use crate::pointer_flow::{Bounds, Monitor, Side};

    const PHONE: DeviceId = DeviceId([1; 32]);

    fn at(side: Side) -> Vec<Place> {
        vec![Place { device: PHONE, side, monitor: None, on: true }]
    }

    fn edges(places: &[Place]) -> Edges {
        let bounds = Bounds { left: 0, top: 0, right: 1920, bottom: 1080 };
        let (id, name) = (String::from("m"), String::new());
        let monitor = Monitor { id, name, number: 1, bounds, dpi: 96, main: true, left_out: false };
        Edges::of(places, &[monitor], |_| true)
    }

    /// Every event of the app waits for who asks these: a phone that's gone
    /// gives the mouse back however long Windows takes to say its monitors.
    #[test]
    fn nobody_waits_while_the_system_is_asked() {
        static AROUND: Around = Around::new();
        assert!(AROUND.set(at(Side::Left)));
        let ((asked, is_asked), (go_on, goes_on)) = (mpsc::channel(), mpsc::channel::<()>());
        let slow = thread::spawn(move || {
            AROUND.work_out(
                |places| {
                    asked.send(()).unwrap();
                    goes_on.recv().unwrap();
                    edges(places)
                },
                |_| (),
                |_| (),
            );
        });
        is_asked.recv().unwrap();
        let (done, is_done) = mpsc::channel();
        thread::spawn(move || {
            let there = AROUND.places().iter().any(|place| place.device == PHONE);
            let _ = done.send(there && AROUND.set(at(Side::Right)) && AROUND.edges().list.is_empty());
        });
        assert_eq!(is_done.recv_timeout(Duration::from_secs(10)), Ok(true));

        // The change made meanwhile has the last word: its own turn comes after.
        let last = thread::spawn(|| AROUND.work_out(edges, |_| (), |any| assert!(any)));
        go_on.send(()).unwrap();
        slow.join().unwrap();
        last.join().unwrap();
        assert_eq!(AROUND.edges().list[0].side, Side::Right);
    }

    #[test]
    fn edges_are_told_once_and_again_when_forgotten() {
        let around = Around::new();
        assert!(around.set(at(Side::Left)) && !around.set(at(Side::Left)));
        let told = || {
            let mut told = false;
            around.work_out(edges, |_| told = true, |_| ());
            told
        };
        assert!(told() && !told());
        let changes = around.changes();
        around.forget_edges();
        assert!(told(), "a new flow hears of them");
        assert_ne!(around.changes(), changes);
    }
}
