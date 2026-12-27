// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Shared-memory frame transport between `nectarlink-desktop.exe` and
//! `nectarlink_vcam.dll`, plus placeholder frame rendering and RGB32/NV12
//! conversion.

use std::sync::{
    Mutex,
    atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering},
};

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont, point};

#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree},
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        System::Memory::{
            CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
            OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
        },
    },
    core::{HSTRING, PCWSTR},
};

#[cfg(windows)]
use crate::channel::CameraChannel;

/// The mapping the Linux and macOS cameras share with the app. On Unix it
/// becomes a file owned by the user (`unix_shm_path`). Windows doesn't use it:
/// each Windows camera has its own channel ([`crate::channel::CameraChannel`]).
pub const DEFAULT_MAPPING_NAME: &str = "Global\\NectarlinkVcamFrame_v2";
/// The fallback name on Unix, and on Windows the app's own session mapping
/// while it has no camera channel to join.
pub const LOCAL_MAPPING_NAME: &str = "Local\\NectarlinkVcamFrame_v2";

pub const MAX_WIDTH: u32 = 3840;
pub const MAX_HEIGHT: u32 = 2160;
pub const MAX_FRAME_BYTES: usize = (MAX_WIDTH as usize) * (MAX_HEIGHT as usize) * 4;
pub const HEADER_BYTES: usize = std::mem::size_of::<SharedHeader>();
const _: () = assert!(HEADER_BYTES == 128);
pub const TOTAL_MAPPING_BYTES: usize = HEADER_BYTES + MAX_FRAME_BYTES;

const MAGIC: u32 = 0x4E4C_5643; // "NLVC"
const VERSION: u32 = 1;

#[repr(C, align(64))]
#[derive(Debug)]
pub struct SharedHeader {
    pub magic: AtomicU32,
    pub version: AtomicU32,
    /// Even when consistent, odd while a writer is updating the buffer.
    pub seq: AtomicU64,
    /// `1` while a live camera stream is active, `0` when idle.
    pub active: AtomicU32,
    pub width: AtomicU32,
    pub height: AtomicU32,
    pub stride: AtomicU32,
    pub _pad: AtomicU32,
    pub timestamp_us: AtomicU64,
    pub phone_name: [AtomicU8; 24],
    /// `1` while the idle picture should say the camera is starting (#1665).
    /// In bytes that were unused before, so always `0` from an older app and
    /// never looked at by an older camera.
    pub starting: AtomicU32,
    /// The process that wrote the frame, for a camera that outlives it. `0`
    /// from an older app, as with `starting`.
    pub writer: AtomicU32,
}

/// Reader-local storage; never part of the shared-memory layout.
struct CachedLiveFrame {
    seq: u64,
    width: u32,
    height: u32,
    timestamp_us: u64,
    bgrx: Vec<u8>,
}

/// Shared-memory mapping handle and view. Safe to share across threads.
#[cfg(windows)]
pub struct SharedFrameMapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    last_read: Mutex<Option<CachedLiveFrame>>,
}

/// Shared-memory mapping file descriptor and mapped view on Unix (`/dev/shm`).
#[cfg(unix)]
pub struct SharedFrameMapping {
    fd: std::os::fd::OwnedFd,
    view: *mut std::ffi::c_void,
    last_read: Mutex<Option<CachedLiveFrame>>,
}

#[allow(unsafe_code)]
// SAFETY: the underlying OS file mapping handle and mapped view address are
// process-wide and synchronized via atomic operations in `SharedHeader`.
unsafe impl Send for SharedFrameMapping {}
#[allow(unsafe_code)]
unsafe impl Sync for SharedFrameMapping {}

#[cfg(windows)]
impl std::fmt::Debug for SharedFrameMapping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedFrameMapping").field("view", &self.view.Value).finish()
    }
}

#[cfg(unix)]
impl std::fmt::Debug for SharedFrameMapping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedFrameMapping").field("view", &self.view).finish()
    }
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn unix_shm_path(name: &str) -> std::path::PathBuf {
    use std::os::unix::fs::MetadataExt;
    let sanitized: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    // SAFETY: `geteuid` has no preconditions and is always safe to call on POSIX.
    let uid = unsafe { libc::geteuid() };
    let file_name = format!("nectarlink_shm_{uid}_{sanitized}");
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from)
        && let Ok(meta) = std::fs::symlink_metadata(&runtime_dir)
        && meta.is_dir()
        && meta.uid() == uid
        && (meta.mode() & 0o077) == 0
    {
        return runtime_dir.join(file_name);
    }
    let base = if std::path::Path::new("/dev/shm").is_dir() {
        std::path::PathBuf::from("/dev/shm")
    } else {
        std::env::temp_dir()
    };
    base.join(file_name)
}

#[cfg(windows)]
impl SharedFrameMapping {
    pub(crate) fn control_failed(&self) -> bool {
        self.header()._pad.load(Ordering::Acquire) != 0
    }

    pub(crate) fn fail_control(&self) {
        self.header()._pad.store(1, Ordering::Release);
    }
    pub(crate) fn fail_control_code(&self, code: i32) {
        self.header()._pad.store(code as u32, Ordering::Release);
    }

    /// A reader said it can't open the textures. Forgotten when the app starts
    /// sharing new ones: what was wrong with the old ones may be over.
    pub(crate) fn clear_failure(&self) {
        self.header()._pad.store(0, Ordering::Release);
    }

    pub(crate) fn control_code(&self) -> i32 {
        self.header()._pad.load(Ordering::Acquire) as i32
    }

    #[cfg(test)]
    pub(crate) fn control_stats(&self) -> (u32, u32) {
        (self.header().height.load(Ordering::Relaxed), self.header().stride.load(Ordering::Relaxed))
    }

