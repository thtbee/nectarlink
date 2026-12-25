// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The machine key's public half, as registering published it.
pub(super) fn machine_public_key() -> Option<Vec<u8>> {
    let hex = reg_string(&format!(r"{CLASSES}\{CLSID_TEXT}"), Some(PUBLIC_KEY_VALUE))?;
    from_hex(&hex).filter(|key| !key.is_empty())
}

pub(super) fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn from_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect()
}

pub(super) trait KeyStore {
    type Key;

    fn open(&mut self) -> Option<Self::Key>;
    fn create(&mut self) -> Result<Self::Key, String>;
    fn read_dacl(&mut self, key: &Self::Key) -> Option<Vec<u8>>;
    fn apply_target_dacl(&mut self, key: &Self::Key) -> Result<(), String>;
    fn restore_dacl(&mut self, key: &Self::Key, dacl: &[u8]);
    fn finalize(&mut self, key: &Self::Key) -> Result<(), String>;
    fn export_public(&mut self, key: &Self::Key) -> Result<Vec<u8>, String>;
    fn delete(&mut self, key: Self::Key);
    fn free(&mut self, key: Self::Key);
}

/// Creates or opens the machine key, ensures its access list restricts access
/// to SYSTEM and administrators, and exports its public half.
///
/// For a new key, the access list is applied before finalizing so the key is
/// never persisted with a wider access list, and the key is deleted if export
/// fails afterwards. For an existing key, the previous access list is saved and
/// restored if export fails after updating it.
pub(super) fn provision_machine_key<S: KeyStore>(store: &mut S) -> Result<Vec<u8>, String> {
    if let Some(key) = store.open() {
        let previous = store.read_dacl(&key);
        if let Err(err) = store.apply_target_dacl(&key) {
            store.free(key);
            return Err(err);
        }
        return match store.export_public(&key) {
            Ok(public) => {
                store.free(key);
                Ok(public)
            }
            Err(err) => {
                if let Some(prev) = previous {
                    store.restore_dacl(&key, &prev);
                }
                store.free(key);
                Err(err)
            }
        };
    }

    let key = store.create()?;
    if let Err(err) = store.apply_target_dacl(&key) {
        store.free(key);
        return Err(err);
    }
    if let Err(err) = store.finalize(&key) {
        store.free(key);
        return Err(err);
    }
    match store.export_public(&key) {
        Ok(public) => {
            store.free(key);
            Ok(public)
        }
        Err(err) => {
            store.delete(key);
            Err(err)
        }
    }
}

