// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Protects the device key (and the other files sealed with the platform
//! `KeyProtector`) with a wrapping key kept in the desktop's Secret Service
//! (GNOME Keyring, KWallet's `org.freedesktop.secrets` bridge, KeePassXC).
//!
//! Only for who turned it on in Settings: until then no keyring is asked for
//! anything. Losing the wrapping key would cost this PC its identity, and every
//! phone its pairing, so a key moves only where that can't happen ([`choose`]).
//! What was asked for and isn't done yet is in [`WISH_FILE`].
//!
//! Into the keyring:
//!
//! 1. A new wrapping key goes into the keyring, for this data folder alone, and is
//!    read back. The device key stays as it was, in a file only the user can read.
//!    What was put in, and in which boot, is noted.
//! 2. A start after the PC was restarted finds the same wrapping key again. Then
//!    it's on the disk for certain: keyrings save when they like (KWallet some
//!    seconds later), and one kept only in memory is gone by now.
//! 3. The device key is sealed, opened again, compared, and only then takes the
//!    plain one's place.
//! 4. The other files the key store seals follow ([`reseal_rest`]).
//!
//! Out of it, at the next start after it was turned off, before anything is open:
//!
//! 1. Which wrapping key goes is noted.
//! 2. Every other file is taken out first, each written, read back and compared.
//! 3. The device key is, last. As long as it's sealed the core needs the keyring,
//!    so nothing the wrapping key seals is ever left without it.
//! 4. Only then the wrapping key is removed from the keyring.
//!
//! The power can go after any step: the next start goes on from there, with a
//! device key that opens ([`kill_here`] is how that's tried).
//!
//! While the device key is sealed, a keyring that is locked, missing or not running
//! stops the core from starting until it's back, and nothing on disk is touched.

use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use nectarlink_core::{KeyProtector, PlainKeyProtector, state_file};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use super::dbus::{Connection, Proxy};

/// The method id written into the key file for this protector. 0 is no
/// protection, 1 Windows' and 2 macOS'.
const METHOD_ID: u8 = 3;
/// Starts every sealed blob; data without it is read back as stored by an
/// older, unprotected build and is sealed where it's found.
const MAGIC: &[u8; 8] = b"NLSS\x01\0\0\0";
const AAD: &[u8] = b"nectarlink/seal/v1";
const KEY_LEN: usize = 32;
type Key = [u8; KEY_LEN];

/// What was turned on or off in Settings, until it's done. Without it the key stays
/// where it is.
const WISH_FILE: &str = "keyring.json";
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
    /// A keyring runs, but nobody has made a wallet or keyring in it yet.
    NoStore,
    /// The device key's file can't be read at the moment.
    Unreadable,
}

/// Where this PC's device key is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Sealed with a key in the keyring.
    Keyring,
    /// In a file only the user can read, until the PC was restarted and the keyring
    /// is unlocked.
    AfterRestart,
    /// Sealed, until the app starts again: it was turned off.
    Leaving,
    /// In a file only the user can read.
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

/// The wrapping keys a look found: each data folder has its own, and there can be
/// some of folders that are gone, or of a keyring that was brought back from a copy.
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
    /// Removes a wrapping key, without asking the user anything. One that isn't
    /// there is no error.
    fn remove(&self, key: &Key) -> Result<(), Problem>;
}

/// [`WISH_FILE`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Wish {
    /// Into the keyring, or out of it.
    into: bool,
    /// The boot the wrapping key was put in the keyring.
    #[serde(default)]
    boot: Option<String>,
    /// Its fingerprint: the key itself is only in the keyring.
    #[serde(default)]
    key: Option<String>,
}