    #[cfg(test)]
    pub(crate) fn count_gpu_sample(&self) {
        self.header().height.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn count_download(&self) {
        self.header().stride.fetch_add(1, Ordering::Relaxed);
    }

    /// Binary control messages use their own mapping name, never the RGB mapping.
    /// A busy writer is distinct from idle so GPU readers can retain a snapshot.
    #[allow(unsafe_code)]
    pub(crate) fn read_control(&self) -> Option<(u64, Vec<u8>)> {
        let h = self.header();
        for _ in 0..3 {
            let seq = h.seq.load(Ordering::Acquire);
            if seq & 1 != 0 {
                continue;
            }
            if h.active.load(Ordering::Acquire) == 0 {
                return Some((seq, Vec::new()));
            }
            let len = h.width.load(Ordering::Relaxed) as usize;
            if len > 256 {
                return Some((seq, Vec::new()));
            }
            let bytes = unsafe { std::slice::from_raw_parts(self.payload_ptr(), len) }.to_vec();
            std::sync::atomic::fence(Ordering::Acquire);
            if seq == h.seq.load(Ordering::Acquire) {
                return Some((seq, bytes));
            }
        }
        None
    }

    #[allow(unsafe_code)]
    pub(crate) fn write_control(&self, bytes: &[u8]) {
        assert!(bytes.len() <= 256);
        let h = self.header();
        let seq = h.seq.load(Ordering::Relaxed) | 1;
        h.seq.store(seq, Ordering::Release);
        std::sync::atomic::fence(Ordering::AcqRel);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.payload_ptr(), bytes.len());
        }
        h.width.store(bytes.len() as u32, Ordering::Relaxed);
        h.active.store(1, Ordering::Relaxed);
        h.seq.store(seq.wrapping_add(1), Ordering::Release);
    }

    /// Opens or creates the shared-memory frame mapping with `name`, with the
    /// creating account's default access when it's new.
    #[allow(unsafe_code)]
    pub fn open_or_create(name: &str) -> windows::core::Result<Self> {
        Self::create_sized(name, TOTAL_MAPPING_BYTES, None)
    }
    pub(crate) fn open_or_create_control(name: &str) -> windows::core::Result<Self> {
        Self::create_sized(name, HEADER_BYTES + 256, None)
    }

    /// For the camera's media source: `channel`'s frame mapping, open only to
    /// its owner, LocalService and the system. Global when the source runs in
    /// the Frame Server, else in the caller's session (in-process, as in tests).
    pub fn for_channel(channel: &CameraChannel) -> windows::core::Result<Self> {
        let sddl = channel.access_sddl();
        Self::create_sized(&channel.frame_name(), TOTAL_MAPPING_BYTES, Some(&sddl))
            .or_else(|_| Self::create_sized(&channel.local_frame_name(), TOTAL_MAPPING_BYTES, Some(&sddl)))
    }

    /// `channel`'s GPU descriptor mapping, with the same access as its frames.
    pub(crate) fn control_for_channel(channel: &CameraChannel) -> windows::core::Result<Self> {
        let sddl = channel.access_sddl();
        Self::create_sized(&channel.gpu_name(), HEADER_BYTES + 256, Some(&sddl))
            .or_else(|_| Self::create_sized(&channel.local_gpu_name(), HEADER_BYTES + 256, Some(&sddl)))
    }

    #[allow(unsafe_code)]
    fn create_sized(name: &str, bytes: usize, sddl: Option<&str>) -> windows::core::Result<Self> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        if let Some(sddl) = sddl {
            let sddl = HSTRING::from(sddl);
            // SAFETY: a NUL-terminated SDDL string; the descriptor is freed below.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None)?;
            }
        }
        let attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: `CreateFileMappingW` with `INVALID_HANDLE_VALUE` creates or opens
        // a pagefile-backed named mapping of `TOTAL_MAPPING_BYTES` bytes; `attrs`
        // and the descriptor it points to outlive the call.
        let handle = unsafe {
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                (!sd.0.is_null()).then_some(&raw const attrs),
                PAGE_READWRITE,
                0,
                bytes as u32,
                PCWSTR(wide.as_ptr()),
            );
            if !sd.0.is_null() {
                let _ = LocalFree(Some(HLOCAL(sd.0)));
            }
            handle?
        };
        Self::map(handle, bytes)
    }

    /// For a media source reading a caller-chosen mapping (tests).
    pub fn for_camera(name: &str) -> windows::core::Result<Self> {
        Self::open_or_create(name)
    }

    /// Opens an existing mapping (the app joining its camera's channel).
    #[allow(unsafe_code)]
    pub fn open_existing(name: &str) -> windows::core::Result<Self> {
        Self::open_sized(name, TOTAL_MAPPING_BYTES)
    }
    pub(crate) fn open_existing_control(name: &str) -> windows::core::Result<Self> {
        Self::open_sized(name, HEADER_BYTES + 256)
    }
    #[allow(unsafe_code)]
    fn open_sized(name: &str, bytes: usize) -> windows::core::Result<Self> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: opens a named mapping by a NUL-terminated name.
        let handle =
            unsafe { OpenFileMappingW((FILE_MAP_READ | FILE_MAP_WRITE).0, false, PCWSTR(wide.as_ptr()))? };
        Self::map(handle, bytes)
    }

    #[allow(unsafe_code)]
    fn map(handle: HANDLE, bytes: usize) -> windows::core::Result<Self> {
        // SAFETY: maps the whole section, which is `TOTAL_MAPPING_BYTES` long
        // whichever side created it (both use the same size).
        unsafe {
            // Read and write only: that's all the app is granted on its channel.
            let view = MapViewOfFile(handle, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, bytes);
            if view.Value.is_null() {
                let err = windows::core::Error::from_thread();
                let _ = CloseHandle(handle);
                return Err(err);
            }
            let mapping = Self { handle, view, last_read: Mutex::new(None) };
            mapping.ensure_initialized();
            Ok(mapping)
        }
    }

    #[allow(unsafe_code)]
    fn header(&self) -> &SharedHeader {
        // SAFETY: `self.view.Value` points to a valid mapping of `TOTAL_MAPPING_BYTES`
        // aligned to page boundaries (>= 64 bytes).
        unsafe { &*(self.view.Value as *const SharedHeader) }
    }

    #[allow(unsafe_code)]
    fn payload_ptr(&self) -> *mut u8 {
        // SAFETY: `HEADER_BYTES` is within `TOTAL_MAPPING_BYTES`.
        unsafe { (self.view.Value as *mut u8).add(HEADER_BYTES) }
    }
}

#[cfg(unix)]
impl SharedFrameMapping {
    /// Opens or creates the shared-memory frame mapping with `name` in
    /// `$XDG_RUNTIME_DIR`, `/dev/shm`, or `std::env::temp_dir()` with `0600`
    /// owner-only permissions.
    pub fn open_or_create(name: &str) -> std::io::Result<Self> {
        let path = unix_shm_path(name);
        Self::open_or_create_at(&path)
    }

    /// Opens or creates the shared-memory frame mapping at an explicit `path`
    /// (for example, a macOS App Group container) with `0600` owner-only
    /// permissions.
    #[allow(unsafe_code)]
    pub fn open_or_create_at(path: &std::path::Path) -> std::io::Result<Self> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // SAFETY: `geteuid` has no preconditions.
        let uid = unsafe { libc::geteuid() };
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.uid() != uid {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "shared frame mapping is not a regular file owned by current user",
            ));
        }
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.set_len(TOTAL_MAPPING_BYTES as u64)?;
        Self::map(std::os::fd::OwnedFd::from(file))
    }

    /// For the camera's media source: the global mapping, or the caller's
    /// session's when it may not create global objects (in-process tests).
    pub fn for_camera(name: &str) -> std::io::Result<Self> {
        if name == DEFAULT_MAPPING_NAME {
            Self::open_or_create(DEFAULT_MAPPING_NAME).or_else(|_| Self::open_or_create(LOCAL_MAPPING_NAME))
        } else {
            Self::open_or_create(name)
        }
    }

    /// Opens an existing mapping without creating it.
    #[allow(unsafe_code)]
    pub fn open_existing(name: &str) -> std::io::Result<Self> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let path = unix_shm_path(name);
        // SAFETY: `geteuid` has no preconditions.
        let uid = unsafe { libc::geteuid() };
        let file =
            std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.uid() != uid {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "shared frame mapping is not a regular file owned by current user",
            ));
        }
        let len = meta.len();
        if (len as usize) < TOTAL_MAPPING_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "shared frame mapping smaller than expected",
            ));
        }
        Self::map(std::os::fd::OwnedFd::from(file))
    }

    #[allow(unsafe_code)]
    fn map(fd: std::os::fd::OwnedFd) -> std::io::Result<Self> {
        use std::os::fd::AsRawFd;
        // SAFETY: `mmap` maps `TOTAL_MAPPING_BYTES` from a valid open file descriptor.
        unsafe {
            let view = libc::mmap(
                std::ptr::null_mut(),
                TOTAL_MAPPING_BYTES,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            );
            if view == libc::MAP_FAILED || view.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mapping = Self { fd, view, last_read: Mutex::new(None) };
            mapping.ensure_initialized();
            Ok(mapping)
        }
    }

    #[allow(unsafe_code)]
    fn header(&self) -> &SharedHeader {
        // SAFETY: `self.view` points to a valid page-aligned mapping of `TOTAL_MAPPING_BYTES`.
        unsafe { &*(self.view as *const SharedHeader) }
    }

    #[allow(unsafe_code)]
    fn payload_ptr(&self) -> *mut u8 {
        // SAFETY: `HEADER_BYTES` is within `TOTAL_MAPPING_BYTES`.
        unsafe { (self.view as *mut u8).add(HEADER_BYTES) }
    }
}

/// Outcome of polling [`SharedFrameMapping::read_live_bgrx_if_changed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveFrame {
    /// A live frame was copied into `out_bgrx` with this timestamp.
    Frame(u64),
    /// The stream is still live on the exact frame the caller already has;
    /// `out_bgrx` was not rewritten.
    Unchanged,
    /// No live frame is available; the caller supplies its own idle frame
    /// and must not use the contents of `out_bgrx`.
    Idle,
}

impl SharedFrameMapping {
    fn ensure_initialized(&self) {
        let h = self.header();
        if h.magic.load(Ordering::Acquire) != MAGIC {
            h.version.store(VERSION, Ordering::Relaxed);
            h.magic.store(MAGIC, Ordering::Release);
        }
    }

    fn store_phone_name(&self, name: &str) {
        let h = self.header();
        let name = shortened(name, h.phone_name.len());
        let bytes = name.as_bytes();
        let len = bytes.len();
        for (i, slot) in h.phone_name.iter().enumerate() {
            let b = if i < len { bytes[i] } else { 0 };
            slot.store(b, Ordering::Relaxed);
        }
    }