/// Opens the machine key, or makes it: RSA, not exportable, usable only by SYSTEM
/// and administrators. Returns its public half. Run elevated.
pub(super) fn machine_key_public() -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_RSA_ALGORITHM, BCRYPT_RSAPUBLIC_BLOB, MS_KEY_STORAGE_PROVIDER, NCRYPT_FLAGS, NCRYPT_HANDLE,
        NCRYPT_KEY_HANDLE, NCRYPT_LENGTH_PROPERTY, NCRYPT_MACHINE_KEY_FLAG, NCRYPT_PROV_HANDLE,
        NCRYPT_SILENT_FLAG, NCryptCreatePersistedKey, NCryptDeleteKey, NCryptExportKey, NCryptFinalizeKey,
        NCryptFreeObject, NCryptOpenKey, NCryptOpenStorageProvider, NCryptSetProperty,
    };

    struct CngKeyStore {
        provider: NCRYPT_PROV_HANDLE,
        name: HSTRING,
        flags: NCRYPT_FLAGS,
    }

    impl Drop for CngKeyStore {
        fn drop(&mut self) {
            // SAFETY: `provider` was opened in `machine_key_public` and is freed once here.
            let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(self.provider.0)) };
        }
    }

    impl KeyStore for CngKeyStore {
        type Key = NCRYPT_KEY_HANDLE;

        fn open(&mut self) -> Option<Self::Key> {
            let mut key = NCRYPT_KEY_HANDLE::default();
            // SAFETY: valid out pointer; freed by caller via `free` or `delete`.
            unsafe { NCryptOpenKey(self.provider, &mut key, &self.name, Default::default(), self.flags) }
                .ok()
                .map(|()| key)
        }

        fn create(&mut self) -> Result<Self::Key, String> {
            let mut key = NCRYPT_KEY_HANDLE::default();
            // SAFETY: valid out pointer; freed below on error or by caller on success.
            unsafe {
                NCryptCreatePersistedKey(
                    self.provider,
                    &mut key,
                    BCRYPT_RSA_ALGORITHM,
                    &self.name,
                    Default::default(),
                    self.flags,
                )
            }
            .map_err(|e| e.message())?;
            // SAFETY: `key` is open and the byte slice outlives the call.
            if let Err(e) = unsafe {
                NCryptSetProperty(
                    NCRYPT_HANDLE(key.0),
                    NCRYPT_LENGTH_PROPERTY,
                    &system_seal::KEY_BITS.to_le_bytes(),
                    NCRYPT_FLAGS(0),
                )
            } {
                // SAFETY: `key` was created above and not finalized.
                let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(key.0)) };
                return Err(e.message());
            }
            Ok(key)
        }

        fn read_dacl(&mut self, key: &Self::Key) -> Option<Vec<u8>> {
            read_key_dacl(*key)
        }

        fn apply_target_dacl(&mut self, key: &Self::Key) -> Result<(), String> {
            only_system_and_admins(*key)
        }

        fn restore_dacl(&mut self, key: &Self::Key, dacl: &[u8]) {
            let _ = set_key_dacl(*key, dacl);
        }

        fn finalize(&mut self, key: &Self::Key) -> Result<(), String> {
            // SAFETY: `key` is an open unfinalized persisted key.
            unsafe { NCryptFinalizeKey(*key, NCRYPT_SILENT_FLAG) }.map_err(|e| e.message())
        }

        fn export_public(&mut self, key: &Self::Key) -> Result<Vec<u8>, String> {
            let mut len = 0u32;
            // SAFETY: size query against a valid finalized key handle.
            unsafe {
                NCryptExportKey(*key, None, BCRYPT_RSAPUBLIC_BLOB, None, None, &mut len, NCRYPT_FLAGS(0))
            }
            .map_err(|e| e.message())?;
            let mut public = vec![0u8; len as usize];
            // SAFETY: `public` has `len` bytes for the exported public key blob.
            unsafe {
                NCryptExportKey(
                    *key,
                    None,
                    BCRYPT_RSAPUBLIC_BLOB,
                    None,
                    Some(public.as_mut_slice()),
                    &mut len,
                    NCRYPT_FLAGS(0),
                )
            }
            .map_err(|e| e.message())?;
            public.truncate(len as usize);
            Ok(public)
        }

        fn delete(&mut self, key: Self::Key) {
            // SAFETY: `key` is an open handle; `NCryptDeleteKey` frees it on success.
            if unsafe { NCryptDeleteKey(key, NCRYPT_SILENT_FLAG.0) }.is_err() {
                // SAFETY: `NCryptDeleteKey` leaves the handle open if deletion fails.
                let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(key.0)) };
            }
        }

        fn free(&mut self, key: Self::Key) {
            // SAFETY: `key` is an open handle freed once here.
            let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(key.0)) };
        }
    }

    let mut provider = NCRYPT_PROV_HANDLE::default();
    // SAFETY: valid out pointer; owned and freed by `CngKeyStore`.
    unsafe { NCryptOpenStorageProvider(&mut provider, MS_KEY_STORAGE_PROVIDER, 0) }
        .map_err(|e| e.message())?;
    let mut store = CngKeyStore {
        provider,
        name: HSTRING::from(system_seal::KEY_NAME),
        flags: NCRYPT_MACHINE_KEY_FLAG | NCRYPT_SILENT_FLAG,
    };
    provision_machine_key(&mut store).map_err(|_| "couldn't make the unlock key".into())
}

