// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The credential provider LogonUI loads (ADR 0009): a tile, "Unlock with
//! phone", for the account signed in to the locked session, and only while its
//! NectarLink is running (so never at the first sign-in after a restart). Its
//! button asks the user's NectarLink over the unlock pipe; with the password
//! the phone's owner released, it hands Windows a Kerberos unlock credential.
//! Every entry point catches panics: nothing may unwind into LogonUI.

#![allow(unsafe_code, non_snake_case)]

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex, Once,
        atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER, E_UNEXPECTED, HMODULE, NTSTATUS},
        Globalization::GetUserDefaultUILanguage,
        Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP},
        Storage::EnhancedStorage::PKEY_Identity_QualifiedUserName,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemAlloc, CoTaskMemFree, CoUninitialize},
            LibraryLoader::{
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleExW,
            },
        },
        UI::Shell::{
            CPFG_CREDENTIAL_PROVIDER_LABEL, CPFG_CREDENTIAL_PROVIDER_LOGO, CPFIS_NONE, CPFS_DISPLAY_IN_BOTH,
            CPFS_DISPLAY_IN_SELECTED_TILE, CPFT_LARGE_TEXT, CPFT_SMALL_TEXT, CPFT_SUBMIT_BUTTON,
            CPFT_TILE_IMAGE, CPGSR_NO_CREDENTIAL_NOT_FINISHED, CPGSR_RETURN_CREDENTIAL_FINISHED, CPSI_ERROR,
            CPSI_NONE, CPUS_LOGON, CPUS_UNLOCK_WORKSTATION, CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION,
            CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR, CREDENTIAL_PROVIDER_FIELD_INTERACTIVE_STATE,
            CREDENTIAL_PROVIDER_FIELD_STATE, CREDENTIAL_PROVIDER_GET_SERIALIZATION_RESPONSE,
            CREDENTIAL_PROVIDER_NO_DEFAULT, CREDENTIAL_PROVIDER_STATUS_ICON,
            CREDENTIAL_PROVIDER_USAGE_SCENARIO, ICredentialProvider, ICredentialProvider_Impl,
            ICredentialProviderCredential, ICredentialProviderCredential_Impl,
            ICredentialProviderCredential2, ICredentialProviderCredential2_Impl,
            ICredentialProviderCredentialEvents, ICredentialProviderEvents, ICredentialProviderSetUserArray,
            ICredentialProviderSetUserArray_Impl, ICredentialProviderUserArray, SHStrDupW,
        },
    },
    core::{AgileReference, BOOL, ComObject, GUID, HSTRING, PCWSTR, PWSTR, Ref, implement},
};

use crate::{
    CLSID_NECTARLINK_UNLOCK, kerb, pipe, session,
    text::{self, Text},
    trace::note,
    wire::{self, Status},
};

/// Live COM objects and server locks, for `DllCanUnloadNow`.
pub static ACTIVE_OBJECTS: AtomicU32 = AtomicU32::new(0);

/// Counts one live object while it exists.
pub struct ObjectGuard;

impl ObjectGuard {
    pub fn new() -> ObjectGuard {
        ACTIVE_OBJECTS.fetch_add(1, Ordering::Relaxed);
        ObjectGuard
    }
}

impl Default for ObjectGuard {
    fn default() -> ObjectGuard {
        ObjectGuard::new()
    }
}

impl Drop for ObjectGuard {
    fn drop(&mut self) {
        one_less();
    }
}

/// Counts one object or lock less, never below none: a lock LogonUI lets go of
/// twice would otherwise keep the DLL loaded for good.
pub fn one_less() {
    let _ = ACTIVE_OBJECTS.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
}

const FIELD_TITLE: u32 = 0;
const FIELD_STATUS: u32 = 1;
const FIELD_SUBMIT: u32 = 2;
/// The tile's picture, which Windows 10 and later also show as the icon
/// under "Sign-in options".
const FIELD_TILE: u32 = 3;
const FIELD_COUNT: u32 = 4;

