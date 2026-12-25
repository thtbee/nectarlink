// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Moving a file to the Recycle Bin, or leaving it where it is. Left to
//! itself, Windows deletes a file for good when the bin can't take it: on a
//! network share, on most USB sticks, when it's larger than the bin, or when
//! the bin is turned off for the drive.

#![allow(unsafe_code)]

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::E_ABORT,
        Storage::FileSystem::{GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW},
        System::{
            Com::{
                CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
                CoInitializeEx, CoUninitialize,
            },
            Registry::HKEY_CURRENT_USER,
        },
        UI::Shell::{
            FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
            IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
            SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, Ref, Result as WinResult},
};

use crate::folder_sync::NotRecycled;

/// `GetDriveTypeW`'s answers for a USB stick or card, and a network share.
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_REMOTE: u32 = 4;

/// Moves `path` to the Recycle Bin. Where the bin can't take it, the file
/// stays and the answer is [`NotRecycled::NoBin`].
pub fn recycle_file(path: &Path) -> Result<(), NotRecycled> {
    let size = std::fs::symlink_metadata(path).map_err(|e| NotRecycled::Failed(e.to_string()))?.len();
    // The shell wants backslashes.
    let path = path.to_string_lossy().replace('/', "\\");
    if !bin_of(&path).takes(size) {
        return Err(NotRecycled::NoBin);
    }
    // The shell's file operations need an apartment of their own, which a
    // shared worker thread may already have entered another way.
    std::thread::Builder::new()
        .name("recycle-file".into())
        .spawn(move || recycle_on_this_thread(&path))
        .map_err(|e| NotRecycled::Failed(e.to_string()))?
        .join()
        .unwrap_or_else(|_| Err(NotRecycled::Failed("moving to the Recycle Bin stopped".into())))
}

/// What Windows says about the Recycle Bin of a file's drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Bin {
    drive_type: u32,
    /// "Don't move files to the Recycle Bin", for the drive or by policy.
    turned_off: bool,
    max_mb: Option<u32>,
}

impl Bin {
    fn takes(self, size: u64) -> bool {
        !matches!(self.drive_type, DRIVE_REMOVABLE | DRIVE_REMOTE)
            && !self.turned_off
            && self.max_mb.is_none_or(|mb| size <= u64::from(mb) * 1024 * 1024)
    }
}

fn bin_of(path: &str) -> Bin {
    let mut root = vec![0u16; path.encode_utf16().count().max(260) + 2];
    // SAFETY: a valid string and a buffer whose length the call is given.
    let root = match unsafe { GetVolumePathNameW(&HSTRING::from(path), &mut root) } {
        Ok(()) => from_wide(&root),
        Err(_) => path.get(..3).unwrap_or(path).to_owned(),
    };
    let root = HSTRING::from(root);
    // SAFETY: a valid string.
    let drive_type = unsafe { GetDriveTypeW(&root) };
    let mut volume = [0u16; 64];
    // SAFETY: a valid string and a buffer whose length the call is given. A
    // drive without a volume name (a network share) has no settings either.
    let named = unsafe { GetVolumeNameForVolumeMountPointW(&root, &mut volume) }.is_ok();
    let settings = named.then(|| from_wide(&volume)).and_then(|name| bin_settings_key(&name));
    let dword =
        |value: &str| settings.as_deref().and_then(|key| super::reg_dword(HKEY_CURRENT_USER, key, value));
    let policy = super::reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer",
        "NoRecycleFiles",
    );
    Bin {
        drive_type,
        turned_off: dword("NukeOnDelete") == Some(1) || policy == Some(1),
        max_mb: dword("MaxCapacity"),
    }
}

fn from_wide(buffer: &[u16]) -> String {
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

/// Where Explorer keeps a volume's Recycle Bin settings, given its name
/// (`\\?\Volume{...}\`).
fn bin_settings_key(volume: &str) -> Option<String> {
    let (start, end) = (volume.find('{')?, volume.rfind('}')?);
    let guid = volume.get(start..=end).filter(|guid| guid.starts_with('{'))?;
    Some(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{guid}"))
}

fn recycle_on_this_thread(path: &str) -> Result<(), NotRecycled> {
    // SAFETY: this thread was just made for the call, and leaves the
    // apartment after every interface made in it is released.
    let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if entered.is_err() {
        return Err(NotRecycled::Failed(format!("COM isn't available: {entered:?}")));
    }
    let would_delete = Arc::new(AtomicBool::new(false));
    let result = delete_to_bin(path, &would_delete);
    // SAFETY: balances the call above.
    unsafe { CoUninitialize() };
    if would_delete.load(Ordering::Acquire) {
        return Err(NotRecycled::NoBin);
    }
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err(NotRecycled::Failed("moving to the Recycle Bin was cancelled".into())),
        Err(error) => Err(NotRecycled::Failed(format!("the Recycle Bin refused a file: {error}"))),
    }
}

/// Whether the file at `path` went to the bin. `would_delete` is set, and the
/// file left alone, when Windows was about to delete it instead.
fn delete_to_bin(path: &str, would_delete: &Arc<AtomicBool>) -> WinResult<bool> {
    // SAFETY: called in an apartment, with valid strings and interfaces that
    // live until the end of the block.
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let sink: IFileOperationProgressSink = OnlyToBin { would_delete: would_delete.clone() }.into();
        operation.DeleteItem(&item, &sink)?;
        operation.PerformOperations()?;
        Ok(!operation.GetAnyOperationsAborted()?.as_bool())
    }
}

/// Stops a deletion that wouldn't go to the Recycle Bin.
#[windows::core::implement(IFileOperationProgressSink)]
struct OnlyToBin {
    would_delete: Arc<AtomicBool>,
}

impl IFileOperationProgressSink_Impl for OnlyToBin_Impl {
    fn StartOperations(&self) -> WinResult<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> WinResult<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    /// The flag is missing for a file the bin can't take. An error here ends
    /// the operation before the file is touched.
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> WinResult<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.would_delete.store(true, Ordering::Release);
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> WinResult<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> WinResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_stays_where_the_bin_cant_take_it() {
        const DRIVE_FIXED: u32 = 3;
        let bin = Bin { drive_type: DRIVE_FIXED, turned_off: false, max_mb: Some(100) };
        assert!(bin.takes(100 * 1024 * 1024));
        assert!(!bin.takes(100 * 1024 * 1024 + 1), "larger than the bin");
        assert!(Bin { max_mb: None, ..bin }.takes(u64::MAX), "Windows hasn't noted a size yet");
        assert!(!Bin { turned_off: true, ..bin }.takes(1));
        assert!(!Bin { drive_type: DRIVE_REMOTE, ..bin }.takes(1), "a network share");
        assert!(!Bin { drive_type: DRIVE_REMOVABLE, ..bin }.takes(1), "a USB stick");
    }

    #[test]
    fn a_volumes_bin_settings_are_found_by_its_id() {
        let key = bin_settings_key(r"\\?\Volume{0a1b2c3d-0000-0000-0000-100000000000}\").unwrap();
        assert!(key.ends_with(r"\BitBucket\Volume\{0a1b2c3d-0000-0000-0000-100000000000}"));
        assert_eq!(bin_settings_key(""), None);
        assert_eq!(bin_settings_key("}{"), None);
    }
}
