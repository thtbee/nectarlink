// SPDX-License-Identifier: MPL-2.0
//! Sealing for this device's own data (copied pictures, the clipboard history, what
//! waits in the send queue): a random AES-256-GCM key, kept in a file the platform's key
//! store seals. The key store itself is made for keys, not pictures: Windows takes about
//! 70 ms for each MB, so a copied photo held everything up for more than a second.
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

use crate::identity::KeyProtector;

const KEY_LEN: usize = 32;
/// How data sealed under the key starts; the nonce and the ciphertext follow.
const MAGIC: &[u8] = b"NLDK\x01";

pub(crate) struct DataKey {
    store: Arc<dyn KeyProtector>,
    path: PathBuf,
    /// Once it was read or made. A key store that's locked is asked again next time.
    key: Mutex<Option<Arc<LessSafeKey>>>,
}

impl DataKey {
    /// The key in the file `name` of `data_dir`, sealed by `store`. Made with the first
    /// thing sealed. Each kind of data has its own, so clearing one never costs another.
    pub(crate) fn new(data_dir: &Path, name: &str, store: Arc<dyn KeyProtector>) -> Self {
        Self { store, path: data_dir.join(name), key: Mutex::new(None) }
    }

    /// The key, made if there's none yet and `make` says so. An unreadable one is an
    /// error, never replaced: what it sealed would be lost for good.
    fn key(&self, make: bool) -> io::Result<Arc<LessSafeKey>> {
        let mut kept = self.key.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(key) = kept.as_ref() {
            return Ok(key.clone());
        }
        let raw = match fs::read(&self.path) {
            Ok(sealed) => Zeroizing::new(self.store.unprotect(&sealed)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound && make => self.make()?,
            Err(e) => return Err(e),
        };
        let key = UnboundKey::new(&AES_256_GCM, &raw)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not a data key"))?;
        let key = Arc::new(LessSafeKey::new(key));
        *kept = Some(key.clone());
        Ok(key)
    }

    fn make(&self) -> io::Result<Zeroizing<Vec<u8>>> {
        let mut raw = Zeroizing::new(vec![0u8; KEY_LEN]);
        SystemRandom::new().fill(&mut raw).map_err(|_| io::Error::other("no random numbers"))?;
        let sealed = self.store.protect(&raw)?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let unfinished = self.path.with_extension("key.tmp");
        write_synced(&unfinished, &sealed)?;
        fs::rename(&unfinished, &self.path)?;
        Ok(raw)
    }

    /// Lets go of a key that can't be read, so there's a new one from now on. Only when
    /// the user clears what it sealed.
    pub(crate) fn replace_unreadable(&self) {
        let unreadable = self.key(false).is_err_and(|e| e.kind() != io::ErrorKind::NotFound);
        if unreadable && let Err(e) = fs::remove_file(&self.path) {
            tracing::warn!(error = %e, "can't remove an unreadable data key");
        }
    }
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
}