/// The tile's picture: NectarLink's icon, 128 px square, as top-down BGRA rows.
const TILE: &[u8; 128 * 128 * 4] = include_bytes!("tile.bgra");

/// A new bitmap of [`TILE`]; LogonUI deletes it.
fn tile_bitmap() -> windows::core::Result<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 128,
            biHeight: -128,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: `info` describes a 128x128 32-bit DIB; Windows allocates `bits` for it.
    let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }?;
    if bits.is_null() {
        return Err(E_UNEXPECTED.into());
    }
    // SAFETY: `bits` holds exactly TILE.len() bytes for this bitmap.
    unsafe { std::ptr::copy_nonoverlapping(TILE.as_ptr(), bits.cast::<u8>(), TILE.len()) };
    Ok(bitmap)
}

/// Runs `f`, turning a panic into `E_UNEXPECTED` instead of unwinding into LogonUI.
pub fn guarded<T>(f: impl FnOnce() -> windows::core::Result<T>) -> windows::core::Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
}

fn say(t: Text) -> &'static str {
    // SAFETY: no arguments; returns the user's UI language ID.
    let lang = unsafe { GetUserDefaultUILanguage() };
    text::get(t, lang)
}

fn dup(s: &str) -> windows::core::Result<PWSTR> {
    // SAFETY: SHStrDupW copies the string into memory LogonUI frees.
    unsafe { SHStrDupW(&HSTRING::from(s)) }
}

/// Reads a string LogonUI allocated and frees it.
fn take(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: `p` is a NUL-terminated string LogonUI gave us to own.
    let s = unsafe { p.to_string() }.ok();
    // SAFETY: allocated with CoTaskMemAlloc by the caller's convention.
    unsafe { CoTaskMemFree(Some(p.0.cast())) };
    s
}

// ---- The provider ----

/// The thread that watches for a phone asking to unlock, between `Advise` and
/// `UnAdvise`. Dropped, it stops.
struct PhoneWatch(Arc<Watch>);

struct Watch {
    on: Mutex<bool>,
    stopped: Condvar,
    /// Held while the thread calls LogonUI back.
    calling: Mutex<()>,
}

impl Watch {
    fn new() -> Watch {
        Watch { on: Mutex::new(true), stopped: Condvar::new(), calling: Mutex::new(()) }
    }

    fn is_on(&self) -> bool {
        *self.on.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits for `time`, or until it's stopped.
    fn rest(&self, time: Duration) {
        let on = self.on.lock().unwrap_or_else(|e| e.into_inner());
        drop(self.stopped.wait_timeout_while(on, time, |on| *on));
    }

    /// Calls LogonUI with `call`, unless it's stopped by now.
    fn call(&self, call: impl FnOnce() -> bool) -> bool {
        let _calling = self.calling.lock().unwrap_or_else(|e| e.into_inner());
        self.is_on() && call()
    }

    /// Nothing calls LogonUI any more once this returns, but for a call that
    /// doesn't end: LogonUI's own thread is here, and the call may need it, so
    /// waiting for it without end could lock the lock screen up.
    fn stop(&self) {
        *self.on.lock().unwrap_or_else(|e| e.into_inner()) = false;
        self.stopped.notify_all();
        let until = Instant::now() + LAST_CALL;
        while self.calling.try_lock().is_err() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// How long `UnAdvise` waits for a call to LogonUI that's under way.
const LAST_CALL: Duration = Duration::from_millis(250);
/// How often a phone's request is looked for.
const LOOK_EVERY: Duration = Duration::from_millis(350);

impl Drop for PhoneWatch {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// Keeps this DLL loaded as long as LogonUI runs, which is until the PC is
/// unlocked: the watching thread is still in its code for a moment after it
/// counted itself out.
fn stay_loaded() {
    static PINNED: Once = Once::new();
    PINNED.call_once(|| {
        let mut module = HMODULE::default();
        // SAFETY: an address in this module, and a valid out pointer.
        let _ = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                PCWSTR(stay_loaded as *const () as *const u16),
                &mut module,
            )
        };
    });
}

#[implement(ICredentialProvider, ICredentialProviderSetUserArray)]
pub struct Provider {
    credentials: Mutex<Vec<ComObject<Credential>>>,
    /// The scenario LogonUI set (`0` before it did, or for one it isn't for).
    scenario: Arc<AtomicI32>,
    auto_unlock: Arc<AtomicBool>,
    phone_watch: Mutex<Option<PhoneWatch>>,
    _guard: ObjectGuard,
}

impl std::fmt::Debug for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Provider")
    }
}