impl Wish {
    fn read(dir: &Path) -> Option<Self> {
        let bytes = state_file::read_bytes(&dir.join(WISH_FILE)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn write(&self, dir: &Path) -> io::Result<()> {
        let json = serde_json::to_vec(self).map_err(io::Error::other)?;
        state_file::write_private(&dir.join(WISH_FILE), &json)
    }

    /// It's done.
    fn forget(dir: &Path) {
        if let Err(e) = std::fs::remove_file(dir.join(WISH_FILE))
            && e.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(error = %e, "can't remove what the keyring was to do");
        }
    }
}

/// Ends a debug build here, as a power cut would end it, when it's told to with
/// `NECTARLINK_KILL_AT`: `scripts/keyring-drill.py` goes through every step.
#[cfg(debug_assertions)]
fn kill_here(step: &str) {
    if std::env::var("NECTARLINK_KILL_AT").is_ok_and(|at| at == step) {
        eprintln!("keyring: killed at {step}");
        let _ = std::process::Command::new("kill").args(["-9", &std::process::id().to_string()]).status();
        std::thread::sleep(Duration::from_secs(60));
    }
}

#[cfg(not(debug_assertions))]
fn kill_here(_step: &str) {}

/// Which start of the PC this is. A debug build can be told, so the drill needs no
/// real restart.
fn boot_id() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(boot) = std::env::var("NECTARLINK_BOOT_ID") {
        return Some(boot);
    }
    let boot = std::fs::read_to_string(BOOT_ID).ok()?.trim().to_owned();
    (!boot.is_empty()).then_some(boot)
}

/// Whether the start has to wait for the keyring: the device key is sealed with it, or
/// its file can't be read, so nobody knows.
pub fn has_to_wait(data_dir: &Path) -> bool {
    matches!(nectarlink_core::stored_key_method(data_dir), Ok(Some(METHOD_ID)) | Err(_))
}

/// Whether the device key in `data_dir` is sealed with this protector.
pub fn is_sealed(data_dir: &Path) -> bool {
    nectarlink_core::stored_key_method(data_dir).is_ok_and(|method| method == Some(METHOD_ID))
}

/// The app stopped waiting for [`open`] and runs with the key in its file: what
/// [`open`] still does mustn't change the files under it.
/// Held while the files are sealed, so the two never overlap.
static GIVEN_UP: Mutex<bool> = Mutex::new(false);

/// Goes on without a keyring that hangs, for this run. `None` when the device key was
/// sealed just before that: then it's the keyring's, and the start waits for it. Blocks
/// while the files are being sealed.
pub fn give_up(data_dir: &Path) -> Option<Chosen> {
    let mut given_up = GIVEN_UP.lock().unwrap_or_else(|e| e.into_inner());
    if has_to_wait(data_dir) {
        return None;
    }
    *given_up = true;
    let wished = Wish::read(data_dir).is_some_and(|wish| wish.into);
    Some(Chosen::plain(if wished { Place::AfterRestart } else { Place::File }))
}

/// Whether a keyring runs in this session. Asks the message bus, not the keyring.
pub fn runs() -> bool {
    SecretService::connect(CALL_TIMEOUT).and_then(|conn| is_running(&conn)).unwrap_or(false)
}

/// What to start the core with. `ask`: the keyring may ask the user to unlock it,
/// which blocks until they answer; only ever once the device key is sealed.
pub fn open(data_dir: &Path, ask: bool) -> Result<Chosen, Problem> {
    choose(data_dir, &SecretService, boot_id().as_deref(), ask)
}

/// Turned on in Settings: does the first step now, asking the user to unlock the
/// keyring if it has to be. On an error it's as it was before. Blocks.
pub fn turn_on(data_dir: &Path) -> Result<Place, Problem> {
    turn_on_with(data_dir, &SecretService, boot_id().as_deref())
}

/// Turned off in Settings. A sealed key comes out at the next start. Blocks.
pub fn turn_off(data_dir: &Path) -> Result<Place, Problem> {
    turn_off_with(data_dir, &SecretService)
}

