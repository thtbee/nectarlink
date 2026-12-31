// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Folders of a phone that a program waits for inside its call to the system: in Explorer, in
//! Finder or in a folder mounted on Linux. The program hangs for that long, and on Linux the
//! rest of the mount with it, so it waits [`PROGRAM_WAITS`] at most. A big folder takes the phone
//! longer: then the reading goes on without it, and whoever looks next gets that list.

use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use nectarlink_core::{DeviceId, Error, Node, StorageFolder};
use tokio::sync::watch;

/// How long a program waits for a folder.
const PROGRAM_WAITS: Duration = Duration::from_secs(10);
/// How long a list nobody could wait for is there for the next looks.
const KEPT_FOR: Duration = Duration::from_secs(60);

type Read = Option<Result<Arc<StorageFolder>, Arc<Error>>>;

/// A folder as it was listed, and whether it changed since that began.
pub(crate) type Listed = (Arc<StorageFolder>, bool);

/// A folder being listed, or listed a moment ago.
struct Listing {
    id: u64,
    device: DeviceId,
    path: String,
    /// A program gave up waiting for it: the next ones wait for this one.
    slow: bool,
    changed: bool,
    read: watch::Receiver<Read>,
}

struct Listings {
    all: Mutex<Vec<Listing>>,
    next: AtomicU64,
}

static LISTINGS: Listings = Listings::new();

/// What's in `path` on the phone, for a program that waits. [`Error::Timeout`] once that was long
/// enough: a later look has it. `silent`: noted there that the phone answers, once it does.
pub(crate) async fn list_for_mount(
    node: &Node,
    device: DeviceId,
    path: &str,
    silent: Option<Arc<AtomicBool>>,
) -> Result<Listed, Arc<Error>> {
    let (node, folder) = (node.clone(), path.to_owned());
    let list = async move {
        let listed = node.storage_list_folder(device, folder).await;
        if let Some(silent) = silent.filter(|_| listed.is_ok()) {
            silent.store(false, Ordering::Relaxed);
        }
        listed
    };
    LISTINGS.get(device, path, list).await
}

/// The same as it is right now, before something is deleted: never a list from before.
pub(crate) async fn list_now(node: &Node, device: DeviceId, path: &str) -> Result<StorageFolder, Error> {
    tokio::time::timeout(PROGRAM_WAITS, node.storage_list_folder(device, path))
        .await
        .unwrap_or(Err(Error::Timeout))
}

/// The file or folder `path` on `device` changed: a list from before of it, of what's in it or of
/// the folder it's in isn't used again. `""` is for all of them.
pub(crate) fn listing_changed(device: DeviceId, path: &str) {
    LISTINGS.changed(device, path);
}

impl Listings {
    const fn new() -> Self {
        Self { all: Mutex::new(Vec::new()), next: AtomicU64::new(0) }
    }

    fn all(&self) -> MutexGuard<'_, Vec<Listing>> {
        self.all.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn get(
        &'static self,
        device: DeviceId,
        path: &str,
        list: impl Future<Output = Result<StorageFolder, Error>> + Send + 'static,
    ) -> Result<Listed, Arc<Error>> {
        let slow = {
            let all = self.all();
            let of_it = |l: &&Listing| l.slow && l.device == device && l.path == path;
            all.iter().find(of_it).map(|l| (l.id, l.read.clone()))
        };
        let (id, read) = slow.unwrap_or_else(|| self.begin(device, path, list));
        let Ok(read) = tokio::time::timeout(PROGRAM_WAITS, when_read(read)).await else {
            if let Some(listing) = self.all().iter_mut().find(|l| l.id == id) {
                listing.slow = true;
            }
            return Err(Arc::new(Error::Timeout));
        };
        let changed = self.taken(id, read.is_ok());
        read.map(|folder| (folder, changed))
    }