impl Provider {
    pub fn new() -> Provider {
        Provider {
            credentials: Mutex::default(),
            scenario: Arc::new(AtomicI32::new(0)),
            auto_unlock: Arc::new(AtomicBool::new(false)),
            phone_watch: Mutex::new(None),
            _guard: ObjectGuard::new(),
        }
    }
}

impl Default for Provider {
    fn default() -> Provider {
        Provider::new()
    }
}

impl ICredentialProvider_Impl for Provider_Impl {
    fn SetUsageScenario(
        &self,
        cpus: CREDENTIAL_PROVIDER_USAGE_SCENARIO,
        _dwflags: u32,
    ) -> windows::core::Result<()> {
        guarded(|| {
            // The lock screen: Windows 10 and later mostly ask for a logon there
            // (sign-in and unlock were merged), some setups for an unlock. Never
            // other password prompts (CredUI, changing a password). The tile is
            // then only for the account signed in to this session.
            note!("usage scenario {}", cpus.0);
            if cpus == CPUS_LOGON || cpus == CPUS_UNLOCK_WORKSTATION {
                self.scenario.store(cpus.0, Ordering::SeqCst);
                Ok(())
            } else {
                self.scenario.store(0, Ordering::SeqCst);
                Err(E_NOTIMPL.into())
            }
        })
    }

    fn SetSerialization(
        &self,
        _pcpcs: *const CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Advise(&self, pcpe: Ref<'_, ICredentialProviderEvents>, context: usize) -> windows::core::Result<()> {
        guarded(|| {
            let mut watch = self.phone_watch.lock().map_err(|_| E_UNEXPECTED)?;
            *watch = None;
            let Ok(events) = AgileReference::new(pcpe.ok()?) else {
                note!("phone unlock: could not share the sign-in callback");
                return Ok(());
            };
            stay_loaded();
            let phone_watch = Arc::new(Watch::new());
            let thread_watch = phone_watch.clone();
            let auto = self.auto_unlock.clone();
            let guard = ObjectGuard::new();
            if std::thread::Builder::new()
                .name("nectarlink-phone-unlock".into())
                .spawn(move || {
                    let _guard = guard;
                    // SAFETY: this dedicated thread balances COM init and uninit.
                    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                        return;
                    }
                    if let Ok(events) = events.resolve() {
                        let mut announced = false;
                        let mut account = None;
                        while thread_watch.is_on() {
                            // Who's signed in doesn't change while it's locked.
                            if account.is_none() {
                                account = pipe::account().ok();
                            }
                            let ready = account.as_ref().map(pipe::phone_request_waiting);
                            if let Some(Ok(ready)) = ready {
                                if ready && !announced {
                                    announced = thread_watch.call(|| {
                                        auto.store(true, Ordering::Release);
                                        // SAFETY: agile reference resolved in our initialized apartment.
                                        unsafe { events.CredentialsChanged(context) }.is_ok()
                                    });
                                    if !announced {
                                        auto.store(false, Ordering::Release);
                                    }
                                } else if !ready {
                                    announced = false;
                                    auto.store(false, Ordering::Release);
                                }
                            }
                            thread_watch.rest(LOOK_EVERY);
                        }
                    }
                    drop(events);
                    // SAFETY: COM was initialized on this thread above.
                    unsafe { CoUninitialize() };
                })
                .is_ok()
            {
                *watch = Some(PhoneWatch(phone_watch));
            }
            Ok(())
        })
    }