fn choose(dir: &Path, keyring: &impl Keyring, boot: Option<&str>, ask: bool) -> Result<Chosen, Problem> {
    let wish = Wish::read(dir);
    match nectarlink_core::stored_key_method(dir) {
        Ok(Some(METHOD_ID)) => {
            let key = open_sealed(dir, keyring, ask)?;
            let protector = SecretServiceProtector::from_key(&key);
            if wish.is_some_and(|wish| !wish.into) {
                return Ok(move_out(dir, keyring, &key, protector));
            }
            if let Err(e) = reseal_rest(dir, &protector, true) {
                tracing::warn!(error = %e, "can't seal everything with the keyring yet");
            }
            // Left over when the power went right after the sealing.
            Wish::forget(dir);
            Ok(Chosen { protector: Arc::new(protector), place: Place::Keyring })
        }
        Ok(None | Some(0)) => Ok(match wish {
            None => Chosen::plain(Place::File),
            Some(wish) if wish.into => move_in(dir, keyring, boot, wish).unwrap_or_else(|problem| {
                tracing::info!(?problem, "the keyring isn't ready; the device key stays in its file");
                Chosen::plain(Place::AfterRestart)
            }),
            Some(wish) => {
                remove_entry(dir, keyring, &wish);
                Chosen::plain(Place::File)
            }
        }),
        // Another platform's: the core says so, and touches nothing.
        Ok(Some(_)) => Ok(Chosen::plain(Place::File)),
        Err(e) => {
            tracing::warn!(error = %e, "can't read the device key's file");
            Err(Problem::Unreadable)
        }
    }
}

