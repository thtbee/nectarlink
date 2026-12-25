// SPDX-License-Identifier: GPL-3.0-or-later
//! Protects the device key (and the other files sealed with the platform
//! `KeyProtector`) with a wrapping key kept in the desktop's Secret Service
//! (GNOME Keyring, KWallet's `org.freedesktop.secrets` bridge, KeePassXC).
//!
//! Losing the wrapping key would cost this PC its identity, and every phone its
//! pairing. So a key only moves in where that can't happen ([`choose`]):
//!
//! 1. A start finds the keyring running and unlocked, and puts a new wrapping key
//!    in it. The device key stays as it was, in a file only the user can read.
//!    What was put in, and in which boot, is noted in [`WAITING_FILE`].
//! 2. A start after the PC was restarted finds the same wrapping key again. Then
//!    it's on the disk for certain: keyrings save when they like (KWallet some
//!    seconds later), and one kept only in memory is gone by now.
//! 3. The device key is sealed, opened again, compared, and only then takes the
//!    plain one's place. Every other file follows once it is.
//!
//! The power can go after any step. Before 3 is done the plain file is there and
//! counts; after it, both the sealed file and the wrapping key are on the disk.
//!
//! Until 3, a keyring that isn't ready only means another start with the plain
//! file: nothing is started, unlocked or asked for. After it, a keyring that is
//! locked, missing or not running stops the core from starting until it's back,
//! and nothing on disk is touched.

use std::{collections::HashMap, io, path::Path, sync::Arc, time::Duration};

use nectarlink_core::{KeyProtector, PlainKeyProtector, state_file};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

/// The method id written into the key file for this protector. 0 is no
/// protection, 1 Windows' and 2 macOS'.
const METHOD_ID: u8 = 3;
/// Starts every sealed blob; data without it is read back as stored by an
/// older, unprotected build and is sealed where it's found.
const MAGIC: &[u8; 8] = b"NLSS\x01\0\0\0";
const AAD: &[u8] = b"nectarlink/seal/v1";
const KEY_LEN: usize = 32;
type Key = [u8; KEY_LEN];

/// The wrapping key that has to be found again after a restart of the PC.
const WAITING_FILE: &str = "keyring-waiting.json";
/// Changes with each start of the PC, not with a new login or sleep.
const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";

const SERVICE: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE_IFACE: &str = "org.freedesktop.Secret.Service";
const COLLECTION_IFACE: &str = "org.freedesktop.Secret.Collection";
const ITEM_IFACE: &str = "org.freedesktop.Secret.Item";
const PROMPT_IFACE: &str = "org.freedesktop.Secret.Prompt";
/// How long one call may take, so a keyring that hangs while it starts can't
/// hold up startup. Waiting for the user to answer a prompt isn't a call.
const CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// The same once the user is asked: KeePassXC asks during the call itself.
const ASKING_TIMEOUT: Duration = Duration::from_secs(90);

/// The wrapping key's item in the keyring.
const APPLICATION: &str = "nectarlink";
const KIND: &str = "device-key-wrap";

/// Why the wrapping key isn't available.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// No Secret Service answers on the session bus.
    Unreachable,
    /// The keyring is locked, or unlocking it was declined.
    Locked,
    /// The keyring has no wrapping key that opens the device key, though it was
    /// sealed with one.
    Missing,
    /// The device key's file can't be read at the moment.
    Unreadable,
}

/// Where this PC's device key is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Sealed with a key in the keyring.
    Keyring,
    /// In a file only the user can read, until the PC was restarted once.
    AfterRestart,
    /// In a file only the user can read: there's no keyring to use.
    File,
}

/// What the core starts with.
pub struct Chosen {
    pub protector: Arc<dyn KeyProtector>,
    pub place: Place,
}

impl Chosen {
    /// Without the keyring, for this run.
    pub fn plain(place: Place) -> Self {
        Self { protector: Arc::new(PlainKeyProtector), place }
    }
}