    fn UnAdvise(&self) -> windows::core::Result<()> {
        guarded(|| {
            *self.phone_watch.lock().map_err(|_| E_UNEXPECTED)? = None;
            self.auto_unlock.store(false, Ordering::Release);
            Ok(())
        })
    }

    fn GetFieldDescriptorCount(&self) -> windows::core::Result<u32> {
        Ok(FIELD_COUNT)
    }

    fn GetFieldDescriptorAt(
        &self,
        index: u32,
    ) -> windows::core::Result<*mut CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR> {
        guarded(|| {
            let (kind, label, guid) = match index {
                FIELD_TITLE => (CPFT_LARGE_TEXT, say(Text::Title), CPFG_CREDENTIAL_PROVIDER_LABEL),
                FIELD_STATUS => (CPFT_SMALL_TEXT, say(Text::Hint), GUID::zeroed()),
                FIELD_SUBMIT => (CPFT_SUBMIT_BUTTON, say(Text::Unlock), GUID::zeroed()),
                FIELD_TILE => (CPFT_TILE_IMAGE, say(Text::Title), CPFG_CREDENTIAL_PROVIDER_LOGO),
                _ => return Err(E_INVALIDARG.into()),
            };
            let label = dup(label)?;
            // SAFETY: LogonUI frees the descriptor (and its label) with CoTaskMemFree.
            let descriptor = unsafe { CoTaskMemAlloc(size_of::<CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR>()) }
                .cast::<CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR>();
            if descriptor.is_null() {
                // SAFETY: `label` came from SHStrDupW.
                unsafe { CoTaskMemFree(Some(label.0.cast())) };
                return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into());
            }
            // SAFETY: `descriptor` is freshly allocated and big enough.
            unsafe {
                descriptor.write(CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR {
                    dwFieldID: index,
                    cpft: kind,
                    pszLabel: label,
                    guidFieldType: guid,
                });
            }
            Ok(descriptor)
        })
    }

    fn GetCredentialCount(
        &self,
        pdwcount: *mut u32,
        pdwdefault: *mut u32,
        pbautologonwithdefault: *mut BOOL,
    ) -> windows::core::Result<()> {
        guarded(|| {
            if pdwcount.is_null() || pdwdefault.is_null() || pbautologonwithdefault.is_null() {
                return Err(E_POINTER.into());
            }
            // Nothing to offer unless NectarLink is running in this session.
            let scenario = self.scenario.load(Ordering::SeqCst);
            let served = scenario != 0 && pipe::server_present();
            let tiles = self.credentials.lock().map_err(|_| E_UNEXPECTED)?.len() as u32;
            let count = if served { tiles } else { 0 };
            note!(
                "credential count: scenario {scenario}, NectarLink running {served}, tiles {tiles}, offering {count}"
            );
            // SAFETY: checked non-null above; LogonUI owns them.
            unsafe {
                *pdwcount = count;
                let tapped = count == 1 && self.auto_unlock.load(Ordering::Acquire);
                *pdwdefault = if tapped { 0 } else { CREDENTIAL_PROVIDER_NO_DEFAULT };
                *pbautologonwithdefault = BOOL::from(tapped);
            }
            Ok(())
        })
    }

    fn GetCredentialAt(&self, index: u32) -> windows::core::Result<ICredentialProviderCredential> {
        guarded(|| {
            self.credentials
                .lock()
                .map_err(|_| E_UNEXPECTED)?
                .get(index as usize)
                .map(|c| c.to_interface())
                .ok_or(E_INVALIDARG.into())
        })
    }
}

