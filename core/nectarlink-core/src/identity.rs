// SPDX-License-Identifier: MPL-2.0
//! The device key: created on first launch, stored encrypted at rest.

use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::Arc,
};

use iroh::SecretKey;

use crate::{Error, Result, state_file};

const FILE_NAME: &str = "identity.key";
const MAGIC: &[u8; 4] = b"NLK1";

/// Protects the device key at rest. Each platform provides one: DPAPI on
/// Windows, Android Keystore wrapping on Android (injected by the app).
pub trait KeyProtector: Send + Sync {
    /// A stable one-byte identifier written into the key file.
    fn id(&self) -> u8;
    fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>>;
    fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>>;
    /// Whether `data` was sealed at all. `false` for what was kept as it is before the
    /// platform had a protector and [`KeyProtector::unprotect`] still gives back: whoever
    /// keeps it seals it now.
    fn is_sealed(&self, data: &[u8]) -> bool {
        let _ = data;
        true
    }
}

/// No protection. Only used where no platform protector exists (tests,
/// headless tools); a warning is logged when it is used for a real key.
#[derive(Debug, Default, Clone, Copy)]
pub struct PlainKeyProtector;

impl KeyProtector for PlainKeyProtector {
    fn id(&self) -> u8 {
        0
    }
    fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
        Ok(plaintext.to_vec())
    }
    fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>> {
        Ok(ciphertext.to_vec())
    }
}

/// A key store that came later: what it didn't seal it gives back as it is.
#[cfg(test)]
pub(crate) struct LateKeyProtector;

#[cfg(test)]
impl KeyProtector for LateKeyProtector {
    fn id(&self) -> u8 {
        9
    }
    fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
        Ok([b"late".as_slice(), &plaintext.iter().map(|b| b ^ 0x5a).collect::<Vec<_>>()].concat())
    }
    fn unprotect(&self, data: &[u8]) -> io::Result<Vec<u8>> {
        Ok(match data.strip_prefix(b"late") {
            Some(sealed) => sealed.iter().map(|b| b ^ 0x5a).collect(),
            None => data.to_vec(),
        })
    }
    fn is_sealed(&self, data: &[u8]) -> bool {
        data.starts_with(b"late")
    }
}

/// The best protector available on this platform.
pub fn default_protector() -> Arc<dyn KeyProtector> {
    #[cfg(windows)]
    {
        Arc::new(dpapi::DpapiKeyProtector)
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(keychain::KeychainKeyProtector)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Arc::new(PlainKeyProtector)
    }
}

/// Loads the device key from `dir`, creating and saving a new one on first
/// launch.
pub(crate) fn load_or_create(dir: &Path, protector: &dyn KeyProtector) -> Result<SecretKey> {
    let path = dir.join(FILE_NAME);
    match fs::read(&path) {
        Ok(bytes) => {
            let key = match decode(&bytes, protector) {
                Ok(key) => key,
                // A key written by an earlier macOS build, before this
                // platform had a protector (method 0), is upgraded in place so
                // the device keeps its identity and doesn't have to pair again.
                // Only macOS does this here; on Linux the app does, once its
                // keyring has proved itself ([`seal_device_key`]). On Windows a
                // method-0 file must stay refused: re-sealing one under DPAPI
                // would adopt a plain key dropped into the data folder as this
                // PC's identity, and whoever wrote it would hold the private key.
                #[cfg(target_os = "macos")]
                Err(_) if protector.id() != 0 && bytes.get(MAGIC.len()) == Some(&0) => {
                    seal_plain(&path, &bytes, protector)?
                }
                Err(e) => return Err(e),
            };
            Ok(key)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let key = SecretKey::generate();
            if protector.id() == 0 {
                tracing::warn!("device key is stored without platform protection");
            }
            write_atomically(&path, &encode_checked(&key, protector)?)?;
            tracing::info!(device = %crate::device_id(&key.public()).short(), "created device identity");
            Ok(key)
        }
        Err(e) => Err(e.into()),
    }
}