    pub fn load_phone_name(&self) -> String {
        let h = self.header();
        let mut bytes = Vec::with_capacity(h.phone_name.len());
        for slot in &h.phone_name {
            let b = slot.load(Ordering::Relaxed);
            if b == 0 {
                break;
            }
            bytes.push(b);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Reads the phone name without caching a partial update. If a writer is
    /// busy, the Linux feeder can keep its last idle image until the next poll.
    #[cfg(target_os = "linux")]
    pub fn try_load_phone_name(&self) -> Option<String> {
        let h = self.header();
        let seq = h.seq.load(Ordering::Acquire);
        if seq & 1 != 0 {
            return None;
        }
        let name = self.load_phone_name();
        std::sync::atomic::fence(Ordering::Acquire);
        (seq == h.seq.load(Ordering::Acquire)).then_some(name)
    }

    /// Whether the idle picture says the camera is starting instead of asking
    /// to start it.
    pub fn set_starting(&self, starting: bool) {
        self.header().starting.store(starting.into(), Ordering::Release);
    }

    pub fn starting(&self) -> bool {
        self.header().starting.load(Ordering::Acquire) == 1
    }

    /// Whether the app that wrote the last frame has ended without marking the
    /// stream idle: it crashed or was killed. False when that can't be told.
    #[cfg(windows)]
    #[allow(unsafe_code)]
    pub fn writer_is_gone(&self) -> bool {
        use windows::Win32::{
            Foundation::{ERROR_INVALID_PARAMETER, WAIT_OBJECT_0},
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        };
        let writer = self.header().writer.load(Ordering::Relaxed);
        if writer == 0 {
            return false;
        }
        // SAFETY: opens a process by number, and closes the handle it gave.
        unsafe {
            match OpenProcess(PROCESS_SYNCHRONIZE, false, writer) {
                Ok(process) => {
                    let ended = WaitForSingleObject(process, 0) == WAIT_OBJECT_0;
                    let _ = CloseHandle(process);
                    ended
                }
                // No process has that number. Any other error may just mean
                // that a camera app's sandbox can't look.
                Err(e) => e.code() == ERROR_INVALID_PARAMETER.to_hresult(),
            }
        }
    }

    /// Marks the webcam stream as idle (placeholder shown) and updates the
    /// phone name displayed on the placeholder card.
    pub fn set_idle(&self, phone_name: &str) {
        let h = self.header();
        let seq = h.seq.load(Ordering::Relaxed);
        let odd = if seq & 1 == 0 { seq.wrapping_add(1) } else { seq };
        h.seq.store(odd, Ordering::Release);
        #[cfg(target_os = "linux")]
        std::sync::atomic::fence(Ordering::AcqRel);
        self.store_phone_name(phone_name);
        h.active.store(0, Ordering::Release);
        h.seq.store(odd.wrapping_add(1), Ordering::Release);
    }

    /// Writes a decoded top-down BGRX frame into the shared mapping.
    /// If `width > MAX_WIDTH` or `height > MAX_HEIGHT`, scales down to fit
    /// `3840x2160`. Optionally mirrors horizontally when `mirror` is true.
    #[allow(unsafe_code)]
    pub fn write_frame(
        &self,
        phone_name: &str,
        width: u32,
        height: u32,
        timestamp_us: u64,
        bgrx: &[u8],
        mirror: bool,
    ) {
        if width == 0 || height == 0 || bgrx.len() < (width as usize) * (height as usize) * 4 {
            return;
        }
        let dst_w = width.min(MAX_WIDTH);
        let dst_h = height.min(MAX_HEIGHT);
        let dst_stride = dst_w * 4;
        let dst_len = (dst_stride as usize) * (dst_h as usize);

        let h = self.header();
        let seq = h.seq.load(Ordering::Relaxed);
        let odd = if seq & 1 == 0 { seq.wrapping_add(1) } else { seq };
        h.seq.store(odd, Ordering::Release);
        std::sync::atomic::fence(Ordering::AcqRel);

        self.store_phone_name(phone_name);
        h.width.store(dst_w, Ordering::Relaxed);
        h.height.store(dst_h, Ordering::Relaxed);
        h.stride.store(dst_stride, Ordering::Relaxed);
        h.timestamp_us.store(timestamp_us, Ordering::Relaxed);
        h.writer.store(std::process::id(), Ordering::Relaxed);

        // SAFETY: writer holds the seqlock (`seq` is odd) and writes at most
        // `MAX_FRAME_BYTES` into the payload region.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.payload_ptr(), dst_len) };
        if dst_w == width && dst_h == height && !mirror {
            dst.copy_from_slice(&bgrx[..dst_len]);
        } else {
            scale_or_mirror_bgrx(bgrx, width, height, dst, dst_w, dst_h, mirror);
        }

        h.active.store(1, Ordering::Release);
        h.seq.store(odd.wrapping_add(1), Ordering::Release);
    }

    /// Reads the latest frame into `out_bgrx` (`out_width * out_height * 4` bytes).
    /// Returns `(true, timestamp_us)` when a live frame was read, or
    /// `(false, 0)` when idle (in which case `out_bgrx` is filled with the
    /// placeholder frame). While the writer is busy, repeats the last complete
    /// live frame at the same output dimensions instead of flashing the idle card.
    pub fn read_bgrx(&self, out_width: u32, out_height: u32, out_bgrx: &mut [u8]) -> (bool, u64) {
        if let Some(timestamp_us) = self.read_live_bgrx(out_width, out_height, out_bgrx) {
            return (true, timestamp_us);
        }
        render_idle_bgrx(out_bgrx, out_width, out_height, &self.load_phone_name(), self.starting());
        (false, 0)
    }

    /// Drops the copy of the last live frame (and its buffer): the stream
    /// stopped, and whatever plays next must come from the writer.
    pub fn forget_last_frame(&self) {
        *self.last_read.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Returns a live frame's timestamp, including the last complete frame on
    /// writer contention. On `None`, the caller supplies its own idle frame
    /// and must not use the contents of `out_bgrx`.
    pub fn read_live_bgrx(&self, out_width: u32, out_height: u32, out_bgrx: &mut [u8]) -> Option<u64> {
        match self.read_live_bgrx_if_changed(out_width, out_height, None, out_bgrx) {
            LiveFrame::Frame(ts) => Some(ts),
            LiveFrame::Unchanged | LiveFrame::Idle => None,
        }
    }

    /// Reads a live frame into `out_bgrx` unless the stream is still live on
    /// the exact frame identified by `last_timestamp` at the same dimensions.
    ///
    /// Returns [`LiveFrame::Unchanged`] without copying into `out_bgrx` on a
    /// validated cache hit (or writer contention while the cached frame matches
    /// `last_timestamp`), [`LiveFrame::Frame`] when a frame was written to
    /// `out_bgrx`, and [`LiveFrame::Idle`] when the stream is idle.
    #[allow(unsafe_code)]
    pub fn read_live_bgrx_if_changed(
        &self,
        out_width: u32,
        out_height: u32,
        last_timestamp: Option<u64>,
        out_bgrx: &mut [u8],
    ) -> LiveFrame {
        let needed = (out_width as usize) * (out_height as usize) * 4;
        if out_bgrx.len() < needed || out_width == 0 || out_height == 0 {
            return LiveFrame::Idle;
        }
        let mut last_read = self.last_read.lock().unwrap_or_else(|e| e.into_inner());
        let h = self.header();
        if h.magic.load(Ordering::Acquire) == MAGIC {
            let mut contended = false;
            for _ in 0..3 {
                let seq1 = h.seq.load(Ordering::Acquire);
                if seq1 == 0 || (seq1 & 1) != 0 {
                    contended = true;
                    std::hint::spin_loop();
                    continue;
                }
                if h.active.load(Ordering::Acquire) != 1 {
                    break;
                }
                // The same frame as last time: skip the copy when the caller
                // already has it, otherwise copy from the cache instead of
                // converting again. Check the timestamp too, so a restarted
                // writer whose count happens to land on the cached one isn't
                // taken for the old frame.
                if let Some(cached) = last_read.as_ref()
                    && cached.seq == seq1
                    && cached.width == out_width
                    && cached.height == out_height
                    && cached.timestamp_us == h.timestamp_us.load(Ordering::Relaxed)
                    && {
                        std::sync::atomic::fence(Ordering::Acquire);
                        h.seq.load(Ordering::Acquire) == seq1
                    }
                {
                    if last_timestamp == Some(cached.timestamp_us) {
                        return LiveFrame::Unchanged;
                    }
                    out_bgrx[..needed].copy_from_slice(&cached.bgrx);
                    return LiveFrame::Frame(cached.timestamp_us);
                }
                let src_w = h.width.load(Ordering::Relaxed);
                let src_h = h.height.load(Ordering::Relaxed);
                let ts = h.timestamp_us.load(Ordering::Relaxed);
                let src_len = (src_w as usize).saturating_mul(src_h as usize).saturating_mul(4);
                if src_w > 0 && src_h > 0 && src_len <= MAX_FRAME_BYTES {
                    // SAFETY: `src_len <= MAX_FRAME_BYTES`; seqlock verifies consistency.
                    let src = unsafe { std::slice::from_raw_parts(self.payload_ptr(), src_len) };
                    if src_w == out_width && src_h == out_height {
                        out_bgrx[..needed].copy_from_slice(src);
                    } else {
                        fit_bgrx_aspect(src, src_w, src_h, &mut out_bgrx[..needed], out_width, out_height);
                    }
                    std::sync::atomic::fence(Ordering::Acquire);
                    let seq2 = h.seq.load(Ordering::Acquire);
                    if seq1 == seq2 {
                        let cached = last_read.get_or_insert_with(|| CachedLiveFrame {
                            seq: seq1,
                            width: out_width,
                            height: out_height,
                            timestamp_us: ts,
                            bgrx: Vec::new(),
                        });
                        cached.seq = seq1;
                        cached.width = out_width;
                        cached.height = out_height;
                        cached.timestamp_us = ts;
                        cached.bgrx.resize(needed, 0);
                        cached.bgrx.copy_from_slice(&out_bgrx[..needed]);
                        return LiveFrame::Frame(ts);
                    }
                    contended = true;
                }
            }
            if contended
                && h.active.load(Ordering::Acquire) == 1
                && let Some(cached) = last_read.as_ref()
                && cached.width == out_width
                && cached.height == out_height
            {
                if last_timestamp == Some(cached.timestamp_us) {
                    return LiveFrame::Unchanged;
                }
                out_bgrx[..needed].copy_from_slice(&cached.bgrx);
                return LiveFrame::Frame(cached.timestamp_us);
            }
        }
        *last_read = None;
        LiveFrame::Idle
    }
}

impl Drop for SharedFrameMapping {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: paired with `MapViewOfFile` and `CreateFileMappingW`.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
        #[cfg(unix)]
        // SAFETY: paired with `libc::mmap(TOTAL_MAPPING_BYTES)`. `self.fd` is closed by `OwnedFd::drop`.
        unsafe {
            let _ = libc::munmap(self.view, TOTAL_MAPPING_BYTES);
            let _ = &self.fd;
        }
    }
}

fn scale_or_mirror_bgrx(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
) {
    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return;
    }
    if sw == dw && sh == dh && mirror {
        let row_bytes = sw * 4;
        for (src_row, dst_row) in src[..sh * row_bytes]
            .chunks_exact(row_bytes)
            .zip(dst[..dh * row_bytes].chunks_exact_mut(row_bytes))
        {
            for (i, d_px) in dst_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let s_idx = row_bytes - (i + 1) * 4;
                d_px.copy_from_slice(&src_row[s_idx..s_idx + 4]);
            }
        }
        return;
    }
    for y in 0..dh {
        let sy = (y * sh / dh).min(sh - 1);
        let src_row = &src[sy * sw * 4..(sy + 1) * sw * 4];
        let dst_row = &mut dst[y * dw * 4..(y + 1) * dw * 4];
        for x in 0..dw {
            let sx = (x * sw / dw).min(sw - 1);
            let sx = if mirror { sw - 1 - sx } else { sx };
            dst_row[x * 4..x * 4 + 4].copy_from_slice(&src_row[sx * 4..sx * 4 + 4]);
        }
    }
}