impl ICredentialProviderSetUserArray_Impl for Provider_Impl {
    fn SetUserArray(&self, users: Ref<'_, ICredentialProviderUserArray>) -> windows::core::Result<()> {
        guarded(|| {
            let users = users.ok()?;
            let mut credentials = Vec::new();
            // Only the account already signed in to this session: nobody at the
            // first sign-in after a restart, so no tile then.
            let Some(signed_in) = session::signed_in_sid() else {
                note!("user array: nobody is signed in to this session");
                *self.credentials.lock().map_err(|_| E_UNEXPECTED)? = credentials;
                return Ok(());
            };
            // SAFETY: a valid user array from LogonUI; each string is ours to free.
            unsafe {
                let count = users.GetCount()?;
                note!("user array: {count} users");
                for i in 0..count {
                    let Ok(user) = users.GetAt(i) else { continue };
                    let Some(sid) = user.GetSid().ok().and_then(take) else { continue };
                    let Some(qualified) =
                        user.GetStringValue(&PKEY_Identity_QualifiedUserName).ok().and_then(take)
                    else {
                        note!("user array: user {i} has no SID or name");
                        continue;
                    };
                    if !wire::user_ok(&sid) || sid != signed_in {
                        note!("user array: user {i} isn't the one signed in");
                        continue;
                    }
                    credentials.push(ComObject::new(Credential::new(
                        sid,
                        qualified,
                        self.scenario.clone(),
                        self.auto_unlock.clone(),
                    )));
                }
            }
            *self.credentials.lock().map_err(|_| E_UNEXPECTED)? = credentials;
            Ok(())
        })
    }
}

// ---- One user's tile ----

#[implement(ICredentialProviderCredential2, ICredentialProviderCredential)]
pub struct Credential {
    sid: String,
    qualified: String,
    scenario: Arc<AtomicI32>,
    auto_unlock: Arc<AtomicBool>,
    status: Mutex<String>,
    /// LogonUI's callback, held between `Advise` and `UnAdvise` as the
    /// interface asks. It lives in LogonUI's apartment while `Credential` must
    /// be `Send + Sync`, so it is kept as an agile reference, the same way
    /// `Provider::Advise` shares its callback with the phone watch thread.
    _events: Mutex<Option<AgileReference<ICredentialProviderCredentialEvents>>>,
    _guard: ObjectGuard,
}

/// Never prints the user's account name.
impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credential")
    }
}

impl Credential {
    fn new(
        sid: String,
        qualified: String,
        scenario: Arc<AtomicI32>,
        auto_unlock: Arc<AtomicBool>,
    ) -> Credential {
        Credential {
            sid,
            qualified,
            scenario,
            auto_unlock,
            status: Mutex::new(say(Text::Hint).to_owned()),
            _events: Mutex::default(),
            _guard: ObjectGuard::new(),
        }
    }