/// Whether `dir` has a device key yet, one that opens or not.
pub(crate) fn has_device_key(dir: &Path) -> bool {
    !fs::symlink_metadata(dir.join(FILE_NAME)).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

/// The protection method of the device key stored in `dir`, or `None` when
/// there is no key file yet (or it isn't one). Lets an app tell whether the key
/// is already sealed before it picks a protector. A file that's there but can't
/// be read is an error: whether it's sealed isn't known then.
pub fn stored_key_method(dir: &Path) -> io::Result<Option<u8>> {
    match state_file::read_bytes(&dir.join(FILE_NAME)) {
        Ok(bytes) => Ok(bytes.strip_prefix(MAGIC.as_slice()).and_then(|rest| rest.first().copied())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Whether `protector` opens the device key stored in `dir`.
pub fn opens_device_key(dir: &Path, protector: &dyn KeyProtector) -> bool {
    fs::read(dir.join(FILE_NAME)).is_ok_and(|bytes| decode(&bytes, protector).is_ok())
}

/// Seals the device key an earlier version stored in `dir` without protection. It stays
/// the same key, so nothing has to be paired again. On an error the file is as it was;
/// `protector` must be one that's still there after a power cut. Only while no
/// [`crate::Node`] runs on `dir`.
pub fn seal_device_key(dir: &Path, protector: &dyn KeyProtector) -> Result<()> {
    let path = dir.join(FILE_NAME);
    let bytes = fs::read(&path)?;
    seal_plain(&path, &bytes, protector).map(drop)
}

/// Takes the protection off the device key stored in `dir`: the same key, in a file only
/// the user can read. For a key store the user stops using; everything else it sealed has
/// to be out by then. On an error the file is as it was. Only while no [`crate::Node`]
/// runs on `dir`.
pub fn unseal_device_key(dir: &Path, protector: &dyn KeyProtector) -> Result<()> {
    let path = dir.join(FILE_NAME);
    let key = decode(&fs::read(&path)?, protector)?;
    write_atomically(&path, &encode_checked(&key, &PlainKeyProtector)?)?;
    tracing::info!("took the platform protection off the device key");
    Ok(())
}

fn seal_plain(path: &Path, plain: &[u8], protector: &dyn KeyProtector) -> Result<SecretKey> {
    let key = decode(plain, &PlainKeyProtector)?;
    write_atomically(path, &encode_checked(&key, protector)?)?;
    tracing::info!("upgraded the device key to platform protection");
    Ok(key)
}

/// [`encode`]d, once what comes out of it is the same key again: a seal that
/// can't be opened would cost the identity.
fn encode_checked(key: &SecretKey, protector: &dyn KeyProtector) -> Result<Vec<u8>> {
    let sealed = encode(key, protector)?;
    if decode(&sealed, protector)?.to_bytes() != key.to_bytes() {
        return Err(Error::DeviceKey("it doesn't come back the same once it's sealed".into()));
    }
    Ok(sealed)
}

fn encode(key: &SecretKey, protector: &dyn KeyProtector) -> Result<Vec<u8>> {
    let sealed = protector.protect(&key.to_bytes())?;
    let mut out = Vec::with_capacity(MAGIC.len() + 1 + sealed.len());
    out.extend_from_slice(MAGIC);
    out.push(protector.id());
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Moves a device key that can't be opened out of the way (it's kept, under
/// a new name, never deleted), so the next start makes a new one. This device is
/// a new one to every peer then: each has to pair again. What was sealed with
/// the old key or belongs to it goes too: copied text, links and pictures
/// waiting to be sent, chats from apps, and unlocking with a phone. The clipboard history
/// stays if it still opens; the next start finds out. Only while no [`crate::Node`] runs
/// on `data_dir`.
pub fn set_device_key_aside(data_dir: &Path) -> Result<()> {
    // What lost the device key (a reset Windows password) lost the send queue's too, which
    // the chats have as well, and an unreadable one is never replaced: nothing could wait
    // for an offline device again, and no chat be kept.
    let queue_key = crate::store::QUEUE_KEY_FILE;
    let taken = |name: &String| fs::symlink_metadata(data_dir.join(name)).is_ok();
    let now = crate::now_unix();
    let (aside, queue_aside) = (0..)
        .map(|n| (format!("identity-{}.old", now + n), format!("{queue_key}-{}.old", now + n)))
        .find(|(aside, queue_aside)| !taken(aside) && !taken(queue_aside))
        .ok_or_else(|| Error::Internal("no name left for the old key".into()))?;
    match fs::rename(data_dir.join(FILE_NAME), data_dir.join(aside)) {
        Ok(()) => tracing::info!("set the device key aside"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    match fs::rename(data_dir.join(queue_key), data_dir.join(queue_aside)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            tracing::warn!(error = %e, "can't set the send queue's key aside");
        }
        _ => {}
    }
    if let Err(e) = crate::store::Store::open(data_dir).and_then(|store| store.forget_device_key()) {
        tracing::warn!(error = %e, "can't clear what the old device key sealed");
    }
    Ok(())
}

fn decode(bytes: &[u8], protector: &dyn KeyProtector) -> Result<SecretKey> {
    let corrupt = || Error::DeviceKey("the file is corrupt".into());
    let rest = bytes.strip_prefix(MAGIC.as_slice()).ok_or_else(corrupt)?;
    let (&method, sealed) = rest.split_first().ok_or_else(corrupt)?;
    if method != protector.id() {
        return Err(Error::DeviceKey(format!(
            "it's protected with method {method}, but this build uses {}",
            protector.id()
        )));
    }
    let plain = protector.unprotect(sealed).map_err(|e| Error::DeviceKey(e.to_string()))?;
    let bytes: [u8; 32] = plain.as_slice().try_into().map_err(|_| corrupt())?;
    Ok(SecretKey::from_bytes(&bytes))
}

/// Writes via a temporary file and rename, so a crash never leaves a
/// half-written key behind.
fn write_atomically(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        // A fresh file, private from the start: a leftover (or a link) at
        // the temporary path is removed rather than written through.
        let _ = fs::remove_file(&tmp);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
    }
    if fs::read(&tmp)? != data {
        return Err(io::Error::other("the new key file doesn't read back the same"));
    }
    fs::rename(&tmp, path)?;
    state_file::sync_folder_of(path);
    Ok(())
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod dpapi {
    //! Windows Data Protection API: encrypts with a key tied to the current
    //! Windows user account.

    use std::{io, ptr, slice};

    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };

    use super::KeyProtector;

    /// Extra entropy so other apps of the same user can't trivially decrypt
    /// our blob with a bare `CryptUnprotectData` call.
    const ENTROPY: &[u8] = b"nectarlink/identity/v1";

    #[derive(Debug, Default, Clone, Copy)]
    pub struct DpapiKeyProtector;

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
    }

    /// Copies a DPAPI output blob into a Vec and frees the original.
    ///
    /// # Safety
    /// `out` must have been filled by a successful DPAPI call.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: DPAPI returns a valid buffer of `cbData` bytes allocated with LocalAlloc.
        let data = unsafe { slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        // SAFETY: the buffer was allocated by DPAPI with LocalAlloc and is freed exactly once.
        unsafe { LocalFree(Some(HLOCAL(out.pbData.cast()))) };
        data
    }

    impl KeyProtector for DpapiKeyProtector {
        fn id(&self) -> u8 {
            1
        }

        fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
            let input = blob(plaintext);
            let entropy = blob(ENTROPY);
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() };
            // SAFETY: all pointers reference live buffers for the duration of the call.
            unsafe {
                CryptProtectData(
                    &input,
                    windows::core::w!("NectarLink device key"),
                    Some(&entropy),
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            }
            .map_err(io::Error::other)?;
            // SAFETY: the call succeeded, so `out` holds a DPAPI-allocated buffer.
            Ok(unsafe { take(out) })
        }

        fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>> {
            let input = blob(ciphertext);
            let entropy = blob(ENTROPY);
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() };
            // SAFETY: all pointers reference live buffers for the duration of the call.
            unsafe {
                CryptUnprotectData(
                    &input,
                    None,
                    Some(&entropy),
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            }
            .map_err(io::Error::other)?;
            // SAFETY: the call succeeded, so `out` holds a DPAPI-allocated buffer.
            Ok(unsafe { take(out) })
        }
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod keychain {
    //! macOS Keychain protection: the device key and the clipboard vault are
    //! sealed with a 256-bit key that lives in the user's login Keychain, so a
    //! copy of the data directory alone can't act as this Mac.
    //!
    //! The Keychain protects the *key*, and AES-256-GCM seals each payload with
    //! it: one protector is asked for several unrelated blobs (the identity key,
    //! the clipboard index and its images), so a single Keychain item can't hold
    //! them all. Security.framework is called directly, so no crate is added.

    use std::{
        ffi::{CString, c_void},
        io, ptr,
        sync::{Mutex, OnceLock},
    };

    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};

    use super::KeyProtector;

    /// Keychain service and account of the key-encryption key. Both are
    /// versioned: changing either locks an existing install out of its identity.
    const SERVICE: &str = "app.nectarlink.identity";
    const ACCOUNT: &str = "key-encryption-key-v1";
    /// Domain separation for the AEAD.
    const AAD: &[u8] = b"nectarlink/keychain/v1";
    const KEY_LEN: usize = 32;

    // CoreFoundation / Security status codes handled here.
    const ERR_SUCCESS: i32 = 0;
    const ERR_ITEM_NOT_FOUND: i32 = -25_300;
    const ERR_DUPLICATE_ITEM: i32 = -25_299;
    /// `kCFStringEncodingUTF8`.
    const UTF8: u32 = 0x0800_0100;

    type CFTypeRef = *const c_void;
    type CFIndex = isize;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        static kCFBooleanTrue: CFTypeRef;
        fn CFStringCreateWithCString(alloc: CFTypeRef, text: *const i8, encoding: u32) -> CFTypeRef;
        fn CFDataCreate(alloc: CFTypeRef, bytes: *const u8, len: CFIndex) -> CFTypeRef;
        fn CFDataGetBytePtr(data: CFTypeRef) -> *const u8;
        fn CFDataGetLength(data: CFTypeRef) -> CFIndex;
        fn CFDictionaryCreate(
            alloc: CFTypeRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            count: CFIndex,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> CFTypeRef;
        fn CFRelease(value: CFTypeRef);
    }

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecClass: CFTypeRef;
        static kSecClassGenericPassword: CFTypeRef;
        static kSecAttrService: CFTypeRef;
        static kSecAttrAccount: CFTypeRef;
        static kSecValueData: CFTypeRef;
        static kSecReturnData: CFTypeRef;
        static kSecMatchLimit: CFTypeRef;
        static kSecMatchLimitOne: CFTypeRef;
        fn SecItemAdd(attributes: CFTypeRef, result: *mut CFTypeRef) -> i32;
        fn SecItemCopyMatching(query: CFTypeRef, result: *mut CFTypeRef) -> i32;
    }

    /// A CoreFoundation object this module owns, released on drop.
    struct Cf(CFTypeRef);

    impl Drop for Cf {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: every `Cf` holds one reference from a Create call or
                // from `SecItemCopyMatching`, released exactly once here.
                unsafe { CFRelease(self.0) };
            }
        }
    }

    /// The user (or a policy) refused Keychain access. Unsigned development
    /// builds change code identity on every rebuild, so this is the common
    /// failure there and the message should say what to do about it.
    const ERR_AUTH_FAILED: i32 = -25_293;
    const ERR_INTERACTION_NOT_ALLOWED: i32 = -25_308;

    fn failure(what: &str, status: i32) -> io::Error {
        if matches!(status, ERR_AUTH_FAILED | ERR_INTERACTION_NOT_ALLOWED) {
            return io::Error::other(format!(
                "macOS Keychain {what} was refused (OSStatus {status}); allow Nectarlink access to the login Keychain, then start it again"
            ));
        }
        io::Error::other(format!("macOS Keychain {what} failed (OSStatus {status})"))
    }

    fn cf_string(value: &str) -> io::Result<Cf> {
        let text = CString::new(value).map_err(|_| io::Error::other("Keychain name has a NUL"))?;
        // SAFETY: `text` is a live NUL-terminated string for the whole call.
        let string = unsafe { CFStringCreateWithCString(ptr::null(), text.as_ptr(), UTF8) };
        if string.is_null() {
            return Err(io::Error::other("cannot build a Keychain string"));
        }
        Ok(Cf(string))
    }

    fn cf_data(bytes: &[u8]) -> io::Result<Cf> {
        // SAFETY: `bytes` is valid for `bytes.len()` reads while it's copied.
        let data = unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as CFIndex) };
        if data.is_null() {
            return Err(io::Error::other("cannot build Keychain data"));
        }
        Ok(Cf(data))
    }

    fn cf_dictionary(pairs: &[(CFTypeRef, CFTypeRef)]) -> io::Result<Cf> {
        let keys: Vec<CFTypeRef> = pairs.iter().map(|(key, _)| *key).collect();
        let values: Vec<CFTypeRef> = pairs.iter().map(|(_, value)| *value).collect();
        // SAFETY: both vectors are live for the call and hold `pairs.len()`
        // valid CoreFoundation objects, as do the type callbacks.
        let dictionary = unsafe {
            CFDictionaryCreate(
                ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                pairs.len() as CFIndex,
                ptr::addr_of!(kCFTypeDictionaryKeyCallBacks),
                ptr::addr_of!(kCFTypeDictionaryValueCallBacks),
            )
        };
        if dictionary.is_null() {
            return Err(io::Error::other("cannot build a Keychain query"));
        }
        Ok(Cf(dictionary))
    }

    /// The Keychain item that names the key-encryption key.
    fn entry(service: &Cf, account: &Cf) -> Vec<(CFTypeRef, CFTypeRef)> {
        // SAFETY: these are the Security.framework constants, always valid.
        unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
                (kSecAttrAccount, account.0),
            ]
        }
    }

    /// The key-encryption key, created on first use and cached for this process.
    ///
    /// A locked Keychain is an error rather than a silent fallback: sealing the
    /// device key without platform protection is what this module exists to
    /// stop.
    fn key_encryption_key() -> io::Result<&'static [u8; KEY_LEN]> {
        static KEY: OnceLock<[u8; KEY_LEN]> = OnceLock::new();
        static CREATE: Mutex<()> = Mutex::new(());

        if let Some(key) = KEY.get() {
            return Ok(key);
        }
        // Serialize creation: one key must win, and every later payload has to
        // be sealed with the key that is actually stored.
        let _guard = CREATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(key) = KEY.get() {
            return Ok(key);
        }
        let key = resolve_kek(read_kek, write_kek, rand::random::<[u8; KEY_LEN]>)?;
        Ok(KEY.get_or_init(|| key))
    }

    fn resolve_kek(
        mut read: impl FnMut() -> io::Result<Option<[u8; KEY_LEN]>>,
        mut write: impl FnMut(&[u8; KEY_LEN]) -> io::Result<bool>,
        fresh: impl FnOnce() -> [u8; KEY_LEN],
    ) -> io::Result<[u8; KEY_LEN]> {
        match read()? {
            Some(key) => Ok(key),
            None => {
                let fresh = fresh();
                // `false`: another process created the item first, and the
                // key it wrote is the one that opens this install's data.
                if write(&fresh)? {
                    Ok(fresh)
                } else {
                    read()?.ok_or_else(|| {
                        io::Error::other("the Keychain key already existed but could not be read back")
                    })
                }
            }
        }
    }

    fn read_kek() -> io::Result<Option<[u8; KEY_LEN]>> {
        let service = cf_string(SERVICE)?;
        let account = cf_string(ACCOUNT)?;
        let mut pairs = entry(&service, &account);
        // SAFETY: the two extra constants are valid, and `cf_dictionary` keeps
        // every element live for the call.
        unsafe {
            pairs.push((kSecReturnData, kCFBooleanTrue));
            pairs.push((kSecMatchLimit, kSecMatchLimitOne));
        }
        let query = cf_dictionary(&pairs)?;
        drop(pairs);

        let mut result: CFTypeRef = ptr::null();
        // SAFETY: `query` is a valid dictionary and `result` receives one
        // reference on success (released by `Cf`).
        let status = unsafe { SecItemCopyMatching(query.0, &mut result) };
        if status == ERR_ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != ERR_SUCCESS {
            return Err(failure("read", status));
        }
        let data = Cf(result);
        if data.0.is_null() {
            return Err(io::Error::other("the Keychain returned no key data"));
        }
        // SAFETY: `data` is a CFData returned by the Keychain.
        let (bytes, len) = unsafe { (CFDataGetBytePtr(data.0), CFDataGetLength(data.0)) };
        if bytes.is_null() || len != KEY_LEN as CFIndex {
            return Err(io::Error::other("the Keychain key has the wrong length"));
        }
        // SAFETY: the call above proved exactly `KEY_LEN` readable bytes.
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(unsafe { std::slice::from_raw_parts(bytes, KEY_LEN) });
        Ok(Some(key))
    }

    /// Stores the key if the item doesn't exist yet; `false` means another
    /// process created it first, and its key is the one to use.
    fn write_kek(key: &[u8; KEY_LEN]) -> io::Result<bool> {
        let service = cf_string(SERVICE)?;
        let account = cf_string(ACCOUNT)?;
        let value = cf_data(key)?;
        let mut pairs = entry(&service, &account);
        // SAFETY: the constant is valid and the data object is live.
        pairs.push(unsafe { (kSecValueData, value.0) });
        let attributes = cf_dictionary(&pairs)?;
        drop(pairs);

        // SAFETY: `attributes` is a valid dictionary; no result item is wanted.
        match unsafe { SecItemAdd(attributes.0, ptr::null_mut()) } {
            ERR_SUCCESS => Ok(true),
            ERR_DUPLICATE_ITEM => Ok(false),
            status => Err(failure("write", status)),
        }
    }

    fn aead_key(key: &[u8; KEY_LEN]) -> io::Result<LessSafeKey> {
        let key = UnboundKey::new(&AES_256_GCM, key)
            .map_err(|_| io::Error::other("the Keychain key is not a valid AES-256 key"))?;
        Ok(LessSafeKey::new(key))
    }

    /// `nonce || ciphertext || tag`, with a fresh random nonce every time.
    fn seal(key: &[u8; KEY_LEN], plaintext: &[u8]) -> io::Result<Vec<u8>> {
        let key = aead_key(key)?;
        let nonce: [u8; NONCE_LEN] = rand::random();
        let mut sealed = plaintext.to_vec();
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(AAD), &mut sealed)
            .map_err(|_| io::Error::other("cannot seal with the Keychain key"))?;
        let mut out = Vec::with_capacity(NONCE_LEN + sealed.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    fn open(key: &[u8; KEY_LEN], sealed: &[u8]) -> io::Result<Vec<u8>> {
        if sealed.len() < NONCE_LEN + AES_256_GCM.tag_len() {
            return Err(io::Error::other("the sealed data is too short"));
        }
        let key = aead_key(key)?;
        let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
        let nonce =
            Nonce::try_assume_unique_for_key(nonce).map_err(|_| io::Error::other("bad sealed data"))?;
        let mut out = ciphertext.to_vec();
        let plain = key
            .open_in_place(nonce, Aad::from(AAD), &mut out)
            .map_err(|_| io::Error::other("this data was sealed with another Keychain key"))?;
        Ok(plain.to_vec())
    }

    /// The device key, the clipboard index and clipboard images are sealed
    /// with a key in the login Keychain. Removing the item makes the data
    /// unreadable, which is the intended failure.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct KeychainKeyProtector;

    impl KeyProtector for KeychainKeyProtector {
        /// `NLK1` method 2: Keychain key, AES-256-GCM.
        fn id(&self) -> u8 {
            2
        }

        fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
            seal(key_encryption_key()?, plaintext)
        }

        fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>> {
            open(key_encryption_key()?, ciphertext)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn key_of(byte: u8) -> [u8; KEY_LEN] {
            [byte; KEY_LEN]
        }

        #[test]
        fn seals_and_opens() {
            let key = key_of(7);
            let sealed = seal(&key, b"the device key").unwrap();
            assert_ne!(&sealed[NONCE_LEN..], b"the device key");
            assert_eq!(open(&key, &sealed).unwrap(), b"the device key");
        }

        #[test]
        fn every_seal_uses_a_fresh_nonce() {
            let key = key_of(7);
            assert_ne!(seal(&key, b"same").unwrap(), seal(&key, b"same").unwrap());
        }

        #[test]
        fn rejects_tampering_and_another_key() {
            let key = key_of(7);
            let mut sealed = seal(&key, b"the device key").unwrap();
            let last = sealed.len() - 1;
            sealed[last] ^= 1;
            assert!(open(&key, &sealed).is_err(), "tampered tag must fail");
            assert!(open(&key_of(8), &seal(&key, b"x").unwrap()).is_err(), "another key must fail");
            assert!(open(&key, &[0u8; 4]).is_err(), "short input must fail");
        }

        #[test]
        fn duplicate_write_with_missing_reread_fails_instead_of_using_unsaved_key() {
            let mut calls = 0usize;
            let err = resolve_kek(
                || {
                    calls += 1;
                    Ok(None)
                },
                |_| Ok(false),
                || key_of(9),
            )
            .unwrap_err();
            assert_eq!(calls, 2);
            assert!(err.to_string().contains("could not be read back"), "{err}");

            let existing = key_of(4);
            let mut calls = 0usize;
            let resolved = resolve_kek(
                || {
                    calls += 1;
                    if calls == 1 { Ok(None) } else { Ok(Some(existing)) }
                },
                |_| Ok(false),
                || key_of(9),
            )
            .unwrap();
            assert_eq!(calls, 2);
            assert_eq!(resolved, existing);

            let fresh = key_of(5);
            assert_eq!(resolve_kek(|| Ok(None), |_| Ok(true), || fresh).unwrap(), fresh);

            let mut wrote = false;
            assert_eq!(
                resolve_kek(
                    || Ok(Some(existing)),
                    |_| {
                        wrote = true;
                        Ok(true)
                    },
                    || panic!("should not generate a fresh key when one exists"),
                )
                .unwrap(),
                existing
            );
            assert!(!wrote);
        }

        #[test]
        #[ignore = "needs an unlocked login Keychain"]
        fn keychain_round_trip() {
            let protector = KeychainKeyProtector;
            let sealed = protector.protect(b"the device key").unwrap();
            assert_eq!(protector.unprotect(&sealed).unwrap(), b"the device key");
        }
    }
}