/// How far a look into the keyring goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// Only into one that's running and unlocked. Nothing is started and nobody
    /// is asked.
    IfOpen,
    /// Starts one that isn't running, and asks nobody.
    Start,
    /// Asks the user to unlock it.
    Ask,
}

/// The wrapping keys a look found: more than one when a keyring was brought back
/// from a copy, or two of them are in use.
#[derive(Debug, Default)]
struct Found {
    keys: Vec<Key>,
    /// There's more behind a lock.
    locked: bool,
}

/// A keyring; the tests have one of their own.
trait Keyring {
    fn find(&self, look: Look) -> Result<Found, Problem>;
    /// Adds a wrapping key, without asking the user anything.
    fn add(&self, key: &Key) -> Result<(), Problem>;
}

/// [`WAITING_FILE`].
#[derive(Debug, Serialize, Deserialize)]
struct Waiting {
    /// The boot the wrapping key was put in the keyring.
    boot: String,
    /// Its fingerprint: the key itself is only in the keyring.
    key: String,
}

/// Whether the device key in `data_dir` is sealed with this protector.
pub fn is_sealed(data_dir: &Path) -> bool {
    nectarlink_core::stored_key_method(data_dir).is_ok_and(|method| method == Some(METHOD_ID))
}

/// What to start the core with. `ask`: the keyring may ask the user to unlock it,
/// which blocks until they answer; only ever once the device key is sealed.
pub fn open(data_dir: &Path, ask: bool) -> Result<Chosen, Problem> {
    let boot = std::fs::read_to_string(BOOT_ID).ok();
    let boot = boot.as_deref().map(str::trim).filter(|boot| !boot.is_empty());
    choose(data_dir, &SecretService, boot, ask)
}

fn choose(dir: &Path, keyring: &impl Keyring, boot: Option<&str>, ask: bool) -> Result<Chosen, Problem> {
    match nectarlink_core::stored_key_method(dir) {
        Ok(Some(METHOD_ID)) => open_sealed(dir, keyring, ask),
        Ok(None | Some(0)) => Ok(move_in(dir, keyring, boot).unwrap_or_else(|problem| {
            tracing::info!(?problem, "no keyring to use; the device key stays in its file");
            Chosen::plain(Place::File)
        })),
        // Another platform's: the core says so, and touches nothing.
        Ok(Some(_)) => Ok(Chosen::plain(Place::File)),
        Err(e) => {
            tracing::warn!(error = %e, "can't read the device key's file");
            Err(Problem::Unreadable)
        }
    }
}

/// The protector for a sealed device key: the one that opens it. A new wrapping
/// key is never made here, since what the old one sealed would stay unreadable.
fn open_sealed(dir: &Path, keyring: &impl Keyring, ask: bool) -> Result<Chosen, Problem> {
    let mut look = Look::Start;
    loop {
        let found = keyring.find(look)?;
        let opens = found
            .keys
            .iter()
            .map(SecretServiceProtector::from_key)
            .find(|protector| nectarlink_core::opens_device_key(dir, protector));
        if let Some(protector) = opens {
            // Left over when the power went right after the sealing.
            let _ = std::fs::remove_file(dir.join(WAITING_FILE));
            return Ok(Chosen { protector: Arc::new(protector), place: Place::Keyring });
        }
        if !found.locked {
            return Err(Problem::Missing);
        }
        if !ask || look == Look::Ask {
            return Err(Problem::Locked);
        }
        look = Look::Ask;
    }
}