/// The wrapping key for a sealed device key: the one that opens it. A new one is
/// never made here, since what the old one sealed would stay unreadable.
fn open_sealed(dir: &Path, keyring: &impl Keyring, ask: bool) -> Result<Key, Problem> {
    let mut look = Look::Start;
    loop {
        let found = keyring.find(look)?;
        let opens =
            |key: &Key| nectarlink_core::opens_device_key(dir, &SecretServiceProtector::from_key(key));
        if let Some(key) = found.keys.into_iter().find(opens) {
            return Ok(key);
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
fn move_in(dir: &Path, keyring: &impl Keyring, boot: Option<&str>, wish: Wish) -> Result<Chosen, Problem> {
    let found = keyring.find(Look::IfOpen)?;
    let kept = wish.key.as_ref().and_then(|id| found.keys.iter().find(|key| fingerprint(key) == *id));
    let Some(key) = kept else {
        // None yet, or it didn't last until now.
        return add_entry(dir, keyring, boot).map(|()| Chosen::plain(Place::AfterRestart));
    };
    if boot.is_none() || wish.boot.as_deref() == boot {
        return Ok(Chosen::plain(Place::AfterRestart));
    }
    // Until everything is sealed: the app must not start with the plain key meanwhile.
    let given_up = GIVEN_UP.lock().unwrap_or_else(|e| e.into_inner());
    if *given_up {
        return Ok(Chosen::plain(Place::AfterRestart));
    }
    let protector = SecretServiceProtector::from_key(key);
    if let Err(e) = nectarlink_core::seal_device_key(dir, &protector) {
        // The file is as it was. A new start tries again.
        tracing::warn!(error = %e, "can't seal the device key yet");
        return Ok(Chosen::plain(Place::AfterRestart));
    }
    kill_here("in-device-key");
    if let Err(e) = reseal_rest(dir, &protector, true) {
        // They still open, and the next start seals them.
        tracing::warn!(error = %e, "can't seal everything with the keyring yet");
    }
    Wish::forget(dir);
    Ok(Chosen { protector: Arc::new(protector), place: Place::Keyring })
}

/// Puts a new wrapping key in the keyring for this data folder, and notes it.
/// Never one that's there already: another folder's goes when that one is done.
fn add_entry(dir: &Path, keyring: &impl Keyring, boot: Option<&str>) -> Result<(), Problem> {
    let Some(boot) = boot else {
        tracing::warn!("can't tell one start of this PC from another");
        return Err(Problem::Unreadable);
    };
    let mut key = [0u8; KEY_LEN];
    SystemRandom::new().fill(&mut key).map_err(|_| Problem::Unreadable)?;
    keyring.add(&key)?;
    kill_here("in-entry");
    if !keyring.find(Look::IfOpen)?.keys.contains(&key) {
        tracing::warn!("the keyring doesn't give back what was put in it");
        return Err(Problem::Missing);
    }
    let wish = Wish { into: true, boot: Some(boot.to_owned()), key: Some(fingerprint(&key)) };
    if let Err(e) = wish.write(dir) {
        tracing::warn!(error = %e, "can't note what's in the keyring");
        let _ = keyring.remove(&key);
        return Err(Problem::Unreadable);
    }
    kill_here("in-noted");
    Ok(())
}

/// Takes everything out of the keyring's protection, the device key last. When
/// something can't be, the keyring goes on being used and the next start tries again.
fn move_out(dir: &Path, keyring: &impl Keyring, key: &Key, protector: SecretServiceProtector) -> Chosen {
    let wish = Wish { into: false, boot: None, key: Some(fingerprint(key)) };
    let out = || -> nectarlink_core::Result<()> {
        wish.write(dir)?;
        kill_here("out-noted");
        reseal_rest(dir, &protector, false)?;
        nectarlink_core::unseal_device_key(dir, &protector)?;
        kill_here("out-device-key");
        Ok(())
    };
    if let Err(e) = out() {
        tracing::warn!(error = %e, "can't take everything out of the keyring yet");
        return Chosen { protector: Arc::new(protector), place: Place::Leaving };
    }
    remove_entry(dir, keyring, &wish);
    Chosen::plain(Place::File)
}

/// Removes the wrapping key `wish` names from the keyring, now that nothing here is
/// sealed with it. While the keyring is away it stays, and a later start does it.
fn remove_entry(dir: &Path, keyring: &impl Keyring, wish: &Wish) {
    if let Some(id) = &wish.key {
        let removed = keyring.find(Look::IfOpen).and_then(|found| {
            found.keys.iter().filter(|key| fingerprint(key) == *id).try_for_each(|key| keyring.remove(key))
        });
        kill_here("out-entry");
        if let Err(problem) = removed {
            tracing::info!(?problem, "the keyring's entry goes at a later start");
            return;
        }
    }
    Wish::forget(dir);
}

/// Seals the other files with the keyring's key, or takes them out: the content stays
/// the same. Each on its own, so it can be cut off anywhere and done again.
fn reseal_rest(dir: &Path, protector: &SecretServiceProtector, sealed: bool) -> io::Result<()> {
    let step = if sealed { "in" } else { "out" };
    let own = [
        crate::notification_store::KEY_FILE,
        crate::conversation_marks::KEY_FILE,
        crate::agents::ACTIVITY_KEY_FILE,
    ];
    for name in nectarlink_core::KEY_STORE_FILES.into_iter().chain(own) {
        nectarlink_core::reseal_file(&dir.join(name), protector, sealed)?;
        kill_here(&format!("{step}-{name}"));
    }
    crate::texts_backup::reseal_keys(dir, protector, sealed)?;
    kill_here(&format!("{step}-backups"));
    crate::settings::reseal_obs_password(dir, protector, sealed)?;
    kill_here(&format!("{step}-settings"));
    Ok(())
}

fn turn_on_with(dir: &Path, keyring: &impl Keyring, boot: Option<&str>) -> Result<Place, Problem> {
    let wish = Wish::read(dir);
    if is_sealed(dir) {
        // Turned off a moment ago: it never left.
        Wish::forget(dir);
        return Ok(Place::Keyring);
    }
    if wish.as_ref().is_some_and(|wish| wish.into) {
        return Ok(Place::AfterRestart);
    }
    if keyring.find(Look::IfOpen).is_err() && keyring.find(Look::Ask)?.locked {
        return Err(Problem::Locked);
    }
    if let Some(left) = wish {
        // Turned off before, while the keyring was away.
        remove_entry(dir, keyring, &left);
    }
    add_entry(dir, keyring, boot).map(|()| Place::AfterRestart)
}

fn turn_off_with(dir: &Path, keyring: &impl Keyring) -> Result<Place, Problem> {
    let sealed = is_sealed(dir);
    let key = Wish::read(dir).and_then(|wish| wish.key);
    let wish = Wish { into: false, boot: None, key };
    if let Err(e) = wish.write(dir) {
        tracing::warn!(error = %e, "can't note that the keyring was turned off");
        return Err(Problem::Unreadable);
    }
    if sealed {
        return Ok(Place::Leaving);
    }
    remove_entry(dir, keyring, &wish);
    Ok(Place::File)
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
    let (dismissed, _result): (bool, OwnedVariant) = msg.body().deserialize().map_err(dbus)?;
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
        return Err(Problem::NoStore);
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
        super::session_bus_within(timeout).map_err(dbus)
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
        let (_, session): (OwnedVariant, OwnedObjectPath) =
            service.call("OpenSession", &("plain", Variant::from(""))).map_err(dbus)?;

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

    fn remove_kind(kind: &str, key: &Key) -> Result<(), Problem> {
        let conn = Self::connect(CALL_TIMEOUT)?;
        let service = proxy(&conn, SERVICE_PATH, SERVICE_IFACE)?;
        let (_, session): (OwnedVariant, OwnedObjectPath) =
            service.call("OpenSession", &("plain", Variant::from(""))).map_err(dbus)?;
        let attributes: HashMap<&str, &str> = HashMap::from([("application", APPLICATION), ("kind", kind)]);
        let (unlocked, _): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
            service.call("SearchItems", &(&attributes,)).map_err(dbus)?;
        for path in &unlocked {
            let item = proxy(&conn, path.as_str(), ITEM_IFACE)?;
            let (_, _, value, _): (OwnedObjectPath, Vec<u8>, Vec<u8>, String) =
                item.call("GetSecret", &(&session,)).map_err(dbus)?;
            if value == key {
                let prompt: OwnedObjectPath = item.call("Delete", &()).map_err(dbus)?;
                if !run_prompt(&conn, &prompt, false)? {
                    return Err(Problem::Locked);
                }
            }
        }
        Ok(())
    }

    fn add_kind(kind: &str, key: &Key) -> Result<(), Problem> {
        let conn = Self::connect(CALL_TIMEOUT)?;
        let service = proxy(&conn, SERVICE_PATH, SERVICE_IFACE)?;
        let collection = open_collection(&conn, &service)?;
        let (_, session): (OwnedVariant, OwnedObjectPath) =
            service.call("OpenSession", &("plain", Variant::from(""))).map_err(dbus)?;
        let attributes: HashMap<&str, &str> = HashMap::from([("application", APPLICATION), ("kind", kind)]);
        let properties: HashMap<&str, Variant<'_>> = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Variant::from("NectarLink device key protection")),
            ("org.freedesktop.Secret.Item.Attributes", Variant::from(attributes)),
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

    fn remove(&self, key: &Key) -> Result<(), Problem> {
        Self::remove_kind(KIND, key)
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
        looked: std::cell::Cell<u32>,
        /// It runs, with no wallet in it.
        empty: std::cell::Cell<bool>,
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
            self.looked.set(self.looked.get() + 1);
            if self.gone.get() {
                return Err(Problem::Unreachable);
            }
            if self.empty.get() && look == Look::IfOpen {
                return Err(Problem::NoStore);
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
            if self.empty.get() {
                return Err(Problem::NoStore);
            }
            if !self.forgets.get() {
                self.items.borrow_mut().push(*key);
            }
            Ok(())
        }
        fn remove(&self, key: &Key) -> Result<(), Problem> {
            self.items.borrow_mut().retain(|k| k != key);
            Ok(())
        }
    }

    const IDENTITY: &str = "identity.key";

    /// A data folder as 0.1.7 leaves it: a plain device key, and the clipboard's.
    fn plain_folder() -> (tempfile::TempDir, Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let file = [b"NLK1\0".as_slice(), &[7u8; 32]].concat();
        std::fs::write(dir.path().join(IDENTITY), &file).unwrap();
        std::fs::write(dir.path().join(CLIPBOARD), CLIPBOARD_KEY).unwrap();
        (dir, file)
    }

    #[test]
    fn without_a_wallet_it_says_so_and_changes_nothing() {
        let (dir, file) = plain_folder();
        let keyring = TestKeyring::default();
        keyring.empty.set(true);
        assert_eq!(turn_on_with(dir.path(), &keyring, Some("boot")), Err(Problem::NoStore));
        assert_eq!(read(dir.path(), IDENTITY), file);
        assert_eq!(Wish::read(dir.path()), None);
        // Once there's one, it works.
        keyring.empty.set(false);
        assert_eq!(turn_on_with(dir.path(), &keyring, Some("boot")), Ok(Place::AfterRestart));
    }

    const CLIPBOARD: &str = "clipboard_history.key";
    const CLIPBOARD_KEY: &[u8] = &[8; 32];

    fn read(dir: &Path, name: &str) -> Vec<u8> {
        std::fs::read(dir.join(name)).unwrap()
    }

    /// The device key as the core reads it with what was chosen.
    fn opened(dir: &Path, chosen: &Chosen) -> Vec<u8> {
        chosen.protector.unprotect(&read(dir, IDENTITY)[5..]).unwrap()
    }

    fn start(dir: &Path, keyring: &TestKeyring, boot: &str) -> Chosen {
        choose(dir, keyring, Some(boot), false).expect("starts")
    }

    /// Nothing of the keyring's in the folder, and everything as it was at first.
    fn assert_plain(dir: &Path, plain: &[u8]) {
        assert_eq!(read(dir, IDENTITY), plain);
        assert_eq!(read(dir, CLIPBOARD), CLIPBOARD_KEY);
        assert!(!dir.join(WISH_FILE).exists());
    }

    #[test]
    fn until_its_turned_on_no_keyring_is_asked() {
        let (dir, plain) = plain_folder();
        let keyring = TestKeyring::default();
        for boot in ["boot-1", "boot-2"] {
            let chosen = choose(dir.path(), &keyring, Some(boot), true).unwrap();
            assert_eq!((chosen.place, chosen.protector.id()), (Place::File, 0));
        }
        assert_eq!(keyring.looked.get(), 0);
        assert_plain(dir.path(), &plain);
    }

    #[test]
    fn a_key_moves_in_only_after_the_keyring_kept_it_through_a_restart() {
        let (dir, plain) = plain_folder();
        let keyring = TestKeyring::default();
        // Another folder's entry is left alone.
        keyring.items.borrow_mut().push([9; KEY_LEN]);
        assert_eq!(turn_on_with(dir.path(), &keyring, Some("boot-1")), Ok(Place::AfterRestart));
        assert_eq!(turn_on_with(dir.path(), &keyring, Some("boot-1")), Ok(Place::AfterRestart));
        for _ in 0..2 {
            assert_eq!(start(dir.path(), &keyring, "boot-1").place, Place::AfterRestart);
            assert_eq!(read(dir.path(), IDENTITY), plain, "nothing is sealed yet");
        }
        assert_eq!(keyring.items.borrow().len(), 2);
        keyring.save();
        keyring.power_cut();

        let chosen = start(dir.path(), &keyring, "boot-2");
        assert_eq!(chosen.place, Place::Keyring);
        assert_eq!(read(dir.path(), IDENTITY)[4], METHOD_ID);
        assert_eq!(opened(dir.path(), &chosen), [7; 32], "the same device");
        assert!(!read(dir.path(), IDENTITY).windows(32).any(|w| w == [7; 32]));
        let clipboard = read(dir.path(), CLIPBOARD);
        assert!(chosen.protector.is_sealed(&clipboard));
        assert_eq!(chosen.protector.unprotect(&clipboard).unwrap(), CLIPBOARD_KEY);
        assert!(!dir.path().join(WISH_FILE).exists());
        // And from then on.
        assert_eq!(opened(dir.path(), &start(dir.path(), &keyring, "boot-3")), [7; 32]);
        assert_eq!(keyring.items.borrow().len(), 2);
    }

    #[test]
    fn a_keyring_that_lost_its_entry_in_a_power_cut_costs_nothing() {
        let (dir, plain) = plain_folder();
        let keyring = TestKeyring::default();
        turn_on_with(dir.path(), &keyring, Some("boot-1")).unwrap();
        for boot in ["boot-2", "boot-3"] {
            keyring.power_cut();
            assert_eq!(start(dir.path(), &keyring, boot).place, Place::AfterRestart);
            assert_eq!(read(dir.path(), IDENTITY), plain);
        }
        // Locked at a start: it waits for one where it isn't, and asks nobody.
        keyring.save();
        keyring.locked.set(true);
        assert_eq!(start(dir.path(), &keyring, "boot-4").place, Place::AfterRestart);
        assert_eq!(keyring.asked.get(), 0);
        keyring.locked.set(false);
        let chosen = start(dir.path(), &keyring, "boot-5");
        assert_eq!((chosen.place, opened(dir.path(), &chosen)), (Place::Keyring, vec![7; 32]));
    }

    #[test]
    fn a_power_cut_right_after_the_sealing_changes_nothing() {
        let (dir, _) = plain_folder();
        let keyring = TestKeyring::default();
        turn_on_with(dir.path(), &keyring, Some("boot-1")).unwrap();
        let wish = Wish::read(dir.path()).unwrap();
        start(dir.path(), &keyring, "boot-2");
        // The note was still there, and the other files weren't sealed.
        wish.write(dir.path()).unwrap();
        std::fs::write(dir.path().join(CLIPBOARD), CLIPBOARD_KEY).unwrap();
        let chosen = start(dir.path(), &keyring, "boot-3");
        assert_eq!((chosen.place, opened(dir.path(), &chosen)), (Place::Keyring, vec![7; 32]));
        assert!(chosen.protector.is_sealed(&read(dir.path(), CLIPBOARD)));
        assert!(!dir.path().join(WISH_FILE).exists());
    }

    #[test]
    fn it_cant_be_turned_on_without_a_keyring_that_keeps_things() {
        let (dir, plain) = plain_folder();
        let gone = TestKeyring::default();
        gone.gone.set(true);
        let locked = TestKeyring::default();
        locked.locked.set(true);
        let forgets = TestKeyring::default();
        forgets.forgets.set(true);
        for (keyring, problem) in
            [(&gone, Problem::Unreachable), (&locked, Problem::Locked), (&forgets, Problem::Missing)]
        {
            assert_eq!(turn_on_with(dir.path(), keyring, Some("boot-1")), Err(problem));
            assert_plain(dir.path(), &plain);
        }
        // Nothing to tell a restart by.
        let keyring = TestKeyring::default();
        assert!(turn_on_with(dir.path(), &keyring, None).is_err());
        assert_plain(dir.path(), &plain);
        // The user unlocks it.
        locked.user_unlocks.set(true);
        assert_eq!(turn_on_with(dir.path(), &locked, Some("boot-1")), Ok(Place::AfterRestart));
    }

    /// A folder whose device key is sealed, and its keyring.
    fn sealed_folder() -> (tempfile::TempDir, TestKeyring, Vec<u8>) {
        let (dir, plain) = plain_folder();
        let keyring = TestKeyring::default();
        turn_on_with(dir.path(), &keyring, Some("boot-1")).unwrap();
        assert_eq!(start(dir.path(), &keyring, "boot-2").place, Place::Keyring);
        (dir, keyring, plain)
    }

    #[test]
    fn a_start_never_goes_on_without_the_keyring_once_the_key_is_sealed() {
        let (dir, _keyring, _plain) = sealed_folder();
        assert!(has_to_wait(dir.path()));
        assert!(give_up(dir.path()).is_none(), "the sealing was done just before the time was up");
    }

    #[test]
    fn turned_off_everything_comes_out_and_then_the_entry_goes() {
        let (dir, keyring, plain) = sealed_folder();
        keyring.items.borrow_mut().push([9; KEY_LEN]);
        assert_eq!(turn_off_with(dir.path(), &keyring), Ok(Place::Leaving));
        assert_eq!(read(dir.path(), IDENTITY)[4], METHOD_ID, "not while the app runs");
        assert_eq!(keyring.items.borrow().len(), 2);
        let chosen = start(dir.path(), &keyring, "boot-2");
        assert_eq!((chosen.place, chosen.protector.id()), (Place::File, 0));
        assert_plain(dir.path(), &plain);
        assert_eq!(*keyring.items.borrow(), [[9; KEY_LEN]], "only its own entry");
        // Off again: no keyring is asked.
        let looked = keyring.looked.get();
        assert_eq!(start(dir.path(), &keyring, "boot-3").place, Place::File);
        assert_eq!(keyring.looked.get(), looked);
    }

    #[test]
    fn turned_off_and_on_again_before_a_start_it_stays_in() {
        let (dir, keyring, _) = sealed_folder();
        turn_off_with(dir.path(), &keyring).unwrap();
        assert_eq!(turn_on_with(dir.path(), &keyring, Some("boot-2")), Ok(Place::Keyring));
        assert_eq!(start(dir.path(), &keyring, "boot-2").place, Place::Keyring);
    }

    #[test]
    fn turned_off_before_the_restart_the_entry_goes_at_once_or_later() {
        let (dir, plain) = plain_folder();
        let keyring = TestKeyring::default();
        turn_on_with(dir.path(), &keyring, Some("boot-1")).unwrap();
        assert_eq!(turn_off_with(dir.path(), &keyring), Ok(Place::File));
        assert!(keyring.items.borrow().is_empty());
        assert_plain(dir.path(), &plain);

        turn_on_with(dir.path(), &keyring, Some("boot-1")).unwrap();
        keyring.locked.set(true);
        assert_eq!(turn_off_with(dir.path(), &keyring), Ok(Place::File));
        assert_eq!(keyring.items.borrow().len(), 1);
        keyring.locked.set(false);
        start(dir.path(), &keyring, "boot-2");
        assert!(keyring.items.borrow().is_empty());
        assert_plain(dir.path(), &plain);
    }

    /// The power goes after each step on the way out: the next start has the same
    /// device, and finishes.
    #[test]
    fn coming_out_can_stop_anywhere() {
        for steps in 1..=4 {
            let (dir, keyring, plain) = sealed_folder();
            turn_off_with(dir.path(), &keyring).unwrap();
            let key = open_sealed(dir.path(), &keyring, false).unwrap();
            let protector = SecretServiceProtector::from_key(&key);
            Wish { into: false, boot: None, key: Some(fingerprint(&key)) }.write(dir.path()).unwrap();
            if steps >= 2 {
                reseal_rest(dir.path(), &protector, false).unwrap();
            }
            if steps >= 3 {
                nectarlink_core::unseal_device_key(dir.path(), &protector).unwrap();
            }
            if steps >= 4 {
                keyring.remove(&key).unwrap();
            }
            let chosen = start(dir.path(), &keyring, "boot-3");
            assert_eq!(chosen.place, Place::File, "after {steps}");
            assert_eq!(opened(dir.path(), &chosen), [7; 32], "after {steps}");
            assert_plain(dir.path(), &plain);
            assert!(keyring.items.borrow().is_empty(), "after {steps}");
        }
    }

    #[test]
    fn a_sealed_key_waits_for_its_keyring_and_is_never_made_anew() {
        let (dir, keyring, _) = sealed_folder();
        let sealed = read(dir.path(), IDENTITY);
        let problem = |keyring: &TestKeyring, ask| {
            let problem = choose(dir.path(), keyring, Some("boot-3"), ask).err();
            assert_eq!(read(dir.path(), IDENTITY), sealed);
            assert!(!dir.path().join(WISH_FILE).exists());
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
    fn a_new_key_starts_in_its_file() {
        let (dir, _, _) = sealed_folder();
        let empty = TestKeyring::default();
        assert_eq!(choose(dir.path(), &empty, Some("boot-3"), true).err(), Some(Problem::Missing));
        nectarlink_core::set_device_key_aside(dir.path()).unwrap();
        let chosen = start(dir.path(), &empty, "boot-3");
        assert_eq!((chosen.place, chosen.protector.id()), (Place::File, 0));
        assert!(!dir.path().join(IDENTITY).exists(), "the core makes it");
    }

    #[test]
    fn another_platforms_key_is_left_to_the_core() {
        let dir = tempfile::tempdir().unwrap();
        let mac = [b"NLK1\x02".as_slice(), &[1; 60]].concat();
        std::fs::write(dir.path().join(IDENTITY), &mac).unwrap();
        let keyring = TestKeyring::default();
        assert_eq!(start(dir.path(), &keyring, "boot-1").place, Place::File);
        assert_eq!(read(dir.path(), IDENTITY), mac);
        assert_eq!(keyring.looked.get(), 0);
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
        // Only the one that's meant goes.
        SecretService::add_kind(kind, &[43; KEY_LEN]).unwrap();
        SecretService::remove_kind(kind, &[43; KEY_LEN]).unwrap();
        assert_eq!(find(Look::IfOpen).unwrap().keys, [key]);

        let conn = Connection::open(zbus::connection::Builder::session()).unwrap();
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
            let _ = item.call::<_, OwnedObjectPath>("Delete", &());
        }
    }
}
