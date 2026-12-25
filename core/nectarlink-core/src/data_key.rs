// SPDX-License-Identifier: MPL-2.0
//! Sealing for this device's own data (copied pictures, the clipboard history, what
//! waits in the send queue, the notification history): a random AES-256-GCM key, kept in a
//! file the platform's key store seals. The key store itself is made for keys, not
//! pictures: Windows takes about 70 ms for each MB, so a copied photo held everything up
//! for more than a second.
//!
//! What was sealed by the key store directly, by an earlier version, is still opened.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use zeroize::Zeroizing;

use crate::{
    identity::{KeyProtector, PlainKeyProtector},
    state_file,
};

const KEY_LEN: usize = 32;
/// How data sealed under the key starts; the nonce and the ciphertext follow.
const MAGIC: &[u8] = b"NLDK\x01";

/// Seals and opens this device's own data as a [`KeyProtector`].
pub struct DataKey {
    store: Arc<dyn KeyProtector>,
    path: PathBuf,
    /// Once it was read or made. A key store that's locked is asked again next time.
    key: Mutex<Option<Arc<LessSafeKey>>>,
}

impl std::fmt::Debug for DataKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataKey(..)")
    }
}

impl DataKey {
    /// The key in the file `name` of `data_dir`, sealed by `store`. Made with the first
    /// thing sealed. Each kind of data has its own, so clearing one never costs another.
    pub fn new(data_dir: &Path, name: &str, store: Arc<dyn KeyProtector>) -> Self {
        Self { store, path: data_dir.join(name), key: Mutex::new(None) }
    }

    /// A key that's never written anywhere: what it seals can be opened until the
    /// process ends, and by nothing after that.
    pub fn for_this_run() -> io::Result<Self> {
        let key = data_key(&random_key()?)?;
        Ok(Self {
            store: Arc::new(PlainKeyProtector),
            path: PathBuf::new(),
            key: Mutex::new(Some(Arc::new(key))),
        })
    }

    /// The key, made if there's none yet and `make` says so. An unreadable one is an
    /// error, never replaced: what it sealed would be lost for good.
    fn key(&self, make: bool) -> io::Result<Arc<LessSafeKey>> {
        let mut kept = self.key.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(key) = kept.as_ref() {
            return Ok(key.clone());
        }
        let (raw, sealed) = match fs::read(&self.path) {
            Ok(file) => (Zeroizing::new(self.store.unprotect(&file)?), self.store.is_sealed(&file)),
            Err(e) if e.kind() == io::ErrorKind::NotFound && make => {
                let raw = random_key()?;
                self.write(&raw)?;
                (raw, true)
            }
            Err(e) => return Err(e),
        };
        let key = Arc::new(data_key(&raw)?);
        // From before the platform had a key store. The same key, so what it sealed
        // still opens, and either file does if this is cut off.
        if !sealed && let Err(e) = self.write(&raw) {
            tracing::warn!(error = %e, "can't seal a data key yet");
        }
        *kept = Some(key.clone());
        Ok(key)
    }

    /// Keeps `raw` in the file, sealed.
    fn write(&self, raw: &[u8]) -> io::Result<()> {
        let sealed = self.store.protect(raw)?;
        // What this seals is as lost as a key that doesn't come back.
        if **Zeroizing::new(self.store.unprotect(&sealed)?) != *raw {
            return Err(io::Error::other("the key store doesn't give back what it sealed"));
        }
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let unfinished = self.path.with_extension("key.tmp");
        write_synced(&unfinished, &sealed)?;
        fs::rename(&unfinished, &self.path)?;
        state_file::sync_folder_of(&self.path);
        Ok(())
    }

    /// Lets go of a key that can't be read, so there's a new one from now on. Only when
    /// the user clears what it sealed.
    pub fn replace_unreadable(&self) {
        let unreadable = self.key(false).is_err_and(|e| e.kind() != io::ErrorKind::NotFound);
        if unreadable && let Err(e) = fs::remove_file(&self.path) {
            tracing::warn!(error = %e, "can't remove an unreadable data key");
        }
    }

    /// Moves a key the key store can't open out of the way, to `<name>.bad`, so there's a
    /// new one from now on. Only once the key store has opened something else in this run:
    /// until then it may just be locked. A file that can't be read at the moment is an
    /// error, and stays. Returns whether the key was moved.
    pub fn set_aside_unreadable(&self) -> io::Result<bool> {
        let mut kept = self.key.lock().unwrap_or_else(|e| e.into_inner());
        if kept.is_some() {
            return Ok(false);
        }
        let sealed = match state_file::read_bytes(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            read => read?,
        };
        if let Ok(key) = self.store.unprotect(&sealed).map(Zeroizing::new).and_then(|raw| data_key(&raw)) {
            *kept = Some(Arc::new(key));
            return Ok(false);
        }
        state_file::set_aside(&self.path);
        Ok(!self.path.exists())
    }
}