/// Scales `src` (`src_w x src_h`) into `dst` (`dst_w x dst_h`) preserving aspect
/// ratio with dark pillarbox/letterbox bars when aspect ratios differ (e.g.
/// portrait phone camera in a 16:9 webcam frame).
pub fn fit_bgrx_aspect(src: &[u8], src_w: u32, src_h: u32, dst: &mut [u8], dst_w: u32, dst_h: u32) {
    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return;
    }
    // Fill background with dark neutral (#101216) when letterboxing/pillarboxing.
    let (fit_w, fit_h) = if sw * dh >= sh * dw {
        (dw, (dw * sh / sw).max(1).min(dh))
    } else {
        ((dh * sw / sh).max(1).min(dw), dh)
    };
    let off_x = (dw - fit_w) / 2;
    let off_y = (dh - fit_h) / 2;
    if off_x > 0 || off_y > 0 {
        for px in dst.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[0x16, 0x12, 0x10, 0xFF]);
        }
    }
    for y in 0..fit_h {
        let sy = (y * sh / fit_h).min(sh - 1);
        let src_row = &src[sy * sw * 4..(sy + 1) * sw * 4];
        let dst_row = &mut dst[(off_y + y) * dw * 4..(off_y + y + 1) * dw * 4];
        for x in 0..fit_w {
            let sx = (x * sw / fit_w).min(sw - 1);
            let dx = (off_x + x) * 4;
            dst_row[dx..dx + 4].copy_from_slice(&src_row[sx * 4..sx * 4 + 4]);
        }
    }
}

/// Fits packed BT.709 limited-range NV12 without converting through RGB. Chroma
/// samples move as UV pairs and the fitted rectangle stays aligned to 2x2 pixels.
pub fn fit_nv12_aspect(src: &[u8], sw: u32, sh: u32, dst: &mut [u8], dw: u32, dh: u32) -> bool {
    if sw > MAX_WIDTH || dw > MAX_WIDTH || sh > MAX_HEIGHT || dh > MAX_HEIGHT {
        return false;
    }
    if [sw, sh, dw, dh].iter().any(|n| *n == 0 || n % 2 != 0) {
        return false;
    }
    let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
    if src.len() < sw * sh * 3 / 2 || dst.len() < dw * dh * 3 / 2 {
        return false;
    }
    if (sw, sh) == (dw, dh) {
        dst[..dw * dh * 3 / 2].copy_from_slice(&src[..sw * sh * 3 / 2]);
        return true;
    }
    let (fw, fh) = if dw * sh <= dh * sw {
        (dw, ((sh * dw / sw) & !1).max(2))
    } else {
        (((sw * dh / sh) & !1).max(2), dh)
    };
    let (ox, oy) = (((dw - fw) / 2) & !1, ((dh - fh) / 2) & !1);
    dst[..dw * dh].fill(16);
    dst[dw * dh..dw * dh * 3 / 2].fill(128);
    for y in 0..fh {
        for x in 0..fw {
            dst[(y + oy) * dw + x + ox] = src[(y * sh / fh) * sw + x * sw / fw];
        }
    }
    for y in 0..fh / 2 {
        for x in 0..fw / 2 {
            let s = sw * sh + (y * (sh / 2) / (fh / 2)) * sw + (x * (sw / 2) / (fw / 2)) * 2;
            let d = dw * dh + (y + oy / 2) * dw + ox + x * 2;
            dst[d..d + 2].copy_from_slice(&src[s..s + 2]);
        }
    }
    true
}

/// Converts top-down BGRX (`width * height * 4`) to NV12 (`width * height * 3 / 2`,
/// BT.709 limited range).
pub fn bgrx_to_nv12(bgrx: &[u8], width: u32, height: u32, nv12: &mut [u8]) {
    let w = width as usize;
    let h = height as usize;
    let y_size = w * h;
    let total = y_size + (w * (h / 2));
    if bgrx.len() < w * h * 4 || nv12.len() < total {
        return;
    }
    let (y_plane, uv_plane) = nv12[..total].split_at_mut(y_size);
    for y in 0..h {
        let row = &bgrx[y * w * 4..(y + 1) * w * 4];
        let y_row = &mut y_plane[y * w..(y + 1) * w];
        for x in 0..w {
            let b = i32::from(row[x * 4]);
            let g = i32::from(row[x * 4 + 1]);
            let r = i32::from(row[x * 4 + 2]);
            let luma = ((47 * r + 157 * g + 16 * b + 128) >> 8) + 16;
            y_row[x] = luma.clamp(16, 235) as u8;
        }
        if y % 2 == 0 && (y / 2) * w < uv_plane.len() {
            let uv_row = &mut uv_plane[(y / 2) * w..((y / 2) + 1) * w];
            for x in (0..w).step_by(2) {
                let b = i32::from(row[x * 4]);
                let g = i32::from(row[x * 4 + 1]);
                let r = i32::from(row[x * 4 + 2]);
                let u = ((-26 * r - 87 * g + 112 * b + 128) >> 8) + 128;
                let v = ((112 * r - 102 * g - 10 * b + 128) >> 8) + 128;
                uv_row[x] = u.clamp(16, 240) as u8;
                if x + 1 < w {
                    uv_row[x + 1] = v.clamp(16, 240) as u8;
                }
            }
        }
    }
}