/// Takes the device key one step closer to the keyring; see the module docs.
fn move_in(dir: &Path, keyring: &impl Keyring, boot: Option<&str>) -> Result<Chosen, Problem> {
    let found = keyring.find(Look::IfOpen)?;
    let Some(boot) = boot else {
        tracing::info!("can't tell one start of this PC from another");
        return Ok(Chosen::plain(Place::File));
    };
    let path = dir.join(WAITING_FILE);
    let waiting: Option<Waiting> =
        std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    if let Some(waiting) = waiting
        && let Some(key) = found.keys.iter().find(|key| fingerprint(key) == waiting.key)
    {
        if waiting.boot == boot {
            return Ok(Chosen::plain(Place::AfterRestart));
        }
        let protector = SecretServiceProtector::from_key(key);
        if let Err(e) = nectarlink_core::seal_device_key(dir, &protector) {
            // The file is as it was. A new start tries again.
            tracing::warn!(error = %e, "can't seal the device key yet");
            return Ok(Chosen::plain(Place::AfterRestart));
        }
        let _ = std::fs::remove_file(&path);
        return Ok(Chosen { protector: Arc::new(protector), place: Place::Keyring });
    }
    // None yet, or it didn't last until now.
    let key = match found.keys.first() {
        Some(key) => *key,
        None => {
            let mut key = [0u8; KEY_LEN];
            SystemRandom::new().fill(&mut key).map_err(|_| Problem::Unreachable)?;
            keyring.add(&key)?;
            if !keyring.find(Look::IfOpen)?.keys.contains(&key) {
                tracing::warn!("the keyring doesn't give back what was put in it");
                return Err(Problem::Missing);
            }
            key
        }
    };
    let waiting = Waiting { boot: boot.to_owned(), key: fingerprint(&key) };
    if let Err(e) = state_file::write_json(&path, &waiting) {
        tracing::warn!(error = %e, "can't note what's in the keyring");
        return Ok(Chosen::plain(Place::File));
    }
    Ok(Chosen::plain(Place::AfterRestart))
}

fn fingerprint(key: &Key) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(key))
}

/// Seals data with a wrapping key; see the module docs.
pub struct SecretServiceProtector {
    key: LessSafeKey,
}

impl SecretServiceProtector {
    fn from_key(key: &Key) -> Self {
        let unbound = UnboundKey::new(&AES_256_GCM, key).expect("a 32-byte key fits AES-256-GCM");
        Self { key: LessSafeKey::new(unbound) }
    }
}

impl KeyProtector for SecretServiceProtector {
    fn id(&self) -> u8 {
        METHOD_ID
    }

    fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
        let mut nonce = [0u8; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).map_err(|_| io::Error::other("no random numbers"))?;
        let mut sealed = plaintext.to_vec();
        self.key
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(AAD), &mut sealed)
            .map_err(|_| io::Error::other("cannot seal"))?;
        let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + sealed.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>> {
        let Some(rest) = ciphertext.strip_prefix(MAGIC.as_slice()) else {
            // Written before the keyring was used.
            return Ok(ciphertext.to_vec());
        };
        let (nonce, sealed) = rest
            .split_at_checked(NONCE_LEN)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "sealed data is too short"))?;
        let nonce = Nonce::try_assume_unique_for_key(nonce)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad nonce"))?;
        let mut buf = sealed.to_vec();
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(AAD), &mut buf)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "wrong wrapping key or damaged data"))?;
        Ok(plain.to_vec())
    }

    fn is_sealed(&self, data: &[u8]) -> bool {
        data.starts_with(MAGIC)
    }
}

fn dbus(e: zbus::Error) -> Problem {
    tracing::debug!(error = %e, "Secret Service call failed");
    Problem::Unreachable
}

fn proxy<'a>(conn: &'a Connection, path: &'a str, iface: &'a str) -> Result<Proxy<'a>, Problem> {
    Proxy::new(conn, SERVICE, path, iface).map_err(dbus)
}

/// Waits, with no time limit, for the user to answer a keyring prompt, or
/// dismisses it at once when `ask` is false. `Ok(false)` if not accepted.
fn run_prompt(conn: &Connection, prompt: &OwnedObjectPath, ask: bool) -> Result<bool, Problem> {
    if prompt.as_str() == "/" {
        return Ok(true);
    }
    let p = proxy(conn, prompt.as_str(), PROMPT_IFACE)?;
    if !ask {
        let _ = p.call_method("Dismiss", &());
        return Ok(false);
    }
    let mut done = p.receive_signal("Completed").map_err(dbus)?;
    p.call_method("Prompt", &("",)).map_err(dbus)?;
    let Some(msg) = done.next() else { return Ok(false) };
    let (dismissed, _result): (bool, OwnedValue) = msg.body().deserialize().map_err(dbus)?;
    Ok(!dismissed)
}