    fn begin(
        &'static self,
        device: DeviceId,
        path: &str,
        list: impl Future<Output = Result<StorageFolder, Error>> + Send + 'static,
    ) -> (u64, watch::Receiver<Read>) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (done, read) = watch::channel(None);
        self.all().push(Listing {
            id,
            device,
            path: path.to_owned(),
            slow: false,
            changed: false,
            read: read.clone(),
        });
        tokio::spawn(async move {
            let listed = list.await.map(Arc::new).map_err(Arc::new);
            let failed = listed.is_err();
            let _ = done.send(Some(listed));
            if !failed {
                tokio::time::sleep(KEPT_FOR).await;
            }
            self.all().retain(|l| l.id != id);
        });
        (id, read)
    }

    /// A program got the list `id`. Only one that's `good`, took long and still counts stays for
    /// the next. Whether the folder changed since it began.
    fn taken(&self, id: u64, good: bool) -> bool {
        let mut all = self.all();
        let Some(at) = all.iter().position(|l| l.id == id) else { return false };
        let changed = all[at].changed;
        if !good || changed || !all[at].slow {
            all.remove(at);
        }
        changed
    }

    fn changed(&self, device: DeviceId, path: &str) {
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        self.all().retain_mut(|l| {
            let of_it = l
                .path
                .strip_prefix(path)
                .is_some_and(|rest| path.is_empty() || rest.is_empty() || rest.starts_with('/'));
            if l.device != device || !(of_it || l.path == parent) {
                return true;
            }
            // One under way still goes to who waits for it.
            l.changed = true;
            l.read.borrow().is_none()
        });
    }
}

async fn when_read(mut read: watch::Receiver<Read>) -> Result<Arc<StorageFolder>, Arc<Error>> {
    loop {
        let now = read.borrow_and_update().clone();
        if let Some(listed) = now {
            return listed;
        }
        if read.changed().await.is_err() {
            return Err(Arc::new(Error::Internal("the folder wasn't listed".into())));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// A big folder: nobody waits longer than ten seconds, and it's read once.
    #[tokio::test(start_paused = true)]
    async fn a_slow_folder_is_there_for_the_next_look() {
        static LISTINGS: Listings = Listings::new();
        static READS: AtomicUsize = AtomicUsize::new(0);
        let phone = DeviceId([1; 32]);
        let look = |takes: u64| {
            LISTINGS.get(phone, "DCIM/Camera", async move {
                READS.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_secs(takes)).await;
                Ok(StorageFolder { entries: Vec::new(), complete: true, storage: None, space: None })
            })
        };
        let reads = || READS.load(Ordering::SeqCst);
        let start = tokio::time::Instant::now();
        for looks in 1..=2 {
            assert!(matches!(*look(25).await.unwrap_err(), Error::Timeout));
            assert_eq!(start.elapsed().as_secs(), 10 * looks, "no longer than that each");
        }
        assert!(!look(25).await.unwrap().1);
        assert_eq!((start.elapsed().as_secs(), reads()), (25, 1), "all three waited for one read");
        assert!(look(25).await.is_ok());
        assert_eq!((start.elapsed().as_secs(), reads()), (25, 1), "and it's there for a while");

        // It changed: read anew. While it's read, those who wait get it, and nobody after them.
        LISTINGS.changed(phone, "DCIM");
        assert!(look(15).await.is_err());
        assert_eq!(reads(), 2);
        LISTINGS.changed(phone, "DCIM/Camera");
        LISTINGS.changed(phone, "DCIM/Cam");
        assert!(look(15).await.unwrap().1, "and hear that it changed");
        assert!(look(1).await.is_ok());
        assert!(look(1).await.is_ok());
        assert_eq!(reads(), 4, "one that's quick is read each time");

        assert!(look(15).await.is_err());
        tokio::time::sleep(Duration::from_secs(70)).await;
        assert!(LISTINGS.all().is_empty(), "nobody came back for it");
    }

    #[tokio::test(start_paused = true)]
    async fn a_folder_that_cant_be_read_is_asked_for_again() {
        static LISTINGS: Listings = Listings::new();
        let look = |takes: u64| {
            LISTINGS.get(DeviceId([1; 32]), "Music", async move {
                tokio::time::sleep(Duration::from_secs(takes)).await;
                Err(Error::Denied)
            })
        };
        assert!(matches!(*look(1).await.unwrap_err(), Error::Denied));
        assert!(matches!(*look(12).await.unwrap_err(), Error::Timeout));
        assert!(matches!(*look(12).await.unwrap_err(), Error::Denied));
        assert!(LISTINGS.all().is_empty());
    }
}