/// `name` in at most `room` bytes, ending in an ellipsis when it's cut.
fn shortened(name: &str, room: usize) -> std::borrow::Cow<'_, str> {
    const CUT: &str = "\u{2026}";
    if name.len() <= room {
        return name.into();
    }
    let kept = name.floor_char_boundary(room.saturating_sub(CUT.len()));
    format!("{}{CUT}", name[..kept].trim_end()).into()
}

const FIGTREE_TTF: &[u8] = include_bytes!("../../../assets/fonts/Figtree.ttf");

/// Honey primary (`docs/design/tokens.json`) and white ink for the NectarLink mark.
const MARK_BG_BGR: [u8; 3] = [0x00, 0x51, 0x8A];
const MARK_INK_BGR: [u8; 3] = [0xFF, 0xFF, 0xFF];
const MARK_HEXAGON: [(f32, f32); 6] =
    [(12.0, 2.5), (20.2, 7.25), (20.2, 16.75), (12.0, 21.5), (3.8, 16.75), (3.8, 7.25)];
const MARK_BAR: ((f32, f32), (f32, f32)) = ((9.0, 12.0), (15.0, 12.0));

struct CachedPlaceholderCard {
    width: u32,
    height: u32,
    phone_name: String,
    starting: bool,
    card_x: usize,
    card_y: usize,
    card_w: usize,
    card_h: usize,
    card_bgrx: Vec<u8>,
}

static PLACEHOLDER_CACHE: std::sync::Mutex<Option<CachedPlaceholderCard>> = std::sync::Mutex::new(None);

/// Renders a clean, calm placeholder frame with the NectarLink mark and
/// `"Start the webcam on <phone>"` in anti-aliased Figtree into `bgrx` (`width * height * 4`).
pub fn render_placeholder_bgrx(bgrx: &mut [u8], width: u32, height: u32, phone_name: &str) {
    render_idle_bgrx(bgrx, width, height, phone_name, false);
}

/// [`render_placeholder_bgrx`], or with `starting` the same picture saying
/// that the camera on the phone is being started.
pub fn render_idle_bgrx(bgrx: &mut [u8], width: u32, height: u32, phone_name: &str, starting: bool) {
    let w = width as usize;
    let h = height as usize;
    if bgrx.len() < w * h * 4 || w == 0 || h == 0 {
        return;
    }
    // Theme-neutral dark background (#111318 -> BGR 0x18, 0x13, 0x11)
    let bg_px = [0x18u8, 0x13, 0x11, 0xFF];
    for px in bgrx[..w * h * 4].as_chunks_mut::<4>().0 {
        px.copy_from_slice(&bg_px);
    }

    let trimmed = phone_name.trim();
    if let Ok(mut guard) = PLACEHOLDER_CACHE.lock() {
        let hit = guard.as_ref().is_some_and(|c| {
            c.width == width && c.height == height && c.phone_name == trimmed && c.starting == starting
        });
        if !hit {
            *guard = Some(build_placeholder_card(width, height, trimmed, starting));
        }
        if let Some(cached) = guard.as_ref() {
            blit_card(bgrx, w, h, cached);
            return;
        }
    }

    let card = build_placeholder_card(width, height, trimmed, starting);
    blit_card(bgrx, w, h, &card);
}

fn blit_card(bgrx: &mut [u8], w: usize, h: usize, card: &CachedPlaceholderCard) {
    let max_rows = card.card_h.min(h.saturating_sub(card.card_y));
    let max_cols = card.card_w.min(w.saturating_sub(card.card_x));
    for row in 0..max_rows {
        let dst_off = ((card.card_y + row) * w + card.card_x) * 4;
        let src_off = row * card.card_w * 4;
        bgrx[dst_off..dst_off + max_cols * 4]
            .copy_from_slice(&card.card_bgrx[src_off..src_off + max_cols * 4]);
    }
}

/// The idle picture's two lines. `name` is empty when there's none to write.
fn idle_lines(name: &str, starting: bool) -> (String, &'static str) {
    let headline = match (starting, name) {
        (false, "") => "Start the webcam on your phone".to_owned(),
        (false, name) => format!("Start the webcam on {name}"),
        (true, "") => "Starting your phone's camera".to_owned(),
        (true, name) => format!("Starting the camera on {name}"),
    };
    (headline, if starting { "Your phone may ask first" } else { "NectarLink Camera" })
}

fn build_placeholder_card(
    width: u32,
    height: u32,
    phone_name: &str,
    starting: bool,
) -> CachedPlaceholderCard {
    let w = width as usize;
    let h = height as usize;
    let scale = (h as f32 / 720.0).clamp(0.45, 1.6);

    let font = TrueTypeFont::parse(FIGTREE_TTF);
    // A name in letters the font doesn't have would be a row of empty boxes.
    let written = if font.as_ref().is_some_and(|f| f.can_write(phone_name)) { phone_name } else { "" };
    let (headline, caption) = idle_lines(written, starting);

    let head_px = (22.0 * scale).clamp(12.0, 38.0);
    let cap_px = (14.0 * scale).clamp(10.0, 24.0);
    let head_w = font.as_ref().map_or(260, |f| f.measure_text(&headline, head_px));
    let cap_w = font.as_ref().map_or(140, |f| f.measure_text(caption, cap_px));

    let pad_x = (44.0 * scale).round() as usize;
    let min_card_w = (360.0 * scale).round() as usize;
    let card_w = (head_w.max(cap_w) + pad_x * 2).max(min_card_w).min(w.saturating_sub(16).max(1));
    let most = h.saturating_sub(16).max(1);
    let card_h = ((208.0 * scale).round() as usize).clamp(96.min(most), most);
    let card_x = (w - card_w) / 2;
    let card_y = (h - card_h) / 2;

    let mut card_bgrx = vec![0u8; card_w * card_h * 4];
    let bg_bgr = [0x18u8, 0x13, 0x11];
    let surface_bgr = [0x23u8, 0x1C, 0x19]; // #191C23
    let border_bgr = [0x36u8, 0x2C, 0x27]; // #272C36
    let radius = (20.0 * scale).clamp(8.0, 32.0);

    draw_rounded_card(&mut card_bgrx, card_w, card_h, radius, bg_bgr, surface_bgr, border_bgr);

    let mark_size = ((52.0 * scale).round() as usize).clamp(24, 88).min(card_h / 2);
    let mark_x = card_w.saturating_sub(mark_size) / 2;
    let total_content_h = mark_size
        + (18.0 * scale).round() as usize
        + head_px.round() as usize
        + (8.0 * scale).round() as usize
        + cap_px.round() as usize;
    let mark_y = card_h.saturating_sub(total_content_h) / 2;
    blend_mark(&mut card_bgrx, card_w, card_h, mark_x, mark_y, mark_size);

    if let Some(font) = font.as_ref() {
        let head_baseline =
            mark_y + mark_size + (16.0 * scale).round() as usize + (head_px * 0.82).round() as usize;
        // Primary ink (#F2F0EC -> BGR 0xEC, 0xF0, 0xF2)
        font.draw_text_centered(
            &mut card_bgrx,
            card_w,
            card_h,
            head_baseline as f32,
            head_px,
            &headline,
            [0xEC, 0xF0, 0xF2],
        );

        let cap_baseline = head_baseline + (10.0 * scale).round() as usize + (cap_px * 0.85).round() as usize;
        // Secondary muted ink (#9399A6 -> BGR 0xA6, 0x99, 0x93)
        font.draw_text_centered(
            &mut card_bgrx,
            card_w,
            card_h,
            cap_baseline as f32,
            cap_px,
            caption,
            [0xA6, 0x99, 0x93],
        );
    }

    CachedPlaceholderCard {
        width,
        height,
        phone_name: phone_name.to_owned(),
        starting,
        card_x,
        card_y,
        card_w,
        card_h,
        card_bgrx,
    }
}