    /// Asks the user's NectarLink and builds the serialization; `Err(text)`
    /// says why it didn't work.
    fn unlock(&self) -> Result<CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION, Text> {
        let from_phone = self.auto_unlock.swap(false, Ordering::AcqRel);
        let (status, mut password) = pipe::ask(&self.sid, from_phone).map_err(|e| {
            note!("unlock: no answer from NectarLink: {e}");
            ask_error_text(e)
        })?;
        let refusal = match status {
            Status::Ok => None,
            Status::Declined => Some(Text::Declined),
            Status::NotEnrolled => Some(Text::NotEnrolled),
            Status::PhoneAway => Some(Text::PhoneAway),
            Status::LockedOut => Some(Text::LockedOut),
            Status::Failed | Status::Ready => Some(Text::Failed),
            Status::PasswordFirst => Some(Text::PasswordFirst),
        };
        if let Some(text) = refusal {
            wire::wipe(&mut password);
            return Err(text);
        }
        // NectarLink hands over the password sealed to the machine key, which only
        // SYSTEM (this process) can open; it never has the password itself.
        let Some(key) = crate::system_seal::open_machine_key() else {
            wire::wipe(&mut password);
            return Err(Text::Failed);
        };
        let opened = crate::system_seal::open(key, &self.sid, &password);
        crate::system_seal::close_key(key);
        wire::wipe(&mut password);
        let Some(mut password) = opened else {
            // Sealed to a key this PC no longer has: unlocking was turned off and
            // on again, by another account too. It never opens again, so
            // NectarLink forgets it and says to set it up again.
            note!("unlock: the password is sealed to another key");
            if let Err(e) = pipe::tell_rejected(&self.sid) {
                note!("couldn't tell NectarLink the password can't be opened: {e}");
            }
            return Err(Text::Failed);
        };
        let mut wide = Vec::with_capacity(password.len() + 1);
        if let Ok(p) = std::str::from_utf8(&password) {
            wide.extend(p.encode_utf16());
        }
        wire::wipe(&mut password);
        if wide.is_empty() {
            return Err(Text::Failed);
        }
        let (domain, user) = wire::split_qualified(&self.qualified);
        let kind = if self.scenario.load(Ordering::SeqCst) == CPUS_UNLOCK_WORKSTATION.0 {
            kerb::Kind::Unlock
        } else {
            kerb::Kind::Logon
        };
        let packed = kerb::pack_unlock(kind, domain, user, &wide);
        wire::wipe_u16(&mut wide);
        let mut packed = packed.map_err(|_| Text::Failed)?;
        let package = kerb::negotiate_package().map_err(|_| {
            wire::wipe(&mut packed);
            Text::Failed
        })?;
        // SAFETY: LogonUI takes ownership and frees it with CoTaskMemFree.
        let buffer = unsafe { CoTaskMemAlloc(packed.len()) }.cast::<u8>();
        if buffer.is_null() {
            wire::wipe(&mut packed);
            return Err(Text::Failed);
        }
        // SAFETY: `buffer` has room for `packed`.
        unsafe { std::ptr::copy_nonoverlapping(packed.as_ptr(), buffer, packed.len()) };
        let size = packed.len() as u32;
        wire::wipe(&mut packed);
        Ok(CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION {
            ulAuthenticationPackage: package,
            clsidCredentialProvider: CLSID_NECTARLINK_UNLOCK,
            cbSerialization: size,
            rgbSerialization: buffer,
        })
    }
}

fn set_status(text: *mut PWSTR, icon: *mut CREDENTIAL_PROVIDER_STATUS_ICON, message: Option<&str>) {
    // SAFETY: optional out pointers from LogonUI, written only when non-null.
    unsafe {
        if !text.is_null() {
            *text = message.and_then(|m| dup(m).ok()).unwrap_or(PWSTR::null());
        }
        if !icon.is_null() {
            *icon = if message.is_some() { CPSI_ERROR } else { CPSI_NONE };
        }
    }
}

impl ICredentialProviderCredential_Impl for Credential_Impl {
    fn Advise(&self, pcpce: Ref<'_, ICredentialProviderCredentialEvents>) -> windows::core::Result<()> {
        guarded(|| {
            *self._events.lock().map_err(|_| E_UNEXPECTED)? =
                pcpce.ok().ok().and_then(|e| AgileReference::new(e).ok());
            Ok(())
        })
    }

    fn UnAdvise(&self) -> windows::core::Result<()> {
        guarded(|| {
            *self._events.lock().map_err(|_| E_UNEXPECTED)? = None;
            Ok(())
        })
    }

    fn SetSelected(&self) -> windows::core::Result<BOOL> {
        // Picking the tile never asks the phone by itself: the arrow does. Windows
        // remembers the last sign-in option, so otherwise any key at the lock
        // screen would make the phone ask its owner.
        Ok(BOOL::from(false))
    }