/// What the platform's key store seals in the data folder itself, besides the device key.
/// The rest is sealed with a key in one of these.
pub const KEY_STORE_FILES: [&str; 3] =
    [crate::clipboard_history::KEY_FILE, crate::store::QUEUE_KEY_FILE, crate::localsend::STATE_FILE];

/// Seals the whole file at `path` with `protector`, or, not `sealed`, keeps what it holds as
/// it is. Its content stays the same: what's written is read back and compared before it
/// takes the old file's place, so on an error, or cut off anywhere, there's one or the
/// other. Returns whether it changed. A file that isn't there, or that another key sealed,
/// is left alone.
pub fn reseal_file(path: &Path, protector: &dyn KeyProtector, sealed: bool) -> io::Result<bool> {
    let file = match state_file::read_bytes(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        read => Zeroizing::new(read?),
    };
    if protector.is_sealed(&file) == sealed {
        return Ok(false);
    }
    let Ok(plain) = protector.unprotect(&file).map(Zeroizing::new) else {
        tracing::warn!("a file was sealed by another key; left as it is");
        return Ok(false);
    };
    let new = Zeroizing::new(if sealed { protector.protect(&plain)? } else { plain.to_vec() });
    let written = state_file::beside(path, ".new");
    state_file::write_private(&written, &new)?;
    let read = Zeroizing::new(fs::read(&written)?);
    if *read != *new || *Zeroizing::new(protector.unprotect(&read)?) != *plain {
        return Err(io::Error::other("the new file doesn't read back the same"));
    }
    fs::rename(&written, path)?;
    state_file::sync_folder_of(path);
    Ok(true)
}

fn data_key(raw: &[u8]) -> io::Result<LessSafeKey> {
    UnboundKey::new(&AES_256_GCM, raw)
        .map(LessSafeKey::new)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not a data key"))
}

fn random_key() -> io::Result<Zeroizing<Vec<u8>>> {
    let mut raw = Zeroizing::new(vec![0u8; KEY_LEN]);
    SystemRandom::new().fill(&mut raw).map_err(|_| io::Error::other("no random numbers"))?;
    Ok(raw)
}

/// Writes `bytes` to `path` and to the disk: renamed into place without that, a power cut
/// can leave an empty file under the real name.
pub(crate) fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

impl KeyProtector for DataKey {
    fn id(&self) -> u8 {
        self.store.id()
    }

    fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
        let key = self.key(true)?;
        let mut nonce = [0u8; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).map_err(|_| io::Error::other("no random numbers"))?;
        let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + plaintext.len() + AES_256_GCM.tag_len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&nonce);
        let start = out.len();
        out.extend_from_slice(plaintext);
        let tag = key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(MAGIC),
                &mut out[start..],
            )
            .map_err(|_| io::Error::other("can't seal data"))?;
        out.extend_from_slice(tag.as_ref());
        Ok(out)
    }

    fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>> {
        let sealed = ciphertext.strip_prefix(MAGIC).and_then(|rest| rest.split_first_chunk::<NONCE_LEN>());
        let Some((nonce, sealed)) = sealed else { return self.store.unprotect(ciphertext) };
        let key = self.key(false)?;
        let mut data = sealed.to_vec();
        let len = key
            .open_in_place(Nonce::assume_unique_for_key(*nonce), Aad::from(MAGIC), &mut data)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "damaged data"))?
            .len();
        data.truncate(len);
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::LateKeyProtector;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    const KEY_FILE: &str = "test.key";

    /// A key store that counts the bytes it's given, and can be locked.
    #[derive(Default)]
    struct Slow {
        bytes: AtomicUsize,
        locked: AtomicBool,
    }

    impl Slow {
        fn flip(&self, data: &[u8]) -> io::Result<Vec<u8>> {
            if self.locked.load(Ordering::SeqCst) {
                return Err(io::Error::other("locked"));
            }
            self.bytes.fetch_add(data.len(), Ordering::SeqCst);
            Ok(data.iter().map(|b| b ^ 0x5a).collect())
        }
    }

    impl KeyProtector for Slow {
        fn id(&self) -> u8 {
            9
        }
        fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
            self.flip(plaintext)
        }
        fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>> {
            self.flip(ciphertext)
        }
    }

    #[test]
    fn the_key_store_seals_only_the_key_and_old_data_still_opens() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Slow::default());
        let old = store.protect(b"from before").unwrap();
        let picture = vec![7u8; 1_000_000];

        let sealed = DataKey::new(dir.path(), KEY_FILE, store.clone()).protect(&picture).unwrap();
        assert!(!sealed.windows(64).any(|w| w == &picture[..64]));
        let key = DataKey::new(dir.path(), KEY_FILE, store.clone());
        assert_eq!(key.unprotect(&sealed).unwrap(), picture);
        assert!(store.bytes.load(Ordering::SeqCst) < 200, "the picture never went there");
        assert_eq!(key.unprotect(&old).unwrap(), b"from before");

        let mut damaged = sealed;
        *damaged.last_mut().unwrap() ^= 1;
        assert!(key.unprotect(&damaged).is_err());
    }

    #[test]
    fn a_locked_key_store_never_costs_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Slow::default());
        let sealed = DataKey::new(dir.path(), KEY_FILE, store.clone()).protect(b"kept").unwrap();
        store.locked.store(true, Ordering::SeqCst);
        let key = DataKey::new(dir.path(), KEY_FILE, store.clone());
        assert!(key.unprotect(&sealed).is_err() && key.protect(b"new").is_err());
        store.locked.store(false, Ordering::SeqCst);
        assert_eq!(key.unprotect(&sealed).unwrap(), b"kept");

        // Cleared by the user while it can't be read: a new one from then on.
        fs::write(dir.path().join(KEY_FILE), b"nonsense").unwrap();
        let key = DataKey::new(dir.path(), KEY_FILE, store);
        assert!(key.protect(b"new").is_err());
        key.replace_unreadable();
        let sealed = key.protect(b"new").unwrap();
        assert_eq!(key.unprotect(&sealed).unwrap(), b"new");
    }

    #[test]
    fn a_key_that_wont_open_is_kept_under_another_name() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Slow::default());
        let sealed = DataKey::new(dir.path(), KEY_FILE, store.clone()).protect(b"kept").unwrap();
        // One that opens stays.
        let key = DataKey::new(dir.path(), KEY_FILE, store.clone());
        assert!(!key.set_aside_unreadable().unwrap());
        assert_eq!(key.unprotect(&sealed).unwrap(), b"kept");

        let path = dir.path().join(KEY_FILE);
        fs::write(&path, b"from another account").unwrap();
        let key = DataKey::new(dir.path(), KEY_FILE, store);
        assert!(key.set_aside_unreadable().unwrap());
        assert_eq!(fs::read(dir.path().join("test.key.bad")).unwrap(), b"from another account");
        let sealed = key.protect(b"new").unwrap();
        assert!(path.exists());
        assert_eq!(key.unprotect(&sealed).unwrap(), b"new");
        // None at all: nothing to move.
        let none = DataKey::new(dir.path(), "none.key", Arc::new(Slow::default()));
        assert!(!none.set_aside_unreadable().unwrap());
    }

    #[test]
    fn a_key_from_before_the_key_store_is_sealed_and_stays_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(KEY_FILE);
        let sealed =
            DataKey::new(dir.path(), KEY_FILE, Arc::new(PlainKeyProtector)).protect(b"kept").unwrap();
        let raw = fs::read(&path).unwrap();
        // Cut off while the sealed one was written: the plain one still counts.
        fs::write(path.with_extension("key.tmp"), b"lat").unwrap();

        assert_eq!(
            DataKey::new(dir.path(), KEY_FILE, Arc::new(LateKeyProtector)).unprotect(&sealed).unwrap(),
            b"kept"
        );
        let file = fs::read(&path).unwrap();
        assert!(LateKeyProtector.is_sealed(&file) && !file.windows(raw.len()).any(|w| w == raw));
        assert_eq!(
            DataKey::new(dir.path(), KEY_FILE, Arc::new(LateKeyProtector)).unprotect(&sealed).unwrap(),
            b"kept"
        );
    }

    #[test]
    fn a_file_is_sealed_and_taken_out_again_with_the_same_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("some.key");
        assert!(!reseal_file(&path, &LateKeyProtector, true).unwrap(), "none there: none made");
        assert!(!path.exists());
        fs::write(&path, b"content").unwrap();
        // Left by one that was cut off.
        fs::write(state_file::beside(&path, ".new"), b"con").unwrap();

        assert!(reseal_file(&path, &LateKeyProtector, true).unwrap());
        assert!(LateKeyProtector.is_sealed(&fs::read(&path).unwrap()));
        assert!(!reseal_file(&path, &LateKeyProtector, true).unwrap(), "only once");
        assert!(reseal_file(&path, &LateKeyProtector, false).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"content");
        assert!(!reseal_file(&path, &LateKeyProtector, false).unwrap());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "nothing is left beside it");
    }

    #[test]
    fn a_key_for_this_run_opens_only_its_own() {
        let key = DataKey::for_this_run().unwrap();
        let sealed = key.protect(b"a picture").unwrap();
        assert_eq!(key.unprotect(&sealed).unwrap(), b"a picture");
        assert!(DataKey::for_this_run().unwrap().unprotect(&sealed).is_err());
    }
}
