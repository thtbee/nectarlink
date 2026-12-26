// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#![allow(unsafe_code)]

use super::{CF_DIBV5, CF_HDROP, build_dropfiles_payload, format, global_block};
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::{DATA_S_SAMEFORMATETC, DV_E_FORMATETC, E_NOTIMPL, OLE_E_ADVISENOTSUPPORTED, S_OK},
        System::{
            Com::{
                DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject, IDataObject_Impl,
                IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
            },
            Ole::{DROPEFFECT_COPY, OleInitialize, OleSetClipboard, OleUninitialize, ReleaseStgMedium},
        },
        UI::Shell::SHCreateStdEnumFmtEtc,
    },
    core::{BOOL, HRESULT, Ref, Result},
};

/// On the Qt thread: keep the staged files alive while Explorer can paste them.
pub fn publish(directory: tempfile::TempDir, paths: &[PathBuf], image: Option<Vec<u8>>) -> Result<()> {
    let data = copy_data(directory, paths, image)?;
    // SAFETY: the Qt GUI thread pumps the STA. Qt also holds its OLE initialization
    // for this thread, and this call balances its own initialization.
    unsafe {
        OleInitialize(None)?;
        let installed = OleSetClipboard(&data);
        OleUninitialize();
        installed
    }
}

fn copy_data(directory: tempfile::TempDir, paths: &[PathBuf], image: Option<Vec<u8>>) -> Result<IDataObject> {
    let tag = super::photo_format();
    if tag == 0 {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    let mut blocks = vec![
        (CF_HDROP, build_dropfiles_payload(paths)),
        (format("Preferred DropEffect"), DROPEFFECT_COPY.0.to_le_bytes().to_vec()),
        (tag, std::process::id().to_le_bytes().to_vec()),
    ];
    if let Some(dib) = image {
        blocks.push((CF_DIBV5, dib));
    }
    Ok(PhotoData { _directory: directory, blocks }.into())
}

#[windows::core::implement(IDataObject)]
struct PhotoData {
    _directory: tempfile::TempDir,
    blocks: Vec<(u32, Vec<u8>)>,
}

fn file_format(id: u32) -> FORMATETC {
    FORMATETC {
        cfFormat: id as u16,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

impl PhotoData {
    fn data(&self, format: &FORMATETC) -> Option<&[u8]> {
        if format.dwAspect != DVASPECT_CONTENT.0
            || format.tymed & TYMED_HGLOBAL.0 as u32 == 0
            || format.lindex != -1
        {
            return None;
        }
        self.blocks.iter().find(|(id, _)| *id == u32::from(format.cfFormat)).map(|(_, b)| b.as_slice())
    }
}

#[allow(non_snake_case)]
impl IDataObject_Impl for PhotoData_Impl {
    fn GetData(&self, spec: *const FORMATETC) -> Result<STGMEDIUM> {
        // SAFETY: COM provides a live FORMATETC for this call.
        let bytes = unsafe { spec.as_ref() }.and_then(|spec| self.data(spec)).ok_or(DV_E_FORMATETC)?;
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: global_block(bytes)? },
            ..Default::default()
        })
    }

    fn QueryGetData(&self, spec: *const FORMATETC) -> HRESULT {
        if unsafe { spec.as_ref() }.and_then(|spec| self.data(spec)).is_some() {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn SetData(&self, _: *const FORMATETC, medium: *const STGMEDIUM, release: BOOL) -> Result<()> {
        if release.as_bool()
            && let Some(medium) = unsafe { medium.as_ref() }
        {
            // The target transferred ownership of its receipt, even though Copy does not use it.
            let mut owned = medium.clone();
            unsafe { ReleaseStgMedium(&mut owned) };
        }
        Ok(())
    }

    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let formats: Vec<_> = self.blocks.iter().map(|(id, _)| file_format(*id)).collect();
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        if let Some(out) = unsafe { out.as_mut() } {
            out.ptd = std::ptr::null_mut();
        }
        DATA_S_SAMEFORMATETC
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_copy_exposes_files_and_an_image_without_a_move_request() {
        let directory = tempfile::tempdir().unwrap();
        let staged = directory.path().to_owned();
        let file = staged.join("test.png");
        std::fs::write(&file, b"test image").unwrap();
        let data = copy_data(directory, std::slice::from_ref(&file), Some(vec![1, 2, 3])).unwrap();

        for id in [CF_HDROP, CF_DIBV5, super::super::photo_format()] {
            assert_eq!(unsafe { data.QueryGetData(&file_format(id)) }, S_OK);
        }
        let mut effect = unsafe { data.GetData(&file_format(format("Preferred DropEffect"))).unwrap() };
        let handle = unsafe { effect.u.hGlobal };
        let bytes = unsafe { windows::Win32::System::Memory::GlobalLock(handle) }.cast::<u32>();
        assert!(!bytes.is_null());
        assert_eq!(unsafe { bytes.read_unaligned() }, DROPEFFECT_COPY.0);
        unsafe {
            let _ = windows::Win32::System::Memory::GlobalUnlock(handle);
            ReleaseStgMedium(&mut effect);
        }
        drop(data);
        assert!(!staged.exists());
    }
}