    fn SetDeselected(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn GetFieldState(
        &self,
        field: u32,
        pcpfs: *mut CREDENTIAL_PROVIDER_FIELD_STATE,
        pcpfis: *mut CREDENTIAL_PROVIDER_FIELD_INTERACTIVE_STATE,
    ) -> windows::core::Result<()> {
        if pcpfs.is_null() || pcpfis.is_null() {
            return Err(E_POINTER.into());
        }
        let state = match field {
            FIELD_TITLE | FIELD_TILE => CPFS_DISPLAY_IN_BOTH,
            FIELD_STATUS | FIELD_SUBMIT => CPFS_DISPLAY_IN_SELECTED_TILE,
            _ => return Err(E_INVALIDARG.into()),
        };
        // SAFETY: checked non-null above.
        unsafe {
            *pcpfs = state;
            *pcpfis = CPFIS_NONE;
        }
        Ok(())
    }

    fn GetStringValue(&self, field: u32) -> windows::core::Result<PWSTR> {
        guarded(|| match field {
            FIELD_TITLE => dup(say(Text::Title)),
            FIELD_STATUS => dup(&self.status.lock().map_err(|_| E_UNEXPECTED)?),
            _ => Err(E_INVALIDARG.into()),
        })
    }

    fn GetBitmapValue(&self, field: u32) -> windows::core::Result<HBITMAP> {
        guarded(|| if field == FIELD_TILE { tile_bitmap() } else { Err(E_INVALIDARG.into()) })
    }

    fn GetCheckboxValue(
        &self,
        _field: u32,
        _checked: *mut BOOL,
        _label: *mut PWSTR,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetSubmitButtonValue(&self, field: u32) -> windows::core::Result<u32> {
        if field == FIELD_SUBMIT { Ok(FIELD_STATUS) } else { Err(E_INVALIDARG.into()) }
    }

    fn GetComboBoxValueCount(
        &self,
        _field: u32,
        _items: *mut u32,
        _selected: *mut u32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetComboBoxValueAt(&self, _field: u32, _item: u32) -> windows::core::Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn SetStringValue(&self, _field: u32, _psz: &PCWSTR) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetCheckboxValue(&self, _field: u32, _checked: BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetComboBoxSelectedValue(&self, _field: u32, _selected: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn CommandLinkClicked(&self, _field: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetSerialization(
        &self,
        pcpgsr: *mut CREDENTIAL_PROVIDER_GET_SERIALIZATION_RESPONSE,
        pcpcs: *mut CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION,
        ppszoptionalstatustext: *mut PWSTR,
        pcpsioptionalstatusicon: *mut CREDENTIAL_PROVIDER_STATUS_ICON,
    ) -> windows::core::Result<()> {
        guarded(|| {
            if pcpgsr.is_null() || pcpcs.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: checked non-null; nothing is handed over until filled in.
            unsafe {
                *pcpgsr = CPGSR_NO_CREDENTIAL_NOT_FINISHED;
                *pcpcs = CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION::default();
            }
            match self.unlock() {
                Ok(serialization) => {
                    note!("unlock: the phone said yes, handing Windows the credential");
                    // SAFETY: checked non-null above.
                    unsafe {
                        *pcpcs = serialization;
                        *pcpgsr = CPGSR_RETURN_CREDENTIAL_FINISHED;
                    }
                    set_status(ppszoptionalstatustext, pcpsioptionalstatusicon, None);
                }
                Err(text) => {
                    note!("unlock: no credential ({text:?})");
                    set_status(ppszoptionalstatustext, pcpsioptionalstatusicon, Some(say(text)));
                }
            }
            Ok(())
        })
    }

    fn ReportResult(
        &self,
        ntsstatus: NTSTATUS,
        _ntssubstatus: NTSTATUS,
        ppszoptionalstatustext: *mut PWSTR,
        pcpsioptionalstatusicon: *mut CREDENTIAL_PROVIDER_STATUS_ICON,
    ) -> windows::core::Result<()> {
        guarded(|| {
            note!("result from Windows: {:#x}", ntsstatus.0);
            // The password from the phone is wrong: it was changed since setting up.
            // NectarLink drops it, so this tile doesn't keep trying it (and lock
            // the account under a lockout policy).
            if wrong_password(ntsstatus) {
                match pipe::tell_rejected(&self.sid) {
                    Ok(()) => note!("told NectarLink the password is out of date"),
                    Err(e) => note!("couldn't tell NectarLink the password is out of date: {e}"),
                }
            }
            let message = ntsstatus.is_err().then(|| say(Text::Rejected));
            set_status(ppszoptionalstatustext, pcpsioptionalstatusicon, message);
            Ok(())
        })
    }
}

impl ICredentialProviderCredential2_Impl for Credential_Impl {
    fn GetUserSid(&self) -> windows::core::Result<PWSTR> {
        guarded(|| dup(&self.sid))
    }
}

/// What the tile says when asking NectarLink didn't get an answer.
fn ask_error_text(e: pipe::AskError) -> Text {
    match e {
        pipe::AskError::NotRunning => Text::NotRunning,
        pipe::AskError::Busy => Text::Busy,
        pipe::AskError::Untrusted(pipe::Untrusted::Account) => Text::OtherAccount,
        pipe::AskError::Untrusted(pipe::Untrusted::Session | pipe::Untrusted::Program) => Text::OtherProgram,
        pipe::AskError::Timeout => Text::Declined,
        pipe::AskError::CantOpen(_) | pipe::AskError::Unchecked(_) | pipe::AskError::Broken => Text::Failed,
    }
}

/// Whether Windows refused the password itself: `STATUS_LOGON_FAILURE` or
/// `STATUS_WRONG_PASSWORD`, not a locked or disabled account.
fn wrong_password(status: NTSTATUS) -> bool {
    matches!(status.0 as u32, 0xC000_006D | 0xC000_006A)
}

/// The provider as LogonUI asks for it.
pub fn provider() -> ICredentialProvider {
    Provider::new().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW, HGDIOBJ};

    #[test]
    fn the_tile_has_its_picture() {
        let bitmap = tile_bitmap().unwrap();
        let mut info = BITMAP::default();
        // SAFETY: a live bitmap and a BITMAP-sized buffer; deleted below.
        unsafe {
            let read =
                GetObjectW(HGDIOBJ(bitmap.0), size_of::<BITMAP>() as i32, Some((&raw mut info).cast()));
            assert_eq!(read as usize, size_of::<BITMAP>());
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        assert_eq!((info.bmWidth, info.bmHeight, info.bmBitsPixel), (128, 128, 32));
        let provider = ComObject::new(Provider::new());
        assert_eq!(Provider_Impl::GetFieldDescriptorCount(&provider).unwrap(), FIELD_COUNT);
    }

    #[test]
    fn a_stopped_watch_calls_nobody_and_a_stuck_call_holds_nothing_up() {
        let watch = Arc::new(Watch::new());
        assert!(watch.call(|| true));
        let (started, wait_started) = std::sync::mpsc::channel();
        let (end, wait_end) = std::sync::mpsc::channel::<()>();
        let stuck = {
            let watch = watch.clone();
            std::thread::spawn(move || {
                watch.call(|| {
                    started.send(()).unwrap();
                    wait_end.recv().is_ok()
                })
            })
        };
        wait_started.recv().unwrap();
        let before = Instant::now();
        watch.stop();
        assert!(before.elapsed() < Duration::from_secs(5), "it gives up on a call that doesn't end");
        end.send(()).unwrap();
        assert!(stuck.join().unwrap());
        assert!(!watch.call(|| panic!("not once it's stopped")));
        let before = Instant::now();
        watch.rest(Duration::from_secs(30));
        assert!(before.elapsed() < Duration::from_secs(5), "and it doesn't rest");
    }

    #[test]
    fn the_tile_says_why_nectarlink_didnt_answer() {
        use pipe::{AskError, Untrusted};
        assert_eq!(ask_error_text(AskError::NotRunning), Text::NotRunning);
        assert_eq!(ask_error_text(AskError::Busy), Text::Busy);
        assert_eq!(ask_error_text(AskError::Untrusted(Untrusted::Account)), Text::OtherAccount);
        assert_eq!(ask_error_text(AskError::Untrusted(Untrusted::Program)), Text::OtherProgram);
        assert_eq!(ask_error_text(AskError::Untrusted(Untrusted::Session)), Text::OtherProgram);
        assert_eq!(ask_error_text(AskError::Timeout), Text::Declined);
        assert_eq!(ask_error_text(AskError::Unchecked("who is signed in")), Text::Failed);
        assert_eq!(ask_error_text(AskError::Broken), Text::Failed);
    }
}
