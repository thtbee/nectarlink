// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `nectarlink_thumbprov`: Windows File Explorer Cloud Files thumbnail provider
//! (#1333).
//!
//! Explorer loads this DLL in-process for dehydrated placeholders inside a
//! registered `Nectarlink!<device_id>` sync root (via the `ThumbnailProvider`
//! registry value on the sync root and `HKLM\SOFTWARE\Classes\CLSID\{...}`
//! registered at install time). It implements `IInitializeWithItem` and
//! `IThumbnailProvider`, verifies the item is a photo or video inside a
//! NectarLink sync root, asks the running `nectarlink-desktop.exe` over a
//! per-session named pipe for decoded 32-bit BGRA pixels, and wraps them in a
//! top-down 32-bit DIB section `HBITMAP`.
//!
//! No JPEG/video decoding happens inside `explorer.exe`, every COM entry point
//! catches panics so nothing unwinds across FFI, and failures return promptly so
//! Explorer never stalls when NectarLink isn't running or the phone is offline.

#![allow(linker_messages)]

pub mod wire;

#[cfg(windows)]
mod pipe;

pub use wire::CLSID_TEXT;

#[cfg(windows)]
pub use self::com::*;

#[cfg(windows)]
#[allow(unsafe_code)]
mod com {
    use std::{
        ffi::c_void,
        panic::{AssertUnwindSafe, catch_unwind},
        sync::{
            Mutex,
            atomic::{AtomicU32, Ordering},
        },
    };