/// Asks the user to unlock `objects`. `Ok(false)` when they didn't.
fn unlock(conn: &Connection, service: &Proxy<'_>, objects: &[OwnedObjectPath]) -> Result<bool, Problem> {
    let paths: Vec<ObjectPath<'_>> = objects.iter().map(|o| o.as_ref()).collect();
    let (_unlocked, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
        service.call("Unlock", &(&paths,)).map_err(dbus)?;
    run_prompt(conn, &prompt, true)
}

fn is_locked(conn: &Connection, collection: &OwnedObjectPath) -> Result<bool, Problem> {
    proxy(conn, collection.as_str(), COLLECTION_IFACE)?.get_property("Locked").map_err(dbus)
}

/// The keyring's locked collections.
fn locked_collections(conn: &Connection, service: &Proxy<'_>) -> Result<Vec<OwnedObjectPath>, Problem> {
    let all: Vec<OwnedObjectPath> = service.get_property("Collections").map_err(dbus)?;
    Ok(all.into_iter().filter(|c| is_locked(conn, c).unwrap_or(false)).collect())
}

/// Whether a Secret Service runs, without starting one.
fn is_running(conn: &Connection) -> Result<bool, Problem> {
    let bus = "org.freedesktop.DBus";
    let reply = conn
        .call_method(Some(bus), "/org/freedesktop/DBus", Some(bus), "NameHasOwner", &(SERVICE,))
        .map_err(dbus)?;
    reply.body().deserialize().map_err(dbus)
}

/// The collection new items go in, if it can take one right now.
fn open_collection(conn: &Connection, service: &Proxy<'_>) -> Result<OwnedObjectPath, Problem> {
    let collection: OwnedObjectPath = service.call("ReadAlias", &("default",)).map_err(dbus)?;
    if collection.as_str() == "/" {
        tracing::info!("no default keyring");
        return Err(Problem::Missing);
    }
    if is_locked(conn, &collection)? { Err(Problem::Locked) } else { Ok(collection) }
}

type Secret<'a> = (ObjectPath<'a>, Vec<u8>, Vec<u8>, &'a str);

/// The session's Secret Service.
struct SecretService;

impl SecretService {
    /// A connection of its own for each look: a kept one could answer for a
    /// keyring that was replaced meanwhile.
    fn connect(timeout: Duration) -> Result<Connection, Problem> {
        zbus::blocking::connection::Builder::session()
            .map_err(dbus)?
            .method_timeout(timeout)
            .build()
            .map_err(dbus)
    }

    fn find_kind(kind: &str, look: Look) -> Result<Found, Problem> {
        let conn = Self::connect(if look == Look::Ask { ASKING_TIMEOUT } else { CALL_TIMEOUT })?;
        if look == Look::IfOpen && !is_running(&conn)? {
            return Err(Problem::Unreachable);
        }
        let service = proxy(&conn, SERVICE_PATH, SERVICE_IFACE)?;
        if look == Look::IfOpen {
            open_collection(&conn, &service)?;
        }
        let (_, session): (OwnedValue, OwnedObjectPath) =
            service.call("OpenSession", &("plain", Value::from(""))).map_err(dbus)?;

        let attributes: HashMap<&str, &str> = HashMap::from([("application", APPLICATION), ("kind", kind)]);
        let search = || -> Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>), Problem> {
            service.call("SearchItems", &(&attributes,)).map_err(dbus)
        };
        let (mut unlocked, mut locked) = search()?;
        let mut more = false;
        match look {
            Look::IfOpen => {}
            // Some keyrings can't search a locked store, so finding nothing may
            // only mean it's locked.
            Look::Start => more = !locked_collections(&conn, &service)?.is_empty(),
            Look::Ask => {
                let closed =
                    if locked.is_empty() { locked_collections(&conn, &service)? } else { locked.clone() };
                if !closed.is_empty() {
                    more = !unlock(&conn, &service, &closed)?;
                    (unlocked, locked) = search()?;
                }
            }
        }
        let mut keys = Vec::new();
        for item in &unlocked {
            let secret: Result<(OwnedObjectPath, Vec<u8>, Vec<u8>, String), _> =
                proxy(&conn, item.as_str(), ITEM_IFACE)?.call("GetSecret", &(&session,));
            match secret {
                Ok((_, _, value, _)) => match Key::try_from(value.as_slice()) {
                    Ok(key) => keys.push(key),
                    Err(_) => tracing::warn!("a stored wrapping key is malformed"),
                },
                // Not given out now; that doesn't make it gone.
                Err(e) => {
                    tracing::debug!(error = %e, "the keyring didn't give out an item");
                    more = true;
                }
            }
        }
        Ok(Found { keys, locked: more || !locked.is_empty() })
    }

    fn add_kind(kind: &str, key: &Key) -> Result<(), Problem> {
        let conn = Self::connect(CALL_TIMEOUT)?;
        let service = proxy(&conn, SERVICE_PATH, SERVICE_IFACE)?;
        let collection = open_collection(&conn, &service)?;
        let (_, session): (OwnedValue, OwnedObjectPath) =
            service.call("OpenSession", &("plain", Value::from(""))).map_err(dbus)?;
        let attributes: HashMap<&str, &str> = HashMap::from([("application", APPLICATION), ("kind", kind)]);
        let properties: HashMap<&str, Value<'_>> = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from("NectarLink device key protection")),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(attributes)),
        ]);
        let secret: Secret<'_> = (session.as_ref(), Vec::new(), key.to_vec(), "application/octet-stream");
        let collection = proxy(&conn, collection.as_str(), COLLECTION_IFACE)?;
        let (_item, prompt): (OwnedObjectPath, OwnedObjectPath) =
            collection.call("CreateItem", &(properties, secret, false)).map_err(dbus)?;
        if run_prompt(&conn, &prompt, false)? { Ok(()) } else { Err(Problem::Locked) }
    }
}