/// This install's secret, for the app to put in its own [`DeviceInfo::install_id`]: a
/// salted BLAKE3 hash of a platform ID that survives app reinstalls (Android's
/// `ANDROID_ID`, which is this app's own on that phone, Windows' `MachineGuid`, Linux's
/// machine ID). It never leaves the device: the core takes it out of the description it
/// sends ([`split_install_secret`]) and gives each peer its own install ID instead
/// ([`InstallKey::id_for`]). The salt keeps it specific to NectarLink, and differs from
/// the one 0.1.6 and older used, whose value they sent to every peer.
///
/// [`DeviceInfo::install_id`]: nectarlink_protocol::messages::DeviceInfo::install_id
pub fn install_id_from(platform_id: &str) -> Option<String> {
    let raw = platform_id.trim();
    if raw.is_empty() {
        return None;
    }
    let mut hasher = blake3::Hasher::new_derive_key("nectarlink 2026 install secret v2");
    hasher.update(raw.as_bytes());
    let hex = hasher.finalize().to_hex();
    Some(hex[..nectarlink_protocol::messages::INSTALL_ID_LEN].to_owned())
}

/// The key this install's per-peer install IDs are made with, from its secret
/// ([`install_id_from`]). Its `Debug` never shows it.
#[derive(Clone)]
pub(crate) struct InstallKey([u8; 32]);