    use windows::{
        Win32::{
            Foundation::{
                CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_ACCESSDENIED, E_INVALIDARG,
                E_OUTOFMEMORY, E_POINTER, E_UNEXPECTED, ERROR_ALREADY_INITIALIZED, S_FALSE, S_OK,
            },
            Graphics::Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HBITMAP,
            },
            System::{
                Com::{CoTaskMemFree, IClassFactory, IClassFactory_Impl},
                SystemServices::SFGAO_FOLDER,
            },
            UI::Shell::{
                IInitializeWithItem, IInitializeWithItem_Impl, IShellItem, IThumbnailProvider,
                IThumbnailProvider_Impl, SIGDN_FILESYSPATH, WTS_ALPHATYPE, WTS_E_DATAFILEUNAVAILABLE,
                WTS_E_EXTRACTIONTIMEDOUT, WTS_E_FAILEDEXTRACTION, WTSAT_RGB, WTSAT_UNKNOWN,
            },
        },
        core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, implement},
    };

    use crate::{
        pipe::{self, FetchError},
        wire::{self, Status},
    };

    /// CLSID of the NectarLink Cloud Files thumbnail provider.
    pub const CLSID_NECTARLINK_THUMB_PROVIDER: GUID = GUID::from_u128(0x256b36f7_f365_48e4_bf7d_070585f2e415);

    /// Live COM objects and server locks from this DLL, for [`DllCanUnloadNow`].
    static ACTIVE_OBJECTS: AtomicU32 = AtomicU32::new(0);

    fn dec_active_objects() {
        let _ = ACTIVE_OBJECTS.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
    }

    #[derive(Debug)]
    struct ObjectGuard;

    impl ObjectGuard {
        fn new() -> Self {
            ACTIVE_OBJECTS.fetch_add(1, Ordering::Relaxed);
            Self
        }
    }

    impl Drop for ObjectGuard {
        fn drop(&mut self) {
            dec_active_objects();
        }
    }

    /// Creates a top-down 32-bit `BI_RGB` DIB section containing `bgra`.
    fn create_dib_bitmap(width: u32, height: u32, bgra: &[u8]) -> windows::core::Result<HBITMAP> {
        if !(1..=wire::MAX_DIM).contains(&width) || !(1..=wire::MAX_DIM).contains(&height) {
            return Err(E_INVALIDARG.into());
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| windows::core::Error::from(E_INVALIDARG))?;
        if bgra.len() != expected || expected > wire::MAX_PIXELS_BYTES {
            return Err(E_INVALIDARG.into());
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative height selects a top-down DIB matching BGRA row order.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: expected as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `bmi` is a valid stack BITMAPINFO and `bits` is a valid out pointer.
        let hbmp = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
            .map_err(|_| windows::core::Error::from(E_OUTOFMEMORY))?;
        if bits.is_null() {
            // SAFETY: `hbmp` was just returned by CreateDIBSection.
            unsafe {
                let _ = DeleteObject(hbmp.into());
            }
            return Err(E_OUTOFMEMORY.into());
        }
        // SAFETY: `CreateDIBSection` allocated `width * height * 4 == bgra.len()` bytes
        // at `bits`, disjoint from `bgra`.
        unsafe {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
        }
        Ok(hbmp)
    }

    fn map_fetch_error(err: FetchError) -> HRESULT {
        match err {
            FetchError::NotRunning | FetchError::Busy => WTS_E_DATAFILEUNAVAILABLE,
            FetchError::Timeout => WTS_E_EXTRACTIONTIMEDOUT,
            FetchError::CantOpen(_)
            | FetchError::Untrusted(_)
            | FetchError::Unchecked
            | FetchError::Broken => WTS_E_FAILEDEXTRACTION,
        }
    }

    fn map_status_error(status: Status) -> HRESULT {
        match status {
            Status::Unavailable => WTS_E_DATAFILEUNAVAILABLE,
            Status::Timeout => WTS_E_EXTRACTIONTIMEDOUT,
            Status::Ok | Status::NotFound | Status::Failed => WTS_E_FAILEDEXTRACTION,
        }
    }

    #[implement(IInitializeWithItem, IThumbnailProvider)]
    struct ThumbProvider {
        /// Local filesystem path from `IInitializeWithItem::Initialize`.
        path: Mutex<Option<String>>,
        /// Optional sync root override for unit tests; `None` reads `SyncRootManager`.
        test_roots: Option<Vec<String>>,
        _guard: ObjectGuard,
    }

    impl ThumbProvider {
        fn new() -> Self {
            Self { path: Mutex::new(None), test_roots: None, _guard: ObjectGuard::new() }
        }

        fn roots(&self) -> Vec<String> {
            match &self.test_roots {
                Some(roots) => roots.clone(),
                None => pipe::registered_sync_roots(),
            }
        }
    }

    impl IInitializeWithItem_Impl for ThumbProvider_Impl {
        fn Initialize(&self, psi: Ref<'_, IShellItem>, _grfmode: u32) -> windows::core::Result<()> {
            catch_unwind(AssertUnwindSafe(|| {
                let item = psi.as_ref().ok_or_else(|| windows::core::Error::from(E_INVALIDARG))?;
                let mut slot = self.path.lock().unwrap_or_else(|e| e.into_inner());
                if slot.is_some() {
                    return Err(ERROR_ALREADY_INITIALIZED.to_hresult().into());
                }
                // Refuse directories (even ones whose names happen to end in `.jpg`).
                // SAFETY: `item` is a live COM interface pointer.
                if let Ok(attrs) = unsafe { item.GetAttributes(SFGAO_FOLDER) }
                    && (attrs.0 & SFGAO_FOLDER.0) != 0
                {
                    return Err(WTS_E_FAILEDEXTRACTION.into());
                }
                // SAFETY: `item` is live; the returned string is freed immediately.
                let wide = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }
                    .map_err(|_| windows::core::Error::from(WTS_E_FAILEDEXTRACTION))?;
                // SAFETY: `wide` was allocated by the shell via `CoTaskMemAlloc`.
                let path = unsafe {
                    let s = wide.to_string().ok();
                    CoTaskMemFree(Some(wide.0.cast()));
                    s
                }
                .ok_or_else(|| windows::core::Error::from(WTS_E_FAILEDEXTRACTION))?;

                if !wire::validate_local_path(&path) || !wire::is_thumbnailable_path(&path) {
                    return Err(WTS_E_FAILEDEXTRACTION.into());
                }
                // Refuse any file outside this user's registered NectarLink sync roots.
                let roots = self.roots();
                if !wire::is_under_any_root(&path, &roots) {
                    return Err(E_ACCESSDENIED.into());
                }
                *slot = Some(path);
                Ok(())
            }))
            .unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
        }
    }

    impl IThumbnailProvider_Impl for ThumbProvider_Impl {
        fn GetThumbnail(
            &self,
            cx: u32,
            phbmp: *mut HBITMAP,
            pdwalpha: *mut WTS_ALPHATYPE,
        ) -> windows::core::Result<()> {
            catch_unwind(AssertUnwindSafe(|| {
                if phbmp.is_null() || pdwalpha.is_null() {
                    return Err(E_POINTER.into());
                }
                // SAFETY: both out pointers were checked non-null.
                unsafe {
                    *phbmp = HBITMAP::default();
                    *pdwalpha = WTSAT_UNKNOWN;
                }
                let target = wire::clamp_size(cx).ok_or_else(|| windows::core::Error::from(E_INVALIDARG))?;
                let path = self
                    .path
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
                    .ok_or_else(|| windows::core::Error::from(E_UNEXPECTED))?;

                let response = pipe::fetch_thumbnail(&path, target)
                    .map_err(|e| windows::core::Error::from(map_fetch_error(e)))?;
                if response.status != Status::Ok {
                    return Err(map_status_error(response.status).into());
                }
                let hbmp = create_dib_bitmap(response.width, response.height, &response.bgra)?;
                // SAFETY: both out pointers are valid and non-null.
                unsafe {
                    *phbmp = hbmp;
                    *pdwalpha = WTSAT_RGB;
                }
                Ok(())
            }))
            .unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
        }
    }

    #[implement(IClassFactory)]
    struct Factory {
        _guard: ObjectGuard,
    }

    impl IClassFactory_Impl for Factory_Impl {
        fn CreateInstance(
            &self,
            outer: Ref<'_, IUnknown>,
            riid: *const GUID,
            object: *mut *mut c_void,
        ) -> windows::core::Result<()> {
            catch_unwind(AssertUnwindSafe(|| {
                if object.is_null() {
                    return Err(E_POINTER.into());
                }
                // SAFETY: checked non-null.
                unsafe { *object = std::ptr::null_mut() };
                if !outer.is_null() {
                    return Err(CLASS_E_NOAGGREGATION.into());
                }
                if riid.is_null() {
                    return Err(E_INVALIDARG.into());
                }
                let provider: IThumbnailProvider = ThumbProvider::new().into();
                // SAFETY: `riid` and `object` were validated above.
                unsafe { provider.query(riid, object).ok() }
            }))
            .unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
        }

        fn LockServer(&self, lock: BOOL) -> windows::core::Result<()> {
            catch_unwind(AssertUnwindSafe(|| {
                if lock.as_bool() {
                    ACTIVE_OBJECTS.fetch_add(1, Ordering::Relaxed);
                } else {
                    dec_active_objects();
                }
                Ok(())
            }))
            .unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
        }
    }

    /// Standard COM entry point: returns the class factory for
    /// [`CLSID_NECTARLINK_THUMB_PROVIDER`].
    ///
    /// # Safety
    /// `rclsid`, `riid`, and `ppv` must follow COM's `DllGetClassObject` contract.
    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn DllGetClassObject(
        rclsid: *const GUID,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        catch_unwind(AssertUnwindSafe(|| {
            if ppv.is_null() {
                return E_POINTER;
            }
            // SAFETY: checked non-null.
            unsafe { *ppv = std::ptr::null_mut() };
            if rclsid.is_null() || riid.is_null() {
                return E_INVALIDARG;
            }
            // SAFETY: checked non-null.
            if unsafe { *rclsid } != CLSID_NECTARLINK_THUMB_PROVIDER {
                return CLASS_E_CLASSNOTAVAILABLE;
            }
            let factory: IClassFactory = Factory { _guard: ObjectGuard::new() }.into();
            // SAFETY: `riid` and `ppv` were validated above.
            unsafe { factory.query(riid, ppv) }
        }))
        .unwrap_or(E_UNEXPECTED)
    }

    /// Standard COM entry point: whether no objects or locks from this DLL remain.
    #[unsafe(no_mangle)]
    pub extern "system" fn DllCanUnloadNow() -> HRESULT {
        catch_unwind(AssertUnwindSafe(|| {
            if ACTIVE_OBJECTS.load(Ordering::Relaxed) == 0 { S_OK } else { S_FALSE }
        }))
        .unwrap_or(S_FALSE)
    }

    #[cfg(test)]
    mod tests {
        use windows::{
            Win32::{
                Graphics::Gdi::{BITMAP, GetObjectW},
                System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
                UI::Shell::SHCreateItemFromParsingName,
            },
            core::HSTRING,
        };

        use super::*;

        /// Serializes tests that inspect the DLL-wide `ACTIVE_OBJECTS` counter.
        static OBJECT_TEST_LOCK: Mutex<()> = Mutex::new(());

        fn with_com<T>(f: impl FnOnce() -> T) -> T {
            // SAFETY: paired with CoUninitialize below when CoInitializeEx succeeds.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            let out = f();
            if init {
                // SAFETY: pairs with successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
            out
        }

        #[test]
        fn clsid_guid_matches_text_constant() {
            assert_eq!(format!("{{{CLSID_NECTARLINK_THUMB_PROVIDER:?}}}"), wire::CLSID_TEXT);
        }

        #[test]
        fn dll_class_factory_creates_provider_and_tracks_unload() {
            let _lock = OBJECT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut raw = std::ptr::null_mut();
            // SAFETY: valid local pointers.
            let hr =
                unsafe { DllGetClassObject(&CLSID_NECTARLINK_THUMB_PROVIDER, &IClassFactory::IID, &mut raw) };
            assert_eq!(hr, S_OK);
            assert_eq!(DllCanUnloadNow(), S_FALSE);
            // SAFETY: `raw` is the IClassFactory just returned.
            let factory = unsafe { IClassFactory::from_raw(raw) };
            // SAFETY: plain COM calls.
            let provider: IThumbnailProvider = unsafe { factory.CreateInstance(None) }.unwrap();
            let init: IInitializeWithItem = provider.cast().unwrap();

            // Unknown CLSID is rejected cleanly.
            let other = GUID::from_u128(1);
            let mut raw_other = std::ptr::null_mut();
            // SAFETY: valid local pointers.
            let hr = unsafe { DllGetClassObject(&other, &IClassFactory::IID, &mut raw_other) };
            assert_eq!(hr, CLASS_E_CLASSNOTAVAILABLE);
            assert!(raw_other.is_null());

            // Uninitialized GetThumbnail fails fast without touching the pipe.
            let mut hbmp = HBITMAP::default();
            let mut alpha = WTSAT_UNKNOWN;
            // SAFETY: valid out pointers.
            let err = unsafe { provider.GetThumbnail(128, &mut hbmp, &mut alpha) }.unwrap_err();
            assert_eq!(err.code(), E_UNEXPECTED);
            // Null out pointers return E_POINTER.
            // SAFETY: testing null-pointer validation.
            let err = unsafe { provider.GetThumbnail(128, std::ptr::null_mut(), &mut alpha) }.unwrap_err();
            assert_eq!(err.code(), E_POINTER);
            // Zero size returns E_INVALIDARG.
            // SAFETY: valid out pointers.
            let err = unsafe { provider.GetThumbnail(0, &mut hbmp, &mut alpha) }.unwrap_err();
            assert_eq!(err.code(), E_INVALIDARG);

            drop(init);
            drop(provider);
            drop(factory);
            assert_eq!(DllCanUnloadNow(), S_OK);
        }

        #[test]
        fn lock_server_unlock_saturates_at_zero() {
            let _lock = OBJECT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut raw = std::ptr::null_mut();
            // SAFETY: valid local pointers.
            let hr =
                unsafe { DllGetClassObject(&CLSID_NECTARLINK_THUMB_PROVIDER, &IClassFactory::IID, &mut raw) };
            assert_eq!(hr, S_OK);
            // SAFETY: `raw` is the IClassFactory just returned.
            let factory = unsafe { IClassFactory::from_raw(raw) };

            // Balanced lock/unlock keeps the factory counted.
            // SAFETY: plain COM calls.
            unsafe { factory.LockServer(true) }.unwrap();
            // SAFETY: plain COM calls.
            unsafe { factory.LockServer(false) }.unwrap();
            assert_eq!(DllCanUnloadNow(), S_FALSE);

            // Unbalanced unlocks saturate at 0 instead of underflowing to u32::MAX.
            for _ in 0..4 {
                // SAFETY: plain COM calls.
                unsafe { factory.LockServer(false) }.unwrap();
            }
            drop(factory);
            assert_eq!(DllCanUnloadNow(), S_OK);
        }

        #[test]
        fn initialize_refuses_outside_root_non_media_folders_and_reinit() {
            let _lock = OBJECT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            with_com(|| {
                let unique = format!("nectarlink-thumbprov-test-{}", std::process::id());
                let base = std::env::temp_dir().join(unique);
                std::fs::create_dir_all(&base).unwrap();
                // The shell names items by their long path; TEMP can be a short 8.3
                // one (`C:\Users\RUNNER~1\...` on CI), so the root takes the long form.
                let long = std::fs::canonicalize(&base).unwrap();
                let long = long.to_string_lossy();
                let base = std::path::PathBuf::from(long.strip_prefix(r"\\?\").unwrap_or(&long));
                let root = base.join("Nectarlink").join("Pixel 9");
                let outside = base.join("Other");
                let folder_jpg = root.join("folder.jpg");
                std::fs::create_dir_all(&folder_jpg).unwrap();
                std::fs::create_dir_all(&outside).unwrap();

                let photo = root.join("IMG_1.jpg");
                let doc = root.join("notes.txt");
                let outside_photo = outside.join("IMG_2.jpg");
                std::fs::write(&photo, b"not-a-real-jpg").unwrap();
                std::fs::write(&doc, b"hello").unwrap();
                std::fs::write(&outside_photo, b"outside").unwrap();

                let roots = vec![root.to_string_lossy().into_owned()];
                let make_provider = || -> IInitializeWithItem {
                    ThumbProvider {
                        path: Mutex::new(None),
                        test_roots: Some(roots.clone()),
                        _guard: ObjectGuard::new(),
                    }
                    .into()
                };
                let shell_item = |p: &std::path::Path| -> IShellItem {
                    // SAFETY: valid wide string path to existing item.
                    unsafe { SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None) }.unwrap()
                };

                // Outside sync root -> E_ACCESSDENIED.
                let p = make_provider();
                let item = shell_item(&outside_photo);
                // SAFETY: live COM interface.
                let err = unsafe { p.Initialize(&item, 0) }.unwrap_err();
                assert_eq!(err.code(), E_ACCESSDENIED);

                // Non-media inside sync root -> WTS_E_FAILEDEXTRACTION.
                let p = make_provider();
                let item = shell_item(&doc);
                // SAFETY: live COM interface.
                let err = unsafe { p.Initialize(&item, 0) }.unwrap_err();
                assert_eq!(err.code(), WTS_E_FAILEDEXTRACTION);

                // Folder named *.jpg inside sync root -> WTS_E_FAILEDEXTRACTION.
                let p = make_provider();
                let item = shell_item(&folder_jpg);
                // SAFETY: live COM interface.
                let err = unsafe { p.Initialize(&item, 0) }.unwrap_err();
                assert_eq!(err.code(), WTS_E_FAILEDEXTRACTION);

                // Photo inside sync root -> succeeds, second Initialize fails with ERROR_ALREADY_INITIALIZED.
                let p = make_provider();
                let item = shell_item(&photo);
                // SAFETY: live COM interface.
                unsafe { p.Initialize(&item, 0) }.unwrap();
                // SAFETY: live COM interface.
                let err = unsafe { p.Initialize(&item, 0) }.unwrap_err();
                assert_eq!(err.code(), ERROR_ALREADY_INITIALIZED.to_hresult());

                let _ = std::fs::remove_dir_all(&base);
            });
        }

        #[test]
        fn create_dib_bitmap_builds_32bpp_bitmap_and_validates_inputs() {
            let bgra = [0x11u8, 0x22, 0x33, 0xFF].repeat(6 * 4);
            let hbmp = create_dib_bitmap(6, 4, &bgra).unwrap();
            let mut bm = BITMAP::default();
            // SAFETY: valid HBITMAP and BITMAP struct buffer.
            let written = unsafe {
                GetObjectW(
                    hbmp.into(),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(std::ptr::from_mut(&mut bm).cast()),
                )
            };
            assert_eq!(written as usize, std::mem::size_of::<BITMAP>());
            assert_eq!((bm.bmWidth, bm.bmHeight, bm.bmBitsPixel), (6, 4, 32));
            // SAFETY: owned HBITMAP freed once.
            unsafe {
                let _ = DeleteObject(hbmp.into());
            }

            assert!(create_dib_bitmap(0, 4, &[]).is_err());
            assert!(create_dib_bitmap(6, 4, &[0; 12]).is_err());
            assert!(
                create_dib_bitmap(wire::MAX_DIM + 1, 1, &vec![0; (wire::MAX_DIM as usize + 1) * 4]).is_err()
            );
        }
    }
}