fn draw_rounded_card(
    bgrx: &mut [u8],
    w: usize,
    h: usize,
    radius: f32,
    outside_bgr: [u8; 3],
    fill_bgr: [u8; 3],
    border_bgr: [u8; 3],
) {
    let wf = w as f32;
    let hf = h as f32;
    let r = radius.min(wf * 0.5).min(hf * 0.5);
    for py in 0..h {
        for px in 0..w {
            let x = px as f32 + 0.5;
            let y = py as f32 + 0.5;
            let cx = x.clamp(r, wf - r);
            let cy = y.clamp(r, hf - r);
            let dist = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
            let fill_alpha = (0.5 - dist).clamp(0.0, 1.0);
            let inner_alpha = (-0.6 - dist).clamp(0.0, 1.0);
            let mut rgb = [0f32; 3];
            for c in 0..3 {
                let card_c = border_bgr[c] as f32 * (1.0 - inner_alpha) + fill_bgr[c] as f32 * inner_alpha;
                rgb[c] = outside_bgr[c] as f32 * (1.0 - fill_alpha) + card_c * fill_alpha;
            }
            let idx = (py * w + px) * 4;
            bgrx[idx] = rgb[0].round() as u8;
            bgrx[idx + 1] = rgb[1].round() as u8;
            bgrx[idx + 2] = rgb[2].round() as u8;
            bgrx[idx + 3] = 0xFF;
        }
    }
}

fn blend_mark(bgrx: &mut [u8], w: usize, h: usize, ox: usize, oy: usize, size: usize) {
    const SS: usize = 4;
    let s = size as f32;
    let radius = s * 0.28;
    let glyph = s * 0.62;
    let scale = glyph / 24.0;
    let offset = (s - glyph) / 2.0;
    let stroke = (1.8 * scale).max(1.4);
    let hex: Vec<(f32, f32)> =
        MARK_HEXAGON.iter().map(|&(x, y)| (offset + x * scale, offset + y * scale)).collect();
    let bar = (
        (offset + MARK_BAR.0.0 * scale, offset + MARK_BAR.0.1 * scale),
        (offset + MARK_BAR.1.0 * scale, offset + MARK_BAR.1.1 * scale),
    );

    for py in 0..size {
        let dy = oy + py;
        if dy >= h {
            break;
        }
        for px in 0..size {
            let dx = ox + px;
            if dx >= w {
                break;
            }
            let (mut tile, mut ink) = (0usize, 0usize);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f32 + (sx as f32 + 0.5) / SS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                    let cx = x.clamp(radius, s - radius);
                    let cy = y.clamp(radius, s - radius);
                    if (x - cx).powi(2) + (y - cy).powi(2) > radius * radius {
                        continue;
                    }
                    tile += 1;
                    let on_hex = (0..hex.len())
                        .any(|i| dist_to_segment((x, y), hex[i], hex[(i + 1) % hex.len()]) <= stroke / 2.0);
                    if on_hex || dist_to_segment((x, y), bar.0, bar.1) <= stroke / 2.0 {
                        ink += 1;
                    }
                }
            }
            if tile == 0 {
                continue;
            }
            let t = ink as f32 / tile as f32;
            let alpha = tile as f32 / (SS * SS) as f32;
            let idx = (dy * w + dx) * 4;
            for c in 0..3 {
                let mark_c = MARK_BG_BGR[c] as f32 * (1.0 - t) + MARK_INK_BGR[c] as f32 * t;
                bgrx[idx + c] = (bgrx[idx + c] as f32 * (1.0 - alpha) + mark_c * alpha).round() as u8;
            }
        }
    }
}

fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) };
    let (qx, qy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
}

/// The bundled Figtree font, laid out and drawn with `ab_glyph`.
struct TrueTypeFont {
    font: FontRef<'static>,
}

impl TrueTypeFont {
    fn parse(data: &'static [u8]) -> Option<Self> {
        FontRef::try_from_slice(data).ok().map(|font| Self { font })
    }

    /// Each glyph of `text` at `px_size` with its pen position (no wrapping),
    /// and the line's width.
    fn layout(&self, text: &str, px_size: f32) -> (Vec<(GlyphId, f32)>, f32) {
        let font = self.font.as_scaled(PxScale::from(px_size));
        let mut pen = 0.0;
        let mut previous = None;
        let mut glyphs = Vec::with_capacity(text.len());
        for ch in text.chars() {
            let id = font.glyph_id(ch);
            if let Some(previous) = previous {
                pen += font.kern(previous, id);
            }
            glyphs.push((id, pen));
            pen += font.h_advance(id);
            previous = Some(id);
        }
        (glyphs, pen)
    }

    /// Whether the font has a glyph for every letter of `text`.
    fn can_write(&self, text: &str) -> bool {
        text.chars().all(|ch| ch.is_whitespace() || self.font.glyph_id(ch) != GlyphId(0))
    }