/// Reads the current DACL security descriptor bytes of `key`, if available.
fn read_key_dacl(key: windows::Win32::Security::Cryptography::NCRYPT_KEY_HANDLE) -> Option<Vec<u8>> {
    use windows::Win32::Security::{
        Cryptography::{
            NCRYPT_HANDLE, NCRYPT_SECURITY_DESCR_PROPERTY, NCRYPT_SILENT_FLAG, NCryptGetProperty,
        },
        DACL_SECURITY_INFORMATION, OBJECT_SECURITY_INFORMATION,
    };
    let flags = OBJECT_SECURITY_INFORMATION(DACL_SECURITY_INFORMATION.0 | NCRYPT_SILENT_FLAG.0);
    let mut len = 0u32;
    // SAFETY: size query against a valid key handle.
    unsafe { NCryptGetProperty(NCRYPT_HANDLE(key.0), NCRYPT_SECURITY_DESCR_PROPERTY, None, &mut len, flags) }
        .ok()?;
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    // SAFETY: `buf` has `len` bytes for the self-relative security descriptor.
    unsafe {
        NCryptGetProperty(
            NCRYPT_HANDLE(key.0),
            NCRYPT_SECURITY_DESCR_PROPERTY,
            Some(buf.as_mut_slice()),
            &mut len,
            flags,
        )
    }
    .ok()?;
    buf.truncate(len as usize);
    Some(buf)
}

/// Applies raw self-relative DACL security descriptor `bytes` to `key`.
fn set_key_dacl(
    key: windows::Win32::Security::Cryptography::NCRYPT_KEY_HANDLE,
    bytes: &[u8],
) -> Result<(), String> {
    use windows::Win32::Security::{
        Cryptography::{
            NCRYPT_FLAGS, NCRYPT_HANDLE, NCRYPT_SECURITY_DESCR_PROPERTY, NCRYPT_SILENT_FLAG,
            NCryptSetProperty,
        },
        DACL_SECURITY_INFORMATION,
    };
    // SAFETY: `bytes` outlives the call.
    unsafe {
        NCryptSetProperty(
            NCRYPT_HANDLE(key.0),
            NCRYPT_SECURITY_DESCR_PROPERTY,
            bytes,
            NCRYPT_FLAGS(DACL_SECURITY_INFORMATION.0) | NCRYPT_SILENT_FLAG,
        )
    }
    .map_err(|e| e.message())
}

/// Lets only SYSTEM and administrators use `key`.
fn only_system_and_admins(
    key: windows::Win32::Security::Cryptography::NCRYPT_KEY_HANDLE,
) -> Result<(), String> {
    let sddl = HSTRING::from("D:P(A;;GA;;;SY)(A;;GA;;;BA)");
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut size = 0u32;
    // SAFETY: `descriptor` is freed with LocalFree below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &sddl,
            SDDL_REVISION_1,
            &mut descriptor,
            Some(&mut size),
        )
    }
    .map_err(|e| e.message())?;
    // SAFETY: `descriptor` is `size` bytes, self-relative, alive until LocalFree.
    let bytes = unsafe { std::slice::from_raw_parts(descriptor.0.cast::<u8>(), size as usize) };
    let set = set_key_dacl(key, bytes);
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    set
}

/// Deletes the machine key, if there is one. Run elevated.
pub(super) fn delete_machine_key() {
    use windows::Win32::Security::Cryptography::{
        MS_KEY_STORAGE_PROVIDER, NCRYPT_HANDLE, NCRYPT_KEY_HANDLE, NCRYPT_MACHINE_KEY_FLAG,
        NCRYPT_PROV_HANDLE, NCRYPT_SILENT_FLAG, NCryptDeleteKey, NCryptFreeObject, NCryptOpenKey,
        NCryptOpenStorageProvider,
    };
    let mut provider = NCRYPT_PROV_HANDLE::default();
    // SAFETY: valid out pointer; freed below.
    if unsafe { NCryptOpenStorageProvider(&mut provider, MS_KEY_STORAGE_PROVIDER, 0) }.is_err() {
        return;
    }
    let mut key = NCRYPT_KEY_HANDLE::default();
    let flags = NCRYPT_MACHINE_KEY_FLAG | NCRYPT_SILENT_FLAG;
    let name = HSTRING::from(system_seal::KEY_NAME);
    // SAFETY: valid out pointer; deleting the key frees it.
    if unsafe { NCryptOpenKey(provider, &mut key, &name, Default::default(), flags) }.is_ok() {
        // SAFETY: `key` is open; deleting frees it.
        let _ = unsafe { NCryptDeleteKey(key, NCRYPT_SILENT_FLAG.0) };
    }
    // SAFETY: opened above.
    let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(provider.0)) };
}