impl std::fmt::Debug for InstallKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InstallKey(..)")
    }
}

impl InstallKey {
    /// The key for `secret`, the app's own install ID; `None` when there's none.
    pub(crate) fn from_secret(secret: &str) -> Option<Self> {
        let secret = secret.trim();
        (!secret.is_empty())
            .then(|| Self(blake3::derive_key("nectarlink 2026 per-peer install id v2", secret.as_bytes())))
    }

    /// The install ID `peer` sees for this install, told only once a pairing is
    /// confirmed (protocol §9.6). The same for that peer on every pairing, also after a
    /// reinstall here (so it replaces its old entry there), and different for every
    /// other peer, so two of them can't tell they know the same device by it.
    pub(crate) fn id_for(&self, peer: &nectarlink_protocol::DeviceId) -> String {
        let hex = blake3::keyed_hash(&self.0, peer.as_bytes()).to_hex();
        hex[..nectarlink_protocol::messages::INSTALL_ID_LEN].to_owned()
    }

    /// Which account on this computer this is, as `peer` sees it: what tells two
    /// accounts with the same install ID apart. Made with this install's key, so the
    /// account can't be found by trying them all, and made for that peer alone.
    pub(crate) fn account_for(&self, peer: &nectarlink_protocol::DeviceId, account: &Account) -> String {
        self.named_for(peer, "nectarlink 2026 per-peer account id v1", &account.0)
    }