    fn measure_text(&self, text: &str, px_size: f32) -> usize {
        self.layout(text, px_size).1.ceil() as usize
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_centered(
        &self,
        bgrx: &mut [u8],
        w: usize,
        h: usize,
        baseline_y: f32,
        px_size: f32,
        text: &str,
        ink_bgr: [u8; 3],
    ) {
        let (glyphs, width) = self.layout(text, px_size);
        let left = ((w as f32 - width) * 0.5).max(0.0);
        for (id, x) in glyphs {
            let glyph = id.with_scale_and_position(PxScale::from(px_size), point(left + x, baseline_y));
            let Some(outlined) = self.font.outline_glyph(glyph) else { continue };
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i64 + i64::from(gx);
                let py = bounds.min.y as i64 + i64::from(gy);
                if px < 0 || py < 0 || px as usize >= w || py as usize >= h {
                    return;
                }
                let alpha = coverage.clamp(0.0, 1.0);
                let idx = (py as usize * w + px as usize) * 4;
                for c in 0..3 {
                    bgrx[idx + c] = (f32::from(bgrx[idx + c]) * (1.0 - alpha) + f32::from(ink_bgr[c]) * alpha)
                        .round() as u8;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nv12_fit_preserves_uv_pairs_and_neutral_letterbox() {
        let mut src = vec![90; 160 * 120 * 3 / 2];
        for pair in src[160 * 120..].as_chunks_mut::<2>().0 {
            pair.copy_from_slice(&[32, 224]);
        }
        let mut dst = vec![0; 320 * 180 * 3 / 2];
        assert!(fit_nv12_aspect(&src, 160, 120, &mut dst, 320, 180));
        assert_eq!(dst[0], 16);
        assert_eq!(dst[40], 90);
        let uv = 320 * 180;
        assert_eq!(&dst[uv..uv + 2], &[128, 128]);
        assert_eq!(&dst[uv + 40..uv + 42], &[32, 224]);
        assert!(!fit_nv12_aspect(&src, 161, 120, &mut dst, 320, 180));
        assert!(!fit_nv12_aspect(&src, u32::MAX, u32::MAX, &mut dst, 320, 180));
    }

    #[test]
    fn a_busy_writer_keeps_the_last_complete_live_frame() {
        let name = format!(r"Local\NectarlinkVcamReadCache_{}_busy", std::process::id());
        let mapping = SharedFrameMapping::open_or_create(&name).unwrap();
        let first = vec![42u8; 160 * 120 * 4];
        let second = vec![99u8; 160 * 120 * 4];
        let mut output = vec![0u8; first.len()];
        mapping.write_frame("Pixel", 160, 120, 123, &first, false);
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (true, 123));
        assert_eq!(output, first);

        // Deterministically hold the writer in the middle of its next update.
        let seq = mapping.header().seq.load(Ordering::Acquire);
        mapping.header().seq.store(seq + 1, Ordering::Release);
        output.fill(0);
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (true, 123));
        assert_eq!(output, first, "writer contention must not flash the idle card");

        mapping.write_frame("Pixel", 160, 120, 456, &second, false);
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (true, 456));
        assert_eq!(output, second);

        mapping.set_idle("Pixel");
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (false, 0));
        assert_ne!(output, second, "an explicit stop must still show the idle card");

        mapping.header().active.store(1, Ordering::Release);
        let seq = mapping.header().seq.load(Ordering::Acquire);
        mapping.header().seq.store(seq + 1, Ordering::Release);
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (false, 0));
        assert_ne!(output, second, "an idle transition must clear the cached live frame");
    }

    #[test]
    fn a_restarted_writer_is_never_shown_the_old_cached_frame() {
        let name = format!(r"Local\NectarlinkVcamReadCache_{}_restart", std::process::id());
        let mapping = SharedFrameMapping::open_or_create(&name).unwrap();
        let old = vec![42u8; 160 * 120 * 4];
        let new = vec![99u8; 160 * 120 * 4];
        let mut output = vec![0u8; old.len()];
        mapping.write_frame("Pixel", 160, 120, 100, &old, false);
        let seq = mapping.header().seq.load(Ordering::Acquire);
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (true, 100));

        // A new writer whose frame count lands where the old one was, with no idle
        // moment in between for the reader to see.
        mapping.write_frame("Pixel", 160, 120, 200, &new, false);
        mapping.header().seq.store(seq, Ordering::Release);
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (true, 200));
        assert_eq!(output, new);

        // A stopped stream forgets the frame: a busy writer then shows the idle card.
        mapping.forget_last_frame();
        mapping.header().seq.store(seq + 1, Ordering::Release);
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (false, 0));
        assert_ne!(output, new);
    }

    #[test]
    fn busy_reads_do_not_reuse_a_frame_at_different_dimensions() {
        let name = format!(r"Local\NectarlinkVcamReadCache_{}_resize", std::process::id());
        let mapping = SharedFrameMapping::open_or_create(&name).unwrap();
        mapping.write_frame("Pixel", 160, 120, 123, &vec![42u8; 160 * 120 * 4], false);
        let mut output = vec![0u8; 160 * 120 * 4];
        assert_eq!(mapping.read_bgrx(160, 120, &mut output), (true, 123));
        let seq = mapping.header().seq.load(Ordering::Acquire);
        mapping.header().seq.store(seq + 1, Ordering::Release);
        assert_eq!(mapping.read_bgrx(120, 160, &mut output), (false, 0));
    }

    #[test]
    fn unchanged_live_reads_skip_copy_and_distinguish_idle_restart_contention_and_resize() {
        let name = format!(r"Local\NectarlinkVcamReadCache_{}_unchanged", std::process::id());
        let mapping = SharedFrameMapping::open_or_create(&name).unwrap();
        let first = vec![42u8; 160 * 120 * 4];
        let second = vec![99u8; 160 * 120 * 4];
        let mut output = vec![0u8; first.len()];

        // Initial frame populates output and cache.
        mapping.write_frame("Pixel", 160, 120, 100, &first, false);
        let first_seq = mapping.header().seq.load(Ordering::Acquire);
        assert_eq!(mapping.read_live_bgrx_if_changed(160, 120, None, &mut output), LiveFrame::Frame(100));
        assert_eq!(output, first);

        // Validated unchanged cache hit skips copying into `output`.
        output.fill(0x55);
        assert_eq!(mapping.read_live_bgrx_if_changed(160, 120, Some(100), &mut output), LiveFrame::Unchanged);
        assert!(output.iter().all(|&b| b == 0x55), "unchanged hit must not rewrite output");

        // Writer contention while matching last_timestamp stays Unchanged without copying,
        // while a caller with `None` (e.g. after reopen) still gets the cached frame.
        mapping.header().seq.store(first_seq + 1, Ordering::Release);
        assert_eq!(mapping.read_live_bgrx_if_changed(160, 120, Some(100), &mut output), LiveFrame::Unchanged);
        assert!(output.iter().all(|&b| b == 0x55));
        assert_eq!(mapping.read_live_bgrx_if_changed(160, 120, None, &mut output), LiveFrame::Frame(100));
        assert_eq!(output, first);

        // Restarted writer landing on the same seq with a new timestamp delivers the new frame.
        mapping.write_frame("Pixel", 160, 120, 200, &second, false);
        mapping.header().seq.store(first_seq, Ordering::Release);
        assert_eq!(
            mapping.read_live_bgrx_if_changed(160, 120, Some(100), &mut output),
            LiveFrame::Frame(200)
        );
        assert_eq!(output, second);

        // Resizing output dimensions must re-render even for the same timestamp.
        let mut resized = vec![0x77u8; 120 * 160 * 4];
        assert_eq!(
            mapping.read_live_bgrx_if_changed(120, 160, Some(200), &mut resized),
            LiveFrame::Frame(200)
        );
        assert!(!resized.iter().all(|&b| b == 0x77));

        // Explicit idle is distinguished from Unchanged.
        mapping.set_idle("Pixel");
        assert_eq!(mapping.read_live_bgrx_if_changed(120, 160, Some(200), &mut resized), LiveFrame::Idle);

        #[cfg(unix)]
        let _ = std::fs::remove_file(unix_shm_path(&name));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_reader_skips_idle_rendering_and_waits_for_a_complete_name() {
        let name = format!("nectarlink_vcam_linux_idle_test_{}", std::process::id());
        let mapping = SharedFrameMapping::open_or_create(&name).unwrap();
        let (width, height) = (160, 120);
        let live = vec![42; (width * height * 4) as usize];
        let mut output = vec![0; live.len()];
        mapping.write_frame("Phone A", width, height, 123, &live, false);
        assert_eq!(mapping.read_live_bgrx(width, height, &mut output), Some(123));

        let h = mapping.header();
        let seq = h.seq.load(Ordering::Acquire);
        h.seq.store(seq + 1, Ordering::Release);
        mapping.store_phone_name("Unfinished");
        assert_eq!(mapping.try_load_phone_name(), None);
        output.fill(0);
        assert_eq!(mapping.read_live_bgrx(width, height, &mut output), Some(123));
        assert_eq!(output, live, "writer contention must keep the last complete live frame");

        mapping.set_idle("Phone B");
        assert_eq!(mapping.try_load_phone_name().as_deref(), Some("Phone B"));
        assert_eq!(mapping.read_live_bgrx(width, height, &mut output), None);
        assert_eq!(output, live, "the caller handles idle frames without rendering BGRX");
        std::fs::remove_file(unix_shm_path(&name)).unwrap();
    }

    #[test]
    fn the_camera_always_gets_a_mapping_and_the_app_finds_it() {
        // Use a private mapping so this test cannot overwrite an active webcam.
        let name = format!(r"Local\NectarlinkVcamMappingTest_{}", std::process::id());
        let camera = SharedFrameMapping::for_camera(&name).unwrap();
        camera.set_idle("Pixel 9");
        let app = SharedFrameMapping::open_existing(&name).unwrap();
        assert_eq!(app.load_phone_name(), "Pixel 9");
    }

    #[cfg(windows)]
    #[test]
    #[allow(unsafe_code)]
    fn a_camera_channel_opens_only_to_its_owner_the_camera_service_and_the_system() {
        use windows::{
            Win32::{
                Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree},
                Security::{
                    Authorization::{
                        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo,
                        SDDL_REVISION_1, SE_KERNEL_OBJECT,
                    },
                    DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
                },
            },
            core::PWSTR,
        };
        // An account other than the one running the test.
        let owner = "S-1-5-21-1000-2000-3000-1001";
        let mut random = [0x5au8; 16];
        random[..4].copy_from_slice(&std::process::id().to_le_bytes());
        let channel = CameraChannel::with_random_secret(owner, random).unwrap();
        let mapping = SharedFrameMapping::for_channel(&channel).unwrap();

        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the mapping's handle was created with full access; `sd` is freed below.
        let status = unsafe {
            GetSecurityInfo(
                mapping.handle,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                Some(&mut sd),
            )
        };
        assert_eq!(status, ERROR_SUCCESS);
        let mut text = PWSTR::null();
        // SAFETY: `sd` is a valid descriptor; `text` is freed below.
        unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                None,
            )
        }
        .unwrap();
        // SAFETY: a NUL-terminated string from the call above.
        let sddl = unsafe { text.to_string() }.unwrap();
        // SAFETY: both were allocated with LocalAlloc by the calls above.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(text.0.cast())));
            let _ = LocalFree(Some(HLOCAL(sd.0)));
        }

        // Windows writes the rights back as specific ones, so compare trustees.
        assert!(sddl.starts_with("D:P("), "{sddl}");
        let trustees: Vec<&str> = sddl
            .split('(')
            .skip(1)
            .map(|ace| ace.trim_end_matches(')').rsplit(';').next().unwrap_or_default())
            .collect();
        assert_eq!(trustees, ["SY", "LS", owner], "{sddl}");

        // The account running the test isn't the owner, so it can't join.
        assert!(SharedFrameMapping::open_existing(&channel.frame_name()).is_err());
        assert!(SharedFrameMapping::open_existing(&channel.local_frame_name()).is_err());
    }

    #[test]
    fn opening_a_missing_mapping_fails() {
        let name = format!(r"Local\NectarlinkVcamMissing_{}", std::process::id());
        assert!(SharedFrameMapping::open_existing(&name).is_err());
    }

    #[test]
    fn the_card_fits_any_frame_and_names_only_a_phone_it_can_write() {
        for height in [2, 16, 17, 40, 96, 111, 112, 113, 480] {
            let mut frame = vec![0u8; 320 * height as usize * 4];
            render_placeholder_bgrx(&mut frame, 320, height, "Pixel 9");
        }
        let font = TrueTypeFont::parse(FIGTREE_TTF).unwrap();
        assert!(font.can_write("Bee's Pixel 9\u{2026}"));
        assert!(!font.can_write("\u{0422}\u{0435}\u{043b}\u{0435}\u{0444}\u{043e}\u{043d}"));
        assert!(!font.can_write("\u{624b}\u{673a}"));
        // Said without the name rather than with empty boxes.
        let nameless = build_placeholder_card(1280, 720, "", false).card_bgrx;
        assert_eq!(build_placeholder_card(1280, 720, "\u{624b}\u{673a}", false).card_bgrx, nameless);
        assert_ne!(build_placeholder_card(1280, 720, "Pixel 9", false).card_bgrx, nameless);
    }

    #[test]
    fn the_idle_picture_says_when_the_camera_is_starting() {
        assert_eq!(idle_lines("Pixel 9", false).0, "Start the webcam on Pixel 9");
        assert_eq!(idle_lines("", false).0, "Start the webcam on your phone");
        assert_eq!(idle_lines("Pixel 9", true).0, "Starting the camera on Pixel 9");
        assert_eq!(idle_lines("", true).0, "Starting your phone's camera");

        let name = format!(r"Local\NectarlinkVcamStarting_{}", std::process::id());
        let app = SharedFrameMapping::open_or_create(&name).unwrap();
        let camera = SharedFrameMapping::open_existing(&name).unwrap();
        let (width, height) = (320, 180);
        let picture = |starting| {
            let mut bgrx = vec![0u8; (width * height * 4) as usize];
            render_idle_bgrx(&mut bgrx, width, height, "Pixel 9", starting);
            bgrx
        };
        let mut shown = vec![0u8; (width * height * 4) as usize];
        app.set_idle("Pixel 9");
        assert_eq!(camera.read_bgrx(width, height, &mut shown), (false, 0));
        assert_eq!(shown, picture(false));
        app.set_starting(true);
        assert_eq!(camera.read_bgrx(width, height, &mut shown), (false, 0));
        assert_eq!(shown, picture(true));
        assert_ne!(shown, picture(false));
        #[cfg(unix)]
        let _ = std::fs::remove_file(unix_shm_path(&name));
    }

    /// An app and a camera of different versions share this memory: a camera
    /// app can keep the old DLL loaded over an update.
    #[test]
    fn older_apps_and_cameras_share_the_header() {
        use std::mem::offset_of;
        // Where 0.1.7 has them.
        assert_eq!(offset_of!(SharedHeader, magic), 0);
        assert_eq!(offset_of!(SharedHeader, version), 4);
        assert_eq!(offset_of!(SharedHeader, seq), 8);
        assert_eq!(offset_of!(SharedHeader, active), 16);
        assert_eq!(offset_of!(SharedHeader, width), 20);
        assert_eq!(offset_of!(SharedHeader, height), 24);
        assert_eq!(offset_of!(SharedHeader, stride), 28);
        assert_eq!(offset_of!(SharedHeader, _pad), 32);
        assert_eq!(offset_of!(SharedHeader, timestamp_us), 40);
        assert_eq!(offset_of!(SharedHeader, phone_name), 48);
        // The new fields come after all of it, inside the same 128 bytes.
        assert_eq!(offset_of!(SharedHeader, starting), 72);
        assert_eq!(offset_of!(SharedHeader, writer), 76);

        let name = format!(r"Local\NectarlinkVcamOldHeader_{}", std::process::id());
        let mapping = SharedFrameMapping::open_or_create(&name).unwrap();
        // An older app writes frames and names, never this: it reads as off.
        mapping.write_frame("A name of twenty-four by", 160, 120, 7, &vec![9u8; 160 * 120 * 4], false);
        mapping.set_idle("A name of twenty-four by");
        assert!(!mapping.starting());
        // An older camera reads the same name and frames whatever this says.
        mapping.set_starting(true);
        assert_eq!(mapping.load_phone_name(), "A name of twenty-four by");
        let mut output = vec![0u8; 160 * 120 * 4];
        assert_eq!(mapping.read_live_bgrx(160, 120, &mut output), None);
        mapping.write_frame("Pixel", 160, 120, 8, &vec![9u8; 160 * 120 * 4], false);
        assert_eq!(mapping.read_live_bgrx(160, 120, &mut output), Some(8));
        mapping.set_starting(false);
        assert!(!mapping.starting());
        #[cfg(unix)]
        let _ = std::fs::remove_file(unix_shm_path(&name));
    }

    #[cfg(windows)]
    #[test]
    fn a_camera_can_tell_that_the_app_is_gone() {
        let name = format!(r"Local\NectarlinkVcamWriter_{}", std::process::id());
        let mapping = SharedFrameMapping::open_or_create(&name).unwrap();
        assert!(!mapping.writer_is_gone(), "an older app says nothing");
        mapping.write_frame("Pixel", 16, 16, 1, &[9u8; 16 * 16 * 4], false);
        assert!(!mapping.writer_is_gone(), "this process runs");
        let mut ended = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        ended.wait().unwrap();
        mapping.header().writer.store(ended.id(), Ordering::Relaxed);
        assert!(mapping.writer_is_gone());
    }

    #[test]
    fn a_long_name_says_that_its_cut() {
        assert_eq!(shortened("Pixel 9", 24), "Pixel 9");
        let long = shortened("Bee's very long phone name", 24);
        assert_eq!(long, "Bee's very long phone\u{2026}");
        assert!(long.len() <= 24);
        let cyrillic = shortened(
            "\u{0422}\u{0435}\u{043b}\u{0435}\u{0444}\u{043e}\u{043d} \u{0411}\u{0438}\u{0438}!",
            20,
        );
        assert!(cyrillic.len() <= 20 && cyrillic.ends_with('\u{2026}'), "{cyrillic}");
    }

    #[test]
    fn placeholder_renders_mark_and_antialiased_figtree_text() {
        let (w, h) = (1280u32, 720u32);
        let mut frame = vec![0u8; (w * h * 4) as usize];
        render_placeholder_bgrx(&mut frame, w, h, "Pixel 9");
        // Corner pixel is dark neutral background (#111318 -> BGR 0x18, 0x13, 0x11).
        assert_eq!(&frame[0..4], &[0x18, 0x13, 0x11, 0xFF]);
        // Center card contains the honey mark (#8A5100 -> BGR 0x00, 0x51, 0x8A) and anti-aliased text.
        let has_honey_mark = frame
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] == 0x00 && px[1] == 0x51 && px[2] == 0x8A && px[3] == 0xFF);
        assert!(has_honey_mark, "placeholder should include the NectarLink honey mark");
        let has_text_ink =
            frame.as_chunks::<4>().0.iter().any(|px| px[0] > 0xD0 && px[1] > 0xD0 && px[2] > 0xD0);
        assert!(has_text_ink, "placeholder should include bright headline text ink");
    }

    #[test]
    fn supports_4k_uhd_frame_dimensions_and_mapping_v2() {
        assert_eq!(MAX_WIDTH, 3840);
        assert_eq!(MAX_HEIGHT, 2160);
        assert_eq!(MAX_FRAME_BYTES, 3840 * 2160 * 4);
        assert!(DEFAULT_MAPPING_NAME.ends_with("_v2"));
        assert!(LOCAL_MAPPING_NAME.ends_with("_v2"));
    }

    #[cfg(unix)]
    #[test]
    #[allow(unsafe_code)]
    fn unix_shm_enforces_owner_only_permissions_and_uid_scope() {
        use std::os::unix::fs::MetadataExt;
        let name = format!(r"Local\NectarlinkVcamPermTest_{}", std::process::id());
        let path = unix_shm_path(&name);
        let uid = unsafe { libc::geteuid() };
        assert!(
            path.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with(&format!("nectarlink_shm_{uid}_")))
        );
        let _mapping = SharedFrameMapping::open_or_create(&name).expect("create mapping");
        let meta = std::fs::symlink_metadata(&path).expect("shm file metadata");
        assert_eq!(meta.uid(), uid);
        assert_eq!(meta.mode() & 0o777, 0o600);
        let _ = std::fs::remove_file(&path);
    }
}