impl Keyring for SecretService {
    fn find(&self, look: Look) -> Result<Found, Problem> {
        Self::find_kind(KIND, look)
    }

    fn add(&self, key: &Key) -> Result<(), Problem> {
        Self::add_kind(KIND, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protector_with(byte: u8) -> SecretServiceProtector {
        SecretServiceProtector::from_key(&[byte; KEY_LEN])
    }

    #[test]
    fn sealed_data_round_trips_and_hides_the_plaintext() {
        let p = protector_with(1);
        let plain = b"a device key, 32 bytes long....!";
        let sealed = p.protect(plain).unwrap();
        assert!(sealed.starts_with(MAGIC));
        assert!(!sealed.windows(plain.len()).any(|w| w == plain), "plaintext must not appear");
        assert_eq!(p.unprotect(&sealed).unwrap(), plain);
    }

    #[test]
    fn the_same_data_seals_differently_each_time() {
        let p = protector_with(1);
        assert_ne!(p.protect(b"same").unwrap(), p.protect(b"same").unwrap());
    }

    #[test]
    fn data_stored_before_the_keyring_is_read_back_as_is() {
        let p = protector_with(1);
        assert_eq!(p.unprotect(b"{\"history\":[]}").unwrap(), b"{\"history\":[]}");
        assert_eq!(p.unprotect(b"").unwrap(), b"");
    }

    #[test]
    fn tampering_or_the_wrong_key_is_an_error_not_garbage() {
        let sealed = protector_with(1).protect(b"secret").unwrap();
        assert!(protector_with(2).unprotect(&sealed).is_err(), "wrong key");
        let mut damaged = sealed.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(protector_with(1).unprotect(&damaged).is_err(), "flipped bit");
        assert!(protector_with(1).unprotect(&sealed[..MAGIC.len() + 4]).is_err(), "truncated");
    }

    /// A keyring that saves to its disk only when told to, as the real ones do in
    /// their own time.
    #[derive(Default)]
    struct TestKeyring {
        items: std::cell::RefCell<Vec<Key>>,
        saved: std::cell::RefCell<Vec<Key>>,
        locked: std::cell::Cell<bool>,
        gone: std::cell::Cell<bool>,
        /// The user unlocks it when asked.
        user_unlocks: std::cell::Cell<bool>,
        asked: std::cell::Cell<u32>,
        /// Takes an item, and forgets it.
        forgets: std::cell::Cell<bool>,
    }

    impl TestKeyring {
        fn save(&self) {
            *self.saved.borrow_mut() = self.items.borrow().clone();
        }
        /// The PC starts again: what wasn't saved is lost.
        fn power_cut(&self) {
            *self.items.borrow_mut() = self.saved.borrow().clone();
        }
    }

    impl Keyring for TestKeyring {
        fn find(&self, look: Look) -> Result<Found, Problem> {
            if self.gone.get() {
                return Err(Problem::Unreachable);
            }
            if self.locked.get() && look == Look::IfOpen {
                return Err(Problem::Locked);
            }
            if self.locked.get() && look == Look::Ask {
                self.asked.set(self.asked.get() + 1);
                self.locked.set(!self.user_unlocks.get());
            }
            if self.locked.get() {
                return Ok(Found { keys: Vec::new(), locked: true });
            }
            Ok(Found { keys: self.items.borrow().clone(), locked: false })
        }
        fn add(&self, key: &Key) -> Result<(), Problem> {
            if !self.forgets.get() {
                self.items.borrow_mut().push(*key);
            }
            Ok(())
        }
    }

    const IDENTITY: &str = "identity.key";

    /// A data folder as 0.1.7 leaves it: a plain device key.
    fn plain_folder() -> (tempfile::TempDir, Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let file = [b"NLK1\0".as_slice(), &[7u8; 32]].concat();
        std::fs::write(dir.path().join(IDENTITY), &file).unwrap();
        (dir, file)
    }

    fn identity(dir: &Path) -> Vec<u8> {
        std::fs::read(dir.join(IDENTITY)).unwrap()
    }

    /// The device key as the core reads it with what was chosen.
    fn opened(dir: &Path, chosen: &Chosen) -> Vec<u8> {
        chosen.protector.unprotect(&identity(dir)[5..]).unwrap()
    }

    fn start(dir: &Path, keyring: &TestKeyring, boot: &str) -> Chosen {
        choose(dir, keyring, Some(boot), false).expect("starts")
    }

    #[test]
    fn a_key_moves_in_only_after_the_keyring_kept_it_through_a_restart() {
        let (dir, plain) = plain_folder();
        let keyring = TestKeyring::default();
        // The first start, and the app started again in the same boot.
        for _ in 0..2 {
            assert_eq!(start(dir.path(), &keyring, "boot-1").place, Place::AfterRestart);
            assert_eq!(identity(dir.path()), plain, "nothing is sealed yet");
        }
        assert_eq!(keyring.items.borrow().len(), 1);
        keyring.save();
        keyring.power_cut();

        let chosen = start(dir.path(), &keyring, "boot-2");
        assert_eq!(chosen.place, Place::Keyring);
        assert_eq!(identity(dir.path())[4], METHOD_ID);
        assert_eq!(opened(dir.path(), &chosen), [7; 32], "the same device");
        assert!(!identity(dir.path()).windows(32).any(|w| w == [7; 32]));
        assert!(!dir.path().join(WAITING_FILE).exists());
        // And from then on.
        assert_eq!(opened(dir.path(), &start(dir.path(), &keyring, "boot-3")), [7; 32]);
        assert_eq!(keyring.items.borrow().len(), 1);
    }

    #[test]
    fn a_keyring_that_lost_its_entry_in_a_power_cut_costs_nothing() {
        let (dir, plain) = plain_folder();
        let keyring = TestKeyring::default();
        start(dir.path(), &keyring, "boot-1");
        for boot in ["boot-2", "boot-3"] {
            keyring.power_cut();
            assert_eq!(start(dir.path(), &keyring, boot).place, Place::AfterRestart);
            assert_eq!(identity(dir.path()), plain);
        }
        // Saved at last: one more restart.
        keyring.save();
        let chosen = start(dir.path(), &keyring, "boot-4");
        assert_eq!((chosen.place, opened(dir.path(), &chosen)), (Place::Keyring, vec![7; 32]));
    }

    #[test]
    fn a_power_cut_right_after_the_sealing_changes_nothing() {
        let (dir, _) = plain_folder();
        let keyring = TestKeyring::default();
        start(dir.path(), &keyring, "boot-1");
        let waiting = std::fs::read(dir.path().join(WAITING_FILE)).unwrap();
        start(dir.path(), &keyring, "boot-2");
        // The note was still there.
        std::fs::write(dir.path().join(WAITING_FILE), waiting).unwrap();
        let chosen = start(dir.path(), &keyring, "boot-3");
        assert_eq!((chosen.place, opened(dir.path(), &chosen)), (Place::Keyring, vec![7; 32]));
        assert!(!dir.path().join(WAITING_FILE).exists());
    }

    #[test]
    fn without_a_keyring_to_use_everything_stays_as_it_was() {
        let (dir, plain) = plain_folder();
        let gone = TestKeyring::default();
        gone.gone.set(true);
        let locked = TestKeyring::default();
        locked.locked.set(true);
        locked.user_unlocks.set(true);
        let forgets = TestKeyring::default();
        forgets.forgets.set(true);
        for keyring in [&gone, &locked, &forgets] {
            let chosen = choose(dir.path(), keyring, Some("boot-1"), true).unwrap();
            assert_eq!((chosen.place, chosen.protector.id()), (Place::File, 0));
            assert_eq!(identity(dir.path()), plain);
            assert_eq!(keyring.asked.get(), 0, "nobody is asked before the key is sealed");
        }
        // Nothing to tell a restart by.
        let chosen = choose(dir.path(), &TestKeyring::default(), None, false).unwrap();
        assert_eq!(chosen.place, Place::File);
        assert!(!dir.path().join(WAITING_FILE).exists());

        // The keyring comes later than the app: from the next start on.
        assert_eq!(start(dir.path(), &TestKeyring::default(), "boot-1").place, Place::AfterRestart);
    }

    /// A folder whose device key is sealed, and its keyring.
    fn sealed_folder() -> (tempfile::TempDir, TestKeyring) {
        let (dir, _) = plain_folder();
        let keyring = TestKeyring::default();
        start(dir.path(), &keyring, "boot-1");
        assert_eq!(start(dir.path(), &keyring, "boot-2").place, Place::Keyring);
        (dir, keyring)
    }

    #[test]
    fn a_sealed_key_waits_for_its_keyring_and_is_never_made_anew() {
        let (dir, keyring) = sealed_folder();
        let sealed = identity(dir.path());
        let problem = |keyring: &TestKeyring, ask| {
            let problem = choose(dir.path(), keyring, Some("boot-3"), ask).err();
            assert_eq!(identity(dir.path()), sealed);
            assert!(!dir.path().join(WAITING_FILE).exists());
            problem
        };
        keyring.locked.set(true);
        assert_eq!(problem(&keyring, false), Some(Problem::Locked));
        assert_eq!(keyring.asked.get(), 0);
        assert_eq!(problem(&keyring, true), Some(Problem::Locked), "the user declined");
        assert_eq!(keyring.asked.get(), 1);
        keyring.user_unlocks.set(true);
        assert_eq!(problem(&keyring, true), None);

        keyring.gone.set(true);
        assert_eq!(problem(&keyring, true), Some(Problem::Unreachable));
        // Deleted, or another keyring altogether: no entry is made in its place.
        let empty = TestKeyring::default();
        assert_eq!(problem(&empty, true), Some(Problem::Missing));
        assert!(empty.items.borrow().is_empty());
        let changed = TestKeyring::default();
        changed.items.borrow_mut().push([9; KEY_LEN]);
        assert_eq!(problem(&changed, true), Some(Problem::Missing));

        // The entry is back, beside another one.
        keyring.gone.set(false);
        keyring.items.borrow_mut().insert(0, [9; KEY_LEN]);
        let chosen = start(dir.path(), &keyring, "boot-3");
        assert_eq!(opened(dir.path(), &chosen), [7; 32]);
    }

    #[test]
    fn a_new_key_starts_in_its_file_and_moves_in_like_the_first() {
        let (dir, _) = sealed_folder();
        let empty = TestKeyring::default();
        assert_eq!(choose(dir.path(), &empty, Some("boot-3"), true).err(), Some(Problem::Missing));
        nectarlink_core::set_device_key_aside(dir.path()).unwrap();
        let chosen = start(dir.path(), &empty, "boot-3");
        assert_eq!((chosen.place, chosen.protector.id()), (Place::AfterRestart, 0));
        assert!(!dir.path().join(IDENTITY).exists(), "the core makes it");
        // With none made meanwhile there's nothing to seal, and that's no error.
        assert_eq!(start(dir.path(), &empty, "boot-4").place, Place::AfterRestart);
    }

    #[test]
    fn another_platforms_key_is_left_to_the_core() {
        let dir = tempfile::tempdir().unwrap();
        let mac = [b"NLK1\x02".as_slice(), &[1; 60]].concat();
        std::fs::write(dir.path().join(IDENTITY), &mac).unwrap();
        let keyring = TestKeyring::default();
        assert_eq!(start(dir.path(), &keyring, "boot-1").place, Place::File);
        assert_eq!(identity(dir.path()), mac);
        assert!(keyring.items.borrow().is_empty());
    }

    /// Talks to the real Secret Service of the logged-in session, using its
    /// own items so it never touches the real wrapping key. It locks the
    /// default keyring and leaves it locked, so run it in a throwaway session
    /// (with a short `XDG_RUNTIME_DIR` and an empty `XDG_DATA_HOME`):
    /// `dbus-run-session -- sh -c 'echo -n pw | gnome-keyring-daemon --unlock --components=secrets; gdbus call --session --dest org.freedesktop.secrets --object-path /org/freedesktop/secrets --method org.freedesktop.Secret.Service.SetAlias default /org/freedesktop/secrets/collection/login; cargo test -- --ignored secret_service'`.
    #[test]
    #[ignore = "needs a Secret Service on the session bus"]
    fn secret_service_round_trip() {
        let kind = "device-key-wrap-test";
        let find = |look| SecretService::find_kind(kind, look);
        let key = [42; KEY_LEN];
        assert!(find(Look::IfOpen).unwrap().keys.is_empty());
        SecretService::add_kind(kind, &key).expect("add an item without asking");
        for look in [Look::IfOpen, Look::Start, Look::Ask] {
            assert_eq!(find(look).unwrap().keys, [key], "the stored key is stable");
        }

        let conn = Connection::session().unwrap();
        let service = proxy(&conn, SERVICE_PATH, SERVICE_IFACE).unwrap();

        // Locked: no prompt, no wait, and never taken for a missing entry.
        let collection: OwnedObjectPath = service.call("ReadAlias", &("default",)).unwrap();
        let _: (Vec<OwnedObjectPath>, OwnedObjectPath) =
            service.call("Lock", &(vec![collection.as_ref()],)).unwrap();
        assert_eq!(find(Look::IfOpen).err(), Some(Problem::Locked));
        let found = find(Look::Start).unwrap();
        assert!(found.locked && found.keys.is_empty());
        assert!(SecretService::find_kind("device-key-wrap-absent", Look::Start).unwrap().locked);
        assert_eq!(SecretService::add_kind(kind, &key), Err(Problem::Locked));
        assert!(is_locked(&conn, &collection).unwrap(), "a locked keyring stays locked without asking");

        // Best effort: the keyring is still locked, which is why this wants a throwaway session.
        let attributes: HashMap<&str, &str> = HashMap::from([("application", APPLICATION), ("kind", kind)]);
        let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
            service.call("SearchItems", &(&attributes,)).unwrap();
        for item in unlocked.into_iter().chain(locked) {
            let item = proxy(&conn, item.as_str(), ITEM_IFACE).unwrap();
            let _ = item.call::<_, _, OwnedObjectPath>("Delete", &());
        }
    }
}