    /// Which computer this is, as `peer` sees it: what tells two computers with a copy
    /// of one system apart. Made as [`Self::account_for`] is.
    pub(crate) fn computer_for(&self, peer: &nectarlink_protocol::DeviceId, computer: &Computer) -> String {
        self.named_for(peer, "nectarlink 2026 per-peer computer id v1", &computer.0)
    }

    fn named_for(&self, peer: &nectarlink_protocol::DeviceId, context: &str, name: &str) -> String {
        let key = blake3::derive_key(context, &self.0);
        let mut hasher = blake3::Hasher::new_keyed(&key);
        hasher.update(peer.as_bytes());
        hasher.update(name.as_bytes());
        let hex = hasher.finalize().to_hex();
        hex[..nectarlink_protocol::messages::INSTALL_ID_LEN].to_owned()
    }
}

/// The account on this computer the app runs in, as the app names it
/// ([`crate::NodeConfig::account`]). It never leaves the device, and its `Debug` never
/// shows it.
#[derive(Clone)]
pub(crate) struct Account(String);

impl Account {
    pub(crate) fn new(name: &str) -> Option<Self> {
        let name = name.trim();
        (!name.is_empty()).then(|| Self(name.to_owned()))
    }
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account(..)")
    }
}

/// The computer the app runs on, as its hardware names it
/// ([`crate::NodeConfig::computer`]). Kept as [`Account`] is.
#[derive(Clone)]
pub(crate) struct Computer(String);

impl Computer {
    pub(crate) fn new(name: &str) -> Option<Self> {
        let name = name.trim();
        (!name.is_empty()).then(|| Self(name.to_owned()))
    }
}

impl std::fmt::Debug for Computer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Computer(..)")
    }
}

/// This device's description as it's sent, and the key for its per-peer install
/// IDs: the app's install ID is its secret, so it's taken out.
pub(crate) fn split_install_secret(
    mut device: nectarlink_protocol::messages::DeviceInfo,
) -> (nectarlink_protocol::messages::DeviceInfo, Option<InstallKey>) {
    let key = device.install_id.take().as_deref().and_then(InstallKey::from_secret);
    (device, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands in for a platform protector so tests never touch the real
    /// Keychain or DPAPI.
    struct TestProtector;

    impl KeyProtector for TestProtector {
        fn id(&self) -> u8 {
            9
        }
        fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
            Ok(plaintext.iter().map(|b| b ^ 0xA5).collect())
        }
        fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>> {
            Ok(ciphertext.iter().map(|b| b ^ 0xA5).collect())
        }
    }

    #[test]
    fn creates_then_reloads_the_same_key() {
        let dir = tempfile::tempdir().unwrap();
        let protector = TestProtector;
        let first = load_or_create(dir.path(), &protector).unwrap();
        let second = load_or_create(dir.path(), &protector).unwrap();
        assert_eq!(first.public(), second.public());
    }

    #[test]
    fn key_file_does_not_contain_the_plain_key_when_protected() {
        let dir = tempfile::tempdir().unwrap();
        let protector = TestProtector;
        let key = load_or_create(dir.path(), &protector).unwrap();
        let file = fs::read(dir.path().join(FILE_NAME)).unwrap();
        let raw = key.to_bytes();
        assert!(!file.windows(raw.len()).any(|w| w == raw), "plaintext key found on disk");
    }

    /// The in-place upgrade is macOS-only (see `load_or_create`), so this test
    /// is too: on Windows and Linux the same file must stay refused.
    #[cfg(target_os = "macos")]
    #[test]
    fn upgrades_a_plain_key_in_place_and_keeps_the_identity() {
        let dir = tempfile::tempdir().unwrap();
        let key = SecretKey::generate();
        let identity = key.public();
        // A file written before this platform had a protector (method 0).
        write_atomically(&dir.path().join(FILE_NAME), &encode(&key, &PlainKeyProtector).unwrap()).unwrap();

        let upgraded = load_or_create(dir.path(), &TestProtector).unwrap();
        assert_eq!(upgraded.public(), identity, "the device keeps its identity");

        let file = fs::read(dir.path().join(FILE_NAME)).unwrap();
        assert_eq!(file.get(MAGIC.len()), Some(&TestProtector.id()), "rewritten with the protector");
        assert_eq!(
            load_or_create(dir.path(), &TestProtector).unwrap().public(),
            identity,
            "the protected file opens next time"
        );
    }

    /// Windows and Linux must keep refusing a method-`0` file. Re-sealing it
    /// under the platform protector would turn a plain key dropped into the
    /// data folder into this device's trusted identity.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_plain_key_file_is_not_adopted_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let key = SecretKey::generate();
        write_atomically(&dir.path().join(FILE_NAME), &encode(&key, &PlainKeyProtector).unwrap()).unwrap();
        assert!(matches!(load_or_create(dir.path(), &TestProtector), Err(Error::DeviceKey(_))));
    }

    /// Stands in for a system that can't open what it sealed before, as
    /// Windows after a password reset.
    struct RefusingProtector;

    impl KeyProtector for RefusingProtector {
        fn id(&self) -> u8 {
            TestProtector.id()
        }
        fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
            TestProtector.protect(plaintext)
        }
        fn unprotect(&self, _ciphertext: &[u8]) -> io::Result<Vec<u8>> {
            Err(io::Error::other("refused"))
        }
    }

    #[test]
    fn a_key_the_system_cant_open_is_kept_until_its_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let old = load_or_create(dir.path(), &TestProtector).unwrap();
        let sealed = fs::read(dir.path().join(FILE_NAME)).unwrap();
        for _ in 0..2 {
            assert!(matches!(load_or_create(dir.path(), &RefusingProtector), Err(Error::DeviceKey(_))));
        }
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), sealed, "refusing changes nothing");

        // The send queue's key is as lost as this one: the next start makes both anew.
        let queue = dir.path().join(crate::store::QUEUE_KEY_FILE);
        fs::write(&queue, b"sealed before").unwrap();
        set_device_key_aside(dir.path()).unwrap();
        assert!(!queue.exists());
        let new = load_or_create(dir.path(), &TestProtector).unwrap();
        assert_ne!(new.public(), old.public());
        // A second time keeps both old ones.
        set_device_key_aside(dir.path()).unwrap();
        let kept: Vec<Vec<u8>> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".old"))
            .map(|e| fs::read(e.path()).unwrap())
            .collect();
        assert_eq!(kept.len(), 3, "both device keys and the queue's");
        assert!(kept.contains(&sealed));
        assert!(kept.contains(&b"sealed before".to_vec()));
    }

    #[test]
    fn rejects_corrupt_and_mismatched_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), b"garbage").unwrap();
        assert!(matches!(load_or_create(dir.path(), &PlainKeyProtector), Err(Error::DeviceKey(_))));

        let mut wrong_method = MAGIC.to_vec();
        wrong_method.push(42);
        wrong_method.extend_from_slice(&[0; 32]);
        fs::write(dir.path().join(FILE_NAME), wrong_method).unwrap();
        assert!(matches!(load_or_create(dir.path(), &PlainKeyProtector), Err(Error::DeviceKey(_))));
    }

    #[test]
    fn a_sealed_key_is_not_opened_without_its_protector() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(stored_key_method(dir.path()).unwrap(), None, "no key file yet");
        load_or_create(dir.path(), &TestProtector).unwrap();
        assert_eq!(stored_key_method(dir.path()).unwrap(), Some(TestProtector.id()));
        assert!(opens_device_key(dir.path(), &TestProtector));
        assert!(!opens_device_key(dir.path(), &PlainKeyProtector));
        // Nothing is overwritten when the protector is gone: the error says why.
        let before = fs::read(dir.path().join(FILE_NAME)).unwrap();
        assert!(matches!(load_or_create(dir.path(), &PlainKeyProtector), Err(Error::DeviceKey(_))));
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), before);
    }

    #[test]
    fn sealing_a_plain_key_keeps_the_identity_or_changes_nothing() {
        /// Seals, but what comes out isn't what went in.
        struct Broken;
        impl KeyProtector for Broken {
            fn id(&self) -> u8 {
                9
            }
            fn protect(&self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
                Ok(plaintext.to_vec())
            }
            fn unprotect(&self, ciphertext: &[u8]) -> io::Result<Vec<u8>> {
                Ok(ciphertext.iter().map(|b| b ^ 1).collect())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        assert!(seal_device_key(dir.path(), &TestProtector).is_err(), "no key: none is made");
        assert!(!path.exists());

        let identity = load_or_create(dir.path(), &PlainKeyProtector).unwrap().public();
        let plain = fs::read(&path).unwrap();
        for refused in [&Broken as &dyn KeyProtector, &RefusingProtector] {
            assert!(seal_device_key(dir.path(), refused).is_err());
            assert_eq!(fs::read(&path).unwrap(), plain);
        }
        // The power went in the middle of writing the sealed one: the plain one still counts.
        fs::write(path.with_extension("tmp"), b"NLK1").unwrap();
        assert_eq!(load_or_create(dir.path(), &PlainKeyProtector).unwrap().public(), identity);

        seal_device_key(dir.path(), &TestProtector).unwrap();
        assert_eq!(stored_key_method(dir.path()).unwrap(), Some(TestProtector.id()));
        assert_eq!(load_or_create(dir.path(), &TestProtector).unwrap().public(), identity);
        assert!(!path.with_extension("tmp").exists());
        // Sealed already: never sealed twice.
        assert!(seal_device_key(dir.path(), &TestProtector).is_err());

        // And out again: byte for byte what it was, or untouched.
        let sealed = fs::read(&path).unwrap();
        assert!(unseal_device_key(dir.path(), &RefusingProtector).is_err());
        assert_eq!(fs::read(&path).unwrap(), sealed);
        unseal_device_key(dir.path(), &TestProtector).unwrap();
        assert_eq!(fs::read(&path).unwrap(), plain);
    }

    #[test]
    fn install_ids_are_stable_salted_and_well_formed() {
        let a = install_id_from("9774d56d682e549c").unwrap();
        assert_eq!(a, install_id_from(" 9774d56d682e549c ").unwrap(), "stable for the same device");
        assert_ne!(a, install_id_from("9774d56d682e549d").unwrap(), "differs per device");
        assert!(nectarlink_protocol::messages::is_valid_install_id(&a));
        assert!(!a.contains("9774d56d682e549c"), "the raw ID never appears");
        assert_eq!(install_id_from("  "), None);
        // Not the value 0.1.6 sent to every peer for the same ID.
        let mut v1 = blake3::Hasher::new_derive_key("nectarlink 2026 install id v1");
        v1.update(b"9774d56d682e549c");
        assert!(!v1.finalize().to_hex().starts_with(&a));
    }

    fn peer(byte: u8) -> nectarlink_protocol::DeviceId {
        nectarlink_protocol::DeviceId([byte; 32])
    }

    #[test]
    fn each_peer_sees_its_own_install_id_the_same_every_time() {
        let secret = install_id_from("9774d56d682e549c").unwrap();
        let key = InstallKey::from_secret(&secret).unwrap();
        let (pc, other_pc) = (peer(1), peer(2));
        let for_pc = key.id_for(&pc);
        assert!(nectarlink_protocol::messages::is_valid_install_id(&for_pc));
        // The same PC sees the same value, also after a reinstall here (same secret).
        assert_eq!(for_pc, InstallKey::from_secret(&secret).unwrap().id_for(&pc));
        // Another PC sees another one, and neither is the secret.
        assert_ne!(for_pc, key.id_for(&other_pc));
        assert_ne!(for_pc, secret);
        assert_ne!(key.id_for(&other_pc), secret);
        // Another device paired with the same PC: another value.
        let elsewhere = InstallKey::from_secret(&install_id_from("9774d56d682e549d").unwrap()).unwrap();
        assert_ne!(for_pc, elsewhere.id_for(&pc));
        assert!(InstallKey::from_secret(" ").is_none());
    }

    #[test]
    fn accounts_on_one_computer_differ_and_stay_the_same_for_each_peer() {
        let key = InstallKey::from_secret(&install_id_from("machine").unwrap()).unwrap();
        let account = |name: &str| Account::new(name).unwrap();
        let first = key.account_for(&peer(1), &account("1001"));
        assert!(nectarlink_protocol::messages::is_valid_install_id(&first));
        assert_eq!(first, key.account_for(&peer(1), &account("1001")), "the same after a reinstall");
        assert_ne!(first, key.account_for(&peer(1), &account("1002")), "another account");
        assert_ne!(first, key.account_for(&peer(2), &account("1001")), "another peer");
        assert_ne!(first, key.id_for(&peer(1)));
        // The same account number on another computer tells nothing.
        let elsewhere = InstallKey::from_secret(&install_id_from("other").unwrap()).unwrap();
        assert_ne!(first, elsewhere.account_for(&peer(1), &account("1001")));
        assert!(Account::new("  ").is_none());
        assert!(!format!("{:?}", account("1001")).contains("1001"));
    }

    #[test]
    fn two_computers_with_a_copy_of_one_system_differ_for_each_peer() {
        let key = InstallKey::from_secret(&install_id_from("machine").unwrap()).unwrap();
        let computer = |name: &str| Computer::new(name).unwrap();
        let first = key.computer_for(&peer(1), &computer("aa"));
        assert!(nectarlink_protocol::messages::is_valid_install_id(&first));
        assert_eq!(first, key.computer_for(&peer(1), &computer("aa")), "the same after a reinstall");
        assert_ne!(first, key.computer_for(&peer(1), &computer("bb")), "the other computer");
        assert_ne!(first, key.computer_for(&peer(2), &computer("aa")), "another peer");
        // Never the same as an account of that name.
        assert_ne!(first, key.account_for(&peer(1), &Account::new("aa").unwrap()));
        assert!(Computer::new(" ").is_none());
        assert!(!format!("{:?}", computer("aa")).contains("aa"));
    }

    #[test]
    fn the_secret_is_taken_out_of_what_is_sent_and_never_shown() {
        let secret = install_id_from("9774d56d682e549c").unwrap();
        let device = nectarlink_protocol::messages::DeviceInfo {
            name: "Pixel".into(),
            kind: nectarlink_protocol::messages::DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: Some(secret.clone()),
            app: None,
        };
        let (sent, key) = split_install_secret(device.clone());
        assert_eq!(sent.install_id, None);
        assert_eq!(sent.name, device.name);
        let key = key.unwrap();
        assert!(!format!("{key:?}").contains(&secret));
        assert_eq!(key.id_for(&peer(1)), InstallKey::from_secret(&secret).unwrap().id_for(&peer(1)));
        // A platform without one: no key, nothing sent.
        let (sent, key) =
            split_install_secret(nectarlink_protocol::messages::DeviceInfo { install_id: None, ..device });
        assert_eq!(sent.install_id, None);
        assert!(key.is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_uses_the_keychain_protector() {
        // Constructing it must not touch the Keychain; only sealing does.
        assert_eq!(default_protector().id(), 2);
    }

    /// The real macOS path: a fresh install writes a Keychain-sealed key, the
    /// Keychain item exists, and the file alone doesn't contain the key.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs an unlocked login Keychain"]
    fn macos_key_file_is_sealed_with_the_keychain() {
        let dir = tempfile::tempdir().unwrap();
        let protector = default_protector();
        let key = load_or_create(dir.path(), protector.as_ref()).unwrap();
        let file = fs::read(dir.path().join(FILE_NAME)).unwrap();

        assert_eq!(&file[..MAGIC.len()], MAGIC);
        assert_eq!(file[MAGIC.len()], 2, "sealed with the Keychain protector");
        assert!(!file.windows(32).any(|w| w == key.to_bytes()), "the plain key must not be on disk");
        assert_eq!(
            load_or_create(dir.path(), protector.as_ref()).unwrap().public(),
            key.public(),
            "the Keychain key opens it again"
        );
    }

    /// Upgrading an install that stored the key unsealed (method 0).
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs an unlocked login Keychain"]
    fn macos_upgrades_a_plain_key_to_the_keychain() {
        let dir = tempfile::tempdir().unwrap();
        let key = SecretKey::generate();
        let identity = key.public();
        write_atomically(&dir.path().join(FILE_NAME), &encode(&key, &PlainKeyProtector).unwrap()).unwrap();
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap()[MAGIC.len()], 0, "starts unsealed");

        let protector = default_protector();
        let upgraded = load_or_create(dir.path(), protector.as_ref()).unwrap();
        assert_eq!(upgraded.public(), identity, "same DeviceId, so no re-pairing");

        let file = fs::read(dir.path().join(FILE_NAME)).unwrap();
        assert_eq!(file[MAGIC.len()], 2, "re-sealed in place");
        assert!(!file.windows(32).any(|w| w == identity.as_bytes()), "plain key is gone");
        assert_eq!(load_or_create(dir.path(), protector.as_ref()).unwrap().public(), identity);
    }

    #[cfg(unix)]
    #[test]
    fn key_file_has_0600_permissions_on_unix() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        load_or_create(dir.path(), &TestProtector).unwrap();
        let meta = fs::metadata(dir.path().join(FILE_NAME)).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    }
}
