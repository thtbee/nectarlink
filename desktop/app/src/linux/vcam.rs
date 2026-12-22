// SPDX-License-Identifier: GPL-3.0-or-later
//! Linux Virtual Camera (`v4l2loopback`) discovery, registration, and
//! shared-memory-to-V4L2 YUYV frame output for `"NectarLink Webcam"`.

#![allow(unsafe_code)]

use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use nectarlink_vcam::{
    DEFAULT_MAPPING_NAME, LOCAL_MAPPING_NAME, MAX_HEIGHT, MAX_WIDTH, SharedFrameMapping,
    render_placeholder_bgrx, shm::LiveFrame,
};

use crate::i18n::tr;

pub const FRIENDLY_NAME: &str = "NectarLink Webcam";
pub const REGISTER_ARG: &str = "--register-vcam";
pub const UNREGISTER_ARG: &str = "--unregister-vcam";

/// What both root scripts start with: `$1` is the camera's name, and
/// `find_camera` prints its device, if there is one.
macro_rules! camera_script {
    ($body:literal) => {
        concat!(
            r#"label="$1"
load_conf=/etc/modules-load.d/nectarlink-vcam.conf
options_conf=/etc/modprobe.d/nectarlink-vcam.conf
find_camera() {
    for dir in /sys/class/video4linux/video*; do
        if [ "$(cat "$dir/name" 2>/dev/null)" = "$label" ]; then
            echo "/dev/${dir##*/}"
            return 0
        fi
    done
    return 1
}
"#,
            $body
        )
    };
}

/// Adds the camera now and at every start. A module another app loaded stays
/// as it is: the camera is added beside that app's, or waits for a restart.
const SET_UP_SCRIPT: &str = camera_script!(
    r#"put() {
    rm -f -- "$1.new"
    printf '%s\n' "$2" >"$1.new"
    chmod 0644 "$1.new"
    mv -f -- "$1.new" "$1"
}
mkdir -p /etc/modules-load.d /etc/modprobe.d
put "$load_conf" v4l2loopback
put "$options_conf" "options v4l2loopback exclusive_caps=1 card_label=\"$label\""
if find_camera >/dev/null; then exit 0; fi
if [ -d /sys/module/v4l2loopback ]; then
    if command -v v4l2loopback-ctl >/dev/null 2>&1; then
        v4l2loopback-ctl add -n "$label" -x 1 >/dev/null 2>&1 || true
    fi
else
    modprobe v4l2loopback exclusive_caps=1 "card_label=$label" || exit 4
fi
for _ in 1 2 3 4 5 6 7 8 9 10; do
    if find_camera >/dev/null; then exit 0; fi
    sleep 0.2
done
exit 3
"#
);

/// Takes the camera away again, and the module only when no other app's
/// camera uses it.
const REMOVE_SCRIPT: &str = camera_script!(
    r#"rm -f -- "$load_conf" "$options_conf"
device="$(find_camera)" || exit 0
if command -v v4l2loopback-ctl >/dev/null 2>&1 && v4l2loopback-ctl delete "$device" >/dev/null 2>&1; then
    exit 0
fi
for dir in /sys/devices/virtual/video4linux/video*; do
    if [ -e "$dir" ] && [ "/dev/${dir##*/}" != "$device" ]; then exit 3; fi
done
modprobe -r v4l2loopback
"#
);

/// The scripts' answer when only a restart finishes it: another app's camera
/// keeps the module as it is.
const NEEDS_RESTART: i32 = 3;
/// The module couldn't be loaded.
const NO_MODULE: i32 = 4;

/// What the last set-up or removal left to say in Settings.
static SETUP_STATUS: Mutex<Option<String>> = Mutex::new(None);

const V4L2_BUF_TYPE_VIDEO_OUTPUT: u32 = 2;
const V4L2_PIX_FMT_YUYV: u32 = 0x5659_5559; // 'Y' 'U' 'Y' 'V'
const V4L2_FIELD_NONE: u32 = 1;
const V4L2_COLORSPACE_SMPTE170M: u32 = 1;
/// `_IOWR('V', 4, struct v4l2_format)` where `sizeof(struct v4l2_format) == 208` (`0xD0`).
const VIDIOC_G_FMT: libc::c_ulong = 0xC0D0_5604;
/// `_IOWR('V', 5, struct v4l2_format)`.
const VIDIOC_S_FMT: libc::c_ulong = 0xC0D0_5605;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct V4l2PixFormat {
    width: u32,
    height: u32,
    pixelformat: u32,
    field: u32,
    bytesperline: u32,
    sizeimage: u32,
    colorspace: u32,
    priv_: u32,
    flags: u32,
    ycbcr_enc: u32,
    quantization: u32,
    xfer_func: u32,
}

#[repr(C)]
struct V4l2Format {
    type_: u32,
    _pad: u32,
    pix: V4l2PixFormat,
    _rest: [u8; 200 - std::mem::size_of::<V4l2PixFormat>()],
}

/// The loopback device to feed: ours, or one with the module's own default
/// name. Never one another app named for itself (OBS), nor a real webcam.
pub fn find_v4l2loopback_device() -> Option<PathBuf> {
    find_v4l2loopback_in_sysfs(Path::new("/sys"), Path::new("/dev"))
}

/// Testable helper that scans `<sysfs_root>/class/video4linux/video*` and `<dev_root>/video*`.
pub fn find_v4l2loopback_in_sysfs(sysfs_root: &Path, dev_root: &Path) -> Option<PathBuf> {
    let v4l_dir = sysfs_root.join("class/video4linux");
    if let Ok(entries) = fs::read_dir(&v4l_dir) {
        let mut candidates: Vec<(u8, String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let dev_name = file_name.to_string_lossy().into_owned();
            if !dev_name.starts_with("video") {
                continue;
            }
            let dev_node = dev_root.join(&dev_name);
            if !dev_node.exists() {
                continue;
            }
            let Ok(card_name) = fs::read_to_string(entry.path().join("name")) else {
                continue;
            };
            let lower = card_name.to_ascii_lowercase();
            if lower.contains("nectarlink") {
                candidates.push((0, dev_name, dev_node));
            } else if lower.contains("dummy video device") || lower.contains("v4l2loopback") {
                candidates.push((1, dev_name, dev_node));
            }
        }
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        if let Some((_, _, node)) = candidates.into_iter().next() {
            return Some(node);
        }
    }

    None
}

fn has_v4l2loopback_module_installed() -> bool {
    static INSTALLED: OnceLock<bool> = OnceLock::new();
    *INSTALLED.get_or_init(|| {
        if let Ok(release) = fs::read_to_string("/proc/sys/kernel/osrelease") {
            let rel = release.trim();
            for root in ["/lib/modules", "/usr/lib/modules"] {
                let dep = Path::new(root).join(rel).join("modules.dep");
                if let Ok(contents) = fs::read_to_string(&dep)
                    && contents.contains("v4l2loopback")
                {
                    return true;
                }
            }
        }
        for bin in ["/sbin/modinfo", "/usr/sbin/modinfo", "modinfo"] {
            if let Ok(status) = Command::new(bin)
                .arg("v4l2loopback")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                && status.success()
            {
                return true;
            }
        }
        false
    })
}

/// Returns the active `v4l2loopback` device node, module sysfs directory, or `modprobe` binary
/// when `v4l2loopback` is loaded or installed on this Linux host.
pub fn dll_path() -> Option<PathBuf> {
    if let Some(dev) = find_v4l2loopback_device() {
        return Some(dev);
    }
    let sys_mod = PathBuf::from("/sys/module/v4l2loopback");
    if sys_mod.exists() {
        return Some(sys_mod);
    }
    if !has_v4l2loopback_module_installed() {
        return None;
    }
    for candidate in ["/sbin/modprobe", "/usr/sbin/modprobe", "/bin/modprobe", "/usr/bin/modprobe"] {
        let p = PathBuf::from(candidate);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Whether there is a camera for the worker to feed. The module alone doesn't
/// count: another app may have loaded it for a camera of its own.
pub fn is_registered() -> bool {
    find_v4l2loopback_device().is_some()
}

/// Sets the camera up, as root already (`--register-vcam`).
pub fn register_hklm() -> Result<(), String> {
    run_as_root(SET_UP_SCRIPT)
}

/// Removes the camera, as root already (`--unregister-vcam`).
pub fn unregister_hklm() -> Result<(), String> {
    run_as_root(REMOVE_SCRIPT)
}

fn run_as_root(script: &str) -> Result<(), String> {
    if !super::elevated::is_elevated() {
        return Err("this needs root".into());
    }
    match super::elevated::run_script(script, &[FRIENDLY_NAME]) {
        Ok(0) => Ok(()),
        Ok(code) => Err(format!("stopped with code {code}")),
        Err(e) => Err(e.to_string()),
    }
}

/// Sets the camera up or removes it (`arg`) after asking for administrator
/// rights, and calls `on_done` when that's over. Only the script runs as root,
/// not this program: root can't read one inside an AppImage.
pub fn run_elevated(arg: &'static str, on_done: impl FnOnce(bool) + Send + 'static) {
    let set_up = arg == REGISTER_ARG;
    thread::spawn(move || {
        let script = if set_up { SET_UP_SCRIPT } else { REMOVE_SCRIPT };
        let result = super::elevated::run_script(script, &[FRIENDLY_NAME]);
        if !matches!(result, Ok(0)) {
            tracing::warn!(?result, set_up, "virtual camera set-up or removal didn't finish");
        }
        *SETUP_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = status_text(&result, set_up);
        on_done(matches!(result, Ok(0)));
    });
}

/// What Settings says about a set-up (or removal) that ended with `result`;
/// nothing when it worked or the user said no.
fn status_text(result: &Result<i32, super::elevated::Error>, set_up: bool) -> Option<String> {
    Some(match result {
        Ok(0) | Err(super::elevated::Error::Declined) => return None,
        Ok(NEEDS_RESTART) if set_up => {
            tr!("Webcam", "Another app's virtual camera is running. Restart your PC to add NectarLink's.")
        }
        Ok(NEEDS_RESTART) => {
            tr!(
                "Webcam",
                "Another app's virtual camera is running. NectarLink's goes when you restart your PC."
            )
        }
        Ok(NO_MODULE) => {
            tr!(
                "Webcam",
                "The v4l2loopback module didn't load. Install it with your package manager, then try again."
            )
        }
        Err(_) => tr!("Webcam", "Couldn't get administrator rights for this."),
        Ok(_) if set_up => tr!("Webcam", "The virtual camera couldn't be set up. Try again."),
        Ok(_) => tr!("Webcam", "The virtual camera couldn't be removed. Try again."),
    })
}

/// What's left to say about the last set-up or removal; empty for nothing.
pub fn setup_status() -> String {
    SETUP_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// Converts top-down BGRX (`width * height * 4`) to packed YUYV 4:2:2 (`even_width * height * 2`)
/// using BT.601 studio-swing integer math.
pub fn bgrx_to_yuyv(bgrx: &[u8], width: u32, height: u32, yuyv: &mut Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || bgrx.len() < w.saturating_mul(h).saturating_mul(4) {
        yuyv.clear();
        return;
    }
    let even_w = (w + 1) & !1;
    let total_bytes = even_w * h * 2;
    yuyv.resize(total_bytes, 0);

    for y in 0..h {
        let src_row = &bgrx[y * w * 4..(y + 1) * w * 4];
        let dst_row = &mut yuyv[y * even_w * 2..(y + 1) * even_w * 2];
        for pair in 0..(even_w / 2) {
            let x0 = pair * 2;
            let x1 = (x0 + 1).min(w - 1);

            let b0 = i32::from(src_row[x0 * 4]);
            let g0 = i32::from(src_row[x0 * 4 + 1]);
            let r0 = i32::from(src_row[x0 * 4 + 2]);

            let b1 = i32::from(src_row[x1 * 4]);
            let g1 = i32::from(src_row[x1 * 4 + 1]);
            let r1 = i32::from(src_row[x1 * 4 + 2]);

            let y0 = (((66 * r0 + 129 * g0 + 25 * b0 + 128) >> 8) + 16).clamp(16, 235) as u8;
            let y1 = (((66 * r1 + 129 * g1 + 25 * b1 + 128) >> 8) + 16).clamp(16, 235) as u8;

            let r_avg = (r0 + r1) >> 1;
            let g_avg = (g0 + g1) >> 1;
            let b_avg = (b0 + b1) >> 1;

            let u = (((-38 * r_avg - 74 * g_avg + 112 * b_avg + 128) >> 8) + 128).clamp(16, 240) as u8;
            let v = (((112 * r_avg - 94 * g_avg - 18 * b_avg + 128) >> 8) + 128).clamp(16, 240) as u8;

            let dst_off = pair * 4;
            dst_row[dst_off] = y0;
            dst_row[dst_off + 1] = u;
            dst_row[dst_off + 2] = y1;
            dst_row[dst_off + 3] = v;
        }
    }
}

/// Active Linux `v4l2loopback` feeder handle.
pub struct VirtualCameraHandle {
    stop: Arc<AtomicBool>,
    waker: Arc<Waker>,
    worker: Option<thread::JoinHandle<()>>,
}

impl std::fmt::Debug for VirtualCameraHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualCameraHandle").field("running", &!self.stop.load(Ordering::Relaxed)).finish()
    }
}

impl VirtualCameraHandle {
    /// Spawns the `"vcam-v4l2"` background worker that reads BGRX frames from
    /// [`SharedFrameMapping`] and writes YUYV frames into the `v4l2loopback` device node.
    pub fn start() -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = stop.clone();
        let waker = Arc::new(Waker::new().map_err(|e| format!("eventfd: {e}"))?);
        let worker_waker = waker.clone();
        let worker = thread::Builder::new()
            .name("vcam-v4l2".into())
            .spawn(move || v4l2_worker_loop(&stop_worker, &worker_waker))
            .map_err(|e| format!("spawn vcam-v4l2 thread: {e}"))?;
        Ok(Self { stop, waker, worker: Some(worker) })
    }
}

impl Drop for VirtualCameraHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.waker.wake();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl V4l2Format {
    fn output(pix: V4l2PixFormat) -> Self {
        Self {
            type_: V4L2_BUF_TYPE_VIDEO_OUTPUT,
            _pad: 0,
            pix,
            _rest: [0u8; 200 - std::mem::size_of::<V4l2PixFormat>()],
        }
    }
}

/// The camera's size for the webcam resolution picked in Camera & Audio
/// (`720`, `1080` or `2160`), and 720p for anything else.
fn output_size(selected_height: u32) -> (u32, u32) {
    match selected_height {
        2160 => (3840, 2160),
        1080 => (1920, 1080),
        _ => (1280, 720),
    }
}

/// The size of a device format the worker can feed: YUYV with an even width,
/// no row padding, and no larger than 4K.
fn device_size(pix: &V4l2PixFormat) -> Option<(u32, u32)> {
    let (w, h) = (pix.width, pix.height);
    let usable = pix.pixelformat == V4L2_PIX_FMT_YUYV
        && w > 0
        && h > 0
        && w % 2 == 0
        && w <= MAX_WIDTH
        && h <= MAX_HEIGHT
        && (pix.bytesperline == 0 || pix.bytesperline == w * 2);
    usable.then_some((w, h))
}

/// What setting the device's format gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Configured {
    /// The size the device has afterwards.
    size: (u32, u32),
    /// `VIDIOC_S_FMT` succeeded. When it failed (`EBUSY` while an app reads
    /// the camera, for one), the size can still change on a later try.
    accepted: bool,
}

/// Asks the device for YUYV at `width` × `height` (an even width).
/// `v4l2loopback` keeps its format while an app reads the camera, so the size
/// afterwards can still be the old one.
fn configure_v4l2_yuyv(fd: i32, width: u32, height: u32) -> Configured {
    let even_w = (width + 1) & !1;
    let stride = even_w * 2;
    let mut fmt = V4l2Format::output(V4l2PixFormat {
        width: even_w,
        height,
        pixelformat: V4L2_PIX_FMT_YUYV,
        field: V4L2_FIELD_NONE,
        bytesperline: stride,
        sizeimage: stride * height,
        colorspace: V4L2_COLORSPACE_SMPTE170M,
        ..V4l2PixFormat::default()
    });
    // SAFETY: `VIDIOC_S_FMT` is called on a valid V4L2 device file descriptor with a properly
    // sized `v4l2_format` structure. A refusal shows in the `VIDIOC_G_FMT` below.
    let accepted = unsafe { libc::ioctl(fd, VIDIOC_S_FMT, &raw mut fmt) } == 0;
    if !accepted {
        let error = std::io::Error::last_os_error();
        tracing::debug!(%error, width = even_w, height, "virtual camera didn't take the size yet");
    }
    let mut current = V4l2Format::output(V4l2PixFormat::default());
    // SAFETY: as above, for `VIDIOC_G_FMT`.
    let size = if unsafe { libc::ioctl(fd, VIDIOC_G_FMT, &raw mut current) } != 0 {
        (even_w, height)
    } else {
        device_size(&current.pix).unwrap_or((even_w, height))
    };
    Configured { size, accepted }
}

/// Whether a process other than `own_pid` has `dev` open, from the fd links
/// under `proc_root`; `None` when `proc_root` can't be read, so nobody can
/// tell. A process whose fds can't be read (another user's) counts as not
/// using it.
fn open_elsewhere(proc_root: &Path, dev: &Path, own_pid: u32) -> Option<bool> {
    let procs = fs::read_dir(proc_root).ok()?;
    Some(procs.flatten().any(|entry| {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok()) else {
            return false;
        };
        if pid == own_pid {
            return false;
        }
        let Ok(fds) = fs::read_dir(entry.path().join("fd")) else {
            return false;
        };
        fds.flatten().any(|fd| fs::read_link(fd.path()).is_ok_and(|target| target == dev))
    }))
}

/// Whether an app has the camera open (`None`: /proc can't say).
fn camera_in_use(dev: &Path) -> Option<bool> {
    open_elsewhere(Path::new("/proc"), dev, std::process::id())
}

/// How often a size change that can't happen yet is tried again.
const RESIZE_RETRY: Duration = Duration::from_secs(1);
/// How long a size the device turned down isn't asked for again. It's asked
/// again after that: whatever made it say no (another program that set its
/// size, one /proc didn't show) may be gone.
const REFUSAL_RETRY: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq, Eq)]
enum Resize {
    Keep,
    /// An app has the camera open, so its format can't change yet.
    Wait,
    /// Close and reopen the device to set the new size.
    Reopen,
}

/// The size Camera & Audio asks for, and whether the device turned it down.
#[derive(Debug, Default)]
struct SizeRequest {
    wanted: Option<(u32, u32)>,
    /// The device took the format request and answered with another size,
    /// with no app on the camera (or none /proc could show), at this time:
    /// it isn't asked again for [`REFUSAL_RETRY`], or until another size is
    /// picked.
    refused: Option<((u32, u32), Instant)>,
    /// The size whose refusal was logged, so a refusal that comes back after
    /// each retry is logged once.
    logged: Option<(u32, u32)>,
}

impl SizeRequest {
    /// Camera & Audio asks for `wanted`. Any change, even back to the size
    /// the device has, forgets a refusal, so the next pick is tried afresh.
    fn want(&mut self, wanted: (u32, u32)) {
        if self.wanted != Some(wanted) {
            self.wanted = Some(wanted);
            self.refused = None;
            self.logged = None;
        }
    }

    /// The size not to ask for again yet, at `now`.
    fn refused(&self, now: Instant) -> Option<(u32, u32)> {
        self.refused
            .filter(|(_, at)| now.saturating_duration_since(*at) < REFUSAL_RETRY)
            .map(|(size, _)| size)
    }

    /// Takes in what setting the format gave at `now`. True when the wanted
    /// size has just been refused for the first time (to log it once). A
    /// failed request (`EBUSY` and the like) is never a refusal, nor an
    /// answer while an app has the camera: they're tried again. When /proc
    /// can't say (`in_use` gives `None`) it counts as a refusal, so it isn't
    /// asked every second, but isn't logged as one.
    fn settle(&mut self, set: Configured, in_use: impl FnOnce() -> Option<bool>, now: Instant) -> bool {
        let Some(wanted) = self.wanted else { return false };
        if set.size == wanted {
            self.refused = None;
            self.logged = None;
            return false;
        }
        if !set.accepted || self.refused(now) == Some(wanted) {
            return false;
        }
        match in_use() {
            Some(true) => false,
            Some(false) => {
                self.refused = Some((wanted, now));
                self.logged.replace(wanted) != Some(wanted)
            }
            None => {
                self.refused = Some((wanted, now));
                false
            }
        }
    }
}

/// What to do when the camera is `current` and Camera & Audio asks for
/// `wanted`. `refused` is a size the device turned down with no app on it,
/// which isn't asked for again for a while ([`SizeRequest::refused`]).
fn resize_step(
    current: (u32, u32),
    wanted: (u32, u32),
    refused: Option<(u32, u32)>,
    in_use: impl FnOnce() -> bool,
) -> Resize {
    if current == wanted || refused == Some(wanted) {
        Resize::Keep
    } else if in_use() {
        Resize::Wait
    } else {
        Resize::Reopen
    }
}

#[derive(Default)]
struct IdleFrame {
    label: String,
    size: (u32, u32),
    yuyv: Vec<u8>,
}

impl IdleFrame {
    fn yuyv(&mut self, phone_name: Option<&str>, scratch_bgrx: &mut [u8], size: (u32, u32)) -> &[u8] {
        // If the name is being updated, keep the last complete label.
        let label = phone_name.map(str::trim).unwrap_or(&self.label);
        if self.yuyv.is_empty() || label != self.label || size != self.size {
            let (w, h) = size;
            render_placeholder_bgrx(scratch_bgrx, w, h, label);
            bgrx_to_yuyv(scratch_bgrx, w, h, &mut self.yuyv);
            self.label = label.to_owned();
            self.size = size;
        }
        &self.yuyv
    }
}

/// Buffers for one camera size, allocated when the size changes rather than
/// per frame (a 4K BGRX frame is about 33 MB).
struct Frames {
    size: (u32, u32),
    bgrx: Vec<u8>,
    yuyv: Vec<u8>,
    idle: IdleFrame,
}

impl Frames {
    fn new(size: (u32, u32)) -> Self {
        let pixels = (size.0 as usize) * (size.1 as usize);
        Self {
            size,
            bgrx: vec![0; pixels * 4],
            yuyv: Vec::with_capacity(pixels * 2),
            idle: IdleFrame::default(),
        }
    }

    /// Gives the memory back while nothing is drawn. The new buffers take none
    /// until they're written to.
    fn release(&mut self) {
        if self.idle.yuyv.capacity() > 0 || self.yuyv.capacity() > 0 {
            *self = Self {
                size: self.size,
                bgrx: vec![0; self.bgrx.len()],
                yuyv: Vec::new(),
                idle: IdleFrame::default(),
            };
        }
    }
}

/// How often `/proc` is scanned for a reader while there's reason to.
const IDLE_CONSUMER_CHECK: Duration = Duration::from_millis(500);
/// How long it's looked for after the device was opened or closed: the event
/// comes a moment before the program's descriptor shows in `/proc`.
const LOOK_FOR: Duration = Duration::from_secs(1);
/// How long an idle camera sleeps when the kernel tells of apps opening it.
const WATCHED_WAIT: Duration = Duration::from_secs(2);
/// The same where it can't tell.
const UNWATCHED_WAIT: Duration = Duration::from_millis(100);
/// How often a camera that isn't there is looked for.
const NO_DEVICE_WAIT: Duration = Duration::from_secs(2);
/// The wait after a frame the device didn't take, doubling up to the longest.
const WRITE_RETRY: Duration = Duration::from_millis(50);
const WRITE_RETRY_MAX: Duration = Duration::from_secs(10);

/// Ends the worker's sleep (an eventfd).
struct Waker(OwnedFd);

impl Waker {
    fn new() -> std::io::Result<Self> {
        // SAFETY: eventfd returns a new descriptor, or -1.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: `fd` is new and owned by nothing else.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    fn wake(&self) {
        let one = 1u64;
        // SAFETY: writes the 8 bytes an eventfd takes, from a live local.
        let _ = unsafe { libc::write(self.0.as_raw_fd(), (&raw const one).cast(), 8) };
    }

    /// Sleeps until woken, until something happens on `watch`, or for `limit`.
    fn wait(&self, watch: Option<&DeviceWatch>, limit: Duration) {
        let poll_in = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // poll skips a negative descriptor.
        let mut fds = [poll_in(self.0.as_raw_fd()), poll_in(watch.map_or(-1, |w| w.0.as_raw_fd()))];
        let limit = limit.as_millis().try_into().unwrap_or(libc::c_int::MAX);
        // SAFETY: `fds` is a live array of its stated length.
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, limit) };
    }
}

/// Tells when a program opens or closes the camera (inotify on its node), so
/// nobody has to look through every process to find out.
struct DeviceWatch(OwnedFd);

impl DeviceWatch {
    fn new(device: &Path) -> Option<Self> {
        let path = std::ffi::CString::new(device.as_os_str().as_bytes()).ok()?;
        // SAFETY: inotify_init1 returns a new descriptor, or -1.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        // SAFETY: `fd` is new and owned by nothing else.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let events = libc::IN_OPEN | libc::IN_CLOSE_WRITE | libc::IN_CLOSE_NOWRITE;
        // SAFETY: `fd` is an inotify descriptor and `path` a live C string.
        let watched = unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), events) };
        (watched >= 0).then_some(Self(fd))
    }

    /// Whether anything happened since the last call.
    fn take_events(&self) -> bool {
        let mut any = false;
        let mut buffer = [0u8; 4096];
        // SAFETY: reads into a live buffer of its stated length; the
        // descriptor doesn't block.
        while unsafe { libc::read(self.0.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len()) } > 0 {
            any = true;
        }
        any
    }
}

/// Decides whether the v4l2 worker needs to write an idle placeholder frame.
///
/// Always writes at least one frame after opening the device (or after a live
/// stream ends) so apps probing `v4l2loopback` see a valid frame immediately,
/// then pauses idle writes while no other process has the device open.
struct IdleFeedGate {
    seeded: bool,
    consumer_open: bool,
    next_check: Option<Instant>,
    /// Whether a [`DeviceWatch`] says when to look; without one it's looked
    /// all the time.
    watched: bool,
    /// Until when to look, set by the last event.
    look_until: Option<Instant>,
}

impl IdleFeedGate {
    fn new(watched: bool) -> Self {
        Self { seeded: false, consumer_open: false, next_check: None, watched, look_until: None }
    }

    fn mark_live(&mut self) {
        *self = Self::new(self.watched);
    }

    fn mark_idle_written(&mut self) {
        self.seeded = true;
    }

    fn looking(&self, now: Instant) -> bool {
        !self.watched || self.look_until.is_none_or(|until| now <= until)
    }

    /// `touched`: a program opened or closed the device since the last call.
    fn should_write(&mut self, now: Instant, touched: bool, in_use: impl FnOnce() -> Option<bool>) -> bool {
        if !self.seeded {
            return true;
        }
        if touched || self.look_until.is_none() {
            self.look_until = Some(now + LOOK_FOR);
            self.next_check = None;
        }
        if self.looking(now) && self.next_check.is_none_or(|at| now >= at) {
            self.consumer_open = in_use() != Some(false);
            self.next_check = Some(now + IDLE_CONSUMER_CHECK);
        }
        self.consumer_open
    }

    /// How long to sleep when nothing was to be written.
    fn wait(&self, now: Instant) -> Duration {
        match (self.watched, self.looking(now)) {
            (false, _) => UNWATCHED_WAIT,
            (true, true) => IDLE_CONSUMER_CHECK,
            (true, false) => WATCHED_WAIT,
        }
    }
}

fn v4l2_worker_loop(stop: &AtomicBool, waker: &Waker) {
    let mut mapping: Option<SharedFrameMapping> = None;
    let mut device: Option<(fs::File, PathBuf)> = None;
    let mut frames: Option<Frames> = None;
    // The size asked for, and whether the device turned it down.
    let mut request = SizeRequest::default();
    // A size waiting for apps to close the camera, logged once.
    let mut waiting: Option<(u32, u32)> = None;
    let mut next_resize = Instant::now();
    let mut last_live_ts = None;
    let mut watch: Option<DeviceWatch> = None;
    let mut idle_gate = IdleFeedGate::new(false);
    let mut retry = WRITE_RETRY;

    while !stop.load(Ordering::Acquire) {
        if mapping.is_none() {
            mapping = SharedFrameMapping::open_or_create(DEFAULT_MAPPING_NAME)
                .or_else(|_| SharedFrameMapping::open_or_create(LOCAL_MAPPING_NAME))
                .ok();
        }

        let wanted = output_size(crate::webcam::height());
        request.want(wanted);

        if device.is_none()
            && let Some(dev_path) = find_v4l2loopback_device()
            && let Ok(file) = OpenOptions::new().read(true).write(true).open(&dev_path)
            && super::pc_camera::is_loopback(&file)
        {
            let set = configure_v4l2_yuyv(file.as_raw_fd(), wanted.0, wanted.1);
            if request.settle(set, || camera_in_use(&dev_path), Instant::now()) {
                tracing::warn!(width = wanted.0, height = wanted.1, "virtual camera device kept its size");
            }
            let size = set.size;
            if frames.as_ref().is_none_or(|f| f.size != size) {
                frames = Some(Frames::new(size));
            }
            device = Some((file, dev_path));
            last_live_ts = None;
            // After opening it, so our own open isn't an event.
            watch = DeviceWatch::new(&dev_path);
            idle_gate = IdleFeedGate::new(watch.is_some());
            next_resize = Instant::now() + RESIZE_RETRY;
        }

        if let (Some((_, dev_path)), Some(current)) = (device.as_ref(), frames.as_ref().map(|f| f.size)) {
            if current == wanted {
                waiting = None;
            } else if Instant::now() >= next_resize {
                next_resize = Instant::now() + RESIZE_RETRY;
                let refused = request.refused(Instant::now());
                // Where /proc can't say, the device is reopened: only after a
                // refusal has run out, so not more than every half a minute.
                match resize_step(current, wanted, refused, || camera_in_use(dev_path) == Some(true)) {
                    Resize::Keep => {}
                    Resize::Wait => {
                        if waiting != Some(wanted) {
                            tracing::info!(
                                width = wanted.0,
                                height = wanted.1,
                                "virtual camera changes size once no app has it open"
                            );
                            waiting = Some(wanted);
                        }
                    }
                    Resize::Reopen => {
                        device = None;
                        continue;
                    }
                }
            }
        }

        let (Some(map), Some((dev, dev_path)), Some(frames)) =
            (mapping.as_ref(), device.as_mut(), frames.as_mut())
        else {
            waker.wait(None, NO_DEVICE_WAIT);
            continue;
        };

        let (w, h) = frames.size;
        let live = match map.read_live_bgrx_if_changed(w, h, last_live_ts, &mut frames.bgrx) {
            LiveFrame::Frame(ts) => {
                last_live_ts = Some(ts);
                true
            }
            LiveFrame::Unchanged => {
                thread::sleep(Duration::from_millis(8));
                continue;
            }
            LiveFrame::Idle => {
                last_live_ts = None;
                let now = Instant::now();
                let touched = watch.as_ref().is_some_and(DeviceWatch::take_events);
                if !idle_gate.should_write(now, touched, || camera_in_use(dev_path)) {
                    frames.release();
                    waker.wait(watch.as_ref(), idle_gate.wait(now));
                    continue;
                }
                false
            }
        };

        let yuyv = if live {
            idle_gate.mark_live();
            bgrx_to_yuyv(&frames.bgrx, w, h, &mut frames.yuyv);
            frames.yuyv.as_slice()
        } else {
            frames.idle.yuyv(map.try_load_phone_name().as_deref(), &mut frames.bgrx, frames.size)
        };
        if let Err(error) = dev.write_all(yuyv) {
            // Another program may feed this device: don't fight it for the camera.
            if retry == WRITE_RETRY {
                tracing::debug!(%error, "virtual camera didn't take a frame");
            }
            device = None;
            waker.wait(None, retry);
            retry = (retry * 2).min(WRITE_RETRY_MAX);
            continue;
        }
        retry = WRITE_RETRY;
        if !live {
            idle_gate.mark_idle_written();
            thread::sleep(Duration::from_millis(33));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: (u32, u32) = (1280, 720);

    #[test]
    fn v4l2_format_struct_has_kernel_abi_size() {
        assert_eq!(std::mem::size_of::<V4l2Format>(), 208);
    }

    #[test]
    fn output_size_follows_the_selected_resolution() {
        assert_eq!(output_size(720), (1280, 720));
        assert_eq!(output_size(1080), (1920, 1080));
        assert_eq!(output_size(2160), (3840, 2160));
        // Missing or unknown settings fall back to 720p.
        assert_eq!(output_size(0), (1280, 720));
        assert_eq!(output_size(1440), (1280, 720));
    }

    #[test]
    fn device_size_accepts_only_formats_the_worker_can_feed() {
        let yuyv = |width, height, bytesperline| V4l2PixFormat {
            width,
            height,
            pixelformat: V4L2_PIX_FMT_YUYV,
            bytesperline,
            ..V4l2PixFormat::default()
        };
        assert_eq!(device_size(&yuyv(1920, 1080, 3840)), Some((1920, 1080)));
        assert_eq!(device_size(&yuyv(1280, 720, 0)), Some((1280, 720)));
        assert_eq!(device_size(&yuyv(3840, 2160, 7680)), Some((3840, 2160)));
        assert_eq!(device_size(&yuyv(1281, 720, 0)), None, "odd width");
        assert_eq!(device_size(&yuyv(1920, 1080, 4096)), None, "padded rows");
        assert_eq!(device_size(&yuyv(7680, 4320, 0)), None, "larger than 4K");
        assert_eq!(device_size(&yuyv(0, 720, 0)), None);
        let mjpeg = V4l2PixFormat { pixelformat: 0x4750_4A4D, ..yuyv(1920, 1080, 0) };
        assert_eq!(device_size(&mjpeg), None);
    }

    #[test]
    fn resize_waits_for_apps_to_close_the_camera() {
        let fhd = (1920, 1080);
        let unused = || panic!("not asked when nothing changes");
        assert_eq!(resize_step(HD, HD, None, unused), Resize::Keep);
        assert_eq!(resize_step(HD, fhd, Some(fhd), unused), Resize::Keep, "refused before");
        assert_eq!(resize_step(HD, fhd, None, || true), Resize::Wait);
        assert_eq!(resize_step(HD, fhd, None, || false), Resize::Reopen);
        assert_eq!(resize_step(HD, fhd, Some((3840, 2160)), || false), Resize::Reopen);
    }

    #[test]
    fn only_a_definite_answer_with_another_size_is_a_refusal() {
        let fhd = (1920, 1080);
        let kept = |accepted| Configured { size: HD, accepted };
        let unused = || panic!("not asked when the request failed");
        let now = Instant::now();

        // Busy: the request failed, whether or not the app is still there
        // when /proc is read, so it's tried again.
        let mut request = SizeRequest::default();
        request.want(fhd);
        assert!(!request.settle(kept(false), unused, now));
        assert!(!request.settle(kept(false), unused, now));
        assert_eq!(request.refused(now), None);
        assert_eq!(resize_step(HD, fhd, request.refused(now), || false), Resize::Reopen);

        // Taken, but answered with the old size while an app had it: not a refusal.
        assert!(!request.settle(kept(true), || Some(true), now));
        assert_eq!(request.refused(now), None);

        // Taken and answered with another size, nothing holding it: refused, logged once.
        assert!(request.settle(kept(true), || Some(false), now));
        assert!(!request.settle(kept(true), || Some(false), now));
        assert_eq!(request.refused(now), Some(fhd));
        assert_eq!(resize_step(HD, fhd, request.refused(now), || false), Resize::Keep);

        // Getting the size clears it.
        assert!(!request.settle(Configured { size: fhd, accepted: true }, unused, now));
        assert_eq!(request.refused(now), None);
    }

    #[test]
    fn a_refusal_runs_out() {
        let fhd = (1920, 1080);
        let kept = Configured { size: HD, accepted: true };
        let now = Instant::now();
        let mut request = SizeRequest::default();
        request.want(fhd);
        assert!(request.settle(kept, || Some(false), now));
        let soon = now + REFUSAL_RETRY - Duration::from_secs(1);
        assert_eq!(resize_step(HD, fhd, request.refused(soon), || false), Resize::Keep);

        // Half a minute on it's asked again, as if just picked.
        let later = now + REFUSAL_RETRY;
        assert_eq!(request.refused(later), None);
        assert_eq!(resize_step(HD, fhd, request.refused(later), || false), Resize::Reopen);
        // Taken this time.
        assert!(!request.settle(Configured { size: fhd, accepted: true }, || Some(false), later));
        assert_eq!(request.refused(later), None);

        // Refused again after each retry: logged only the first time.
        request.want(HD);
        request.want(fhd);
        assert!(request.settle(kept, || Some(false), later));
        let again = later + REFUSAL_RETRY;
        assert!(!request.settle(kept, || Some(false), again));
        assert_eq!(request.refused(again), Some(fhd), "a fresh half minute");
    }

    #[test]
    fn when_proc_cant_say_it_is_tried_again_later_but_not_logged() {
        let fhd = (1920, 1080);
        let now = Instant::now();
        let mut request = SizeRequest::default();
        request.want(fhd);
        assert!(!request.settle(Configured { size: HD, accepted: true }, || None, now));
        assert_eq!(request.refused(now), Some(fhd), "not every second");
        assert_eq!(request.refused(now + REFUSAL_RETRY), None, "but again later");
        // And a definite refusal afterwards is still logged once.
        let later = now + REFUSAL_RETRY;
        assert!(request.settle(Configured { size: HD, accepted: true }, || Some(false), later));
    }

    #[test]
    fn picking_another_size_forgets_a_refusal() {
        let (fhd, uhd) = ((1920, 1080), (3840, 2160));
        let now = Instant::now();
        let mut request = SizeRequest::default();
        request.want(fhd);
        assert!(request.settle(Configured { size: HD, accepted: true }, || Some(false), now));
        request.want(fhd);
        assert_eq!(request.refused(now), Some(fhd), "the same pick keeps it");

        // Back to the size the device has: nothing to resize, and the refusal goes.
        request.want(HD);
        assert_eq!(request.refused(now), None);
        assert_eq!(resize_step(HD, HD, request.refused(now), || false), Resize::Keep);

        // So picking it again tries again.
        request.want(fhd);
        assert_eq!(resize_step(HD, fhd, request.refused(now), || false), Resize::Reopen);

        // As does any other size.
        assert!(request.settle(Configured { size: HD, accepted: true }, || Some(false), now));
        request.want(uhd);
        assert_eq!(request.refused(now), None);
        assert_eq!(resize_step(HD, uhd, request.refused(now), || false), Resize::Reopen);
    }

    #[test]
    fn open_elsewhere_finds_other_processes_holding_the_device() {
        let dir = tempfile::tempdir().unwrap();
        let proc_root = dir.path().join("proc");
        let dev = Path::new("/dev/video7");
        let fd_dir = |pid: &str| {
            let d = proc_root.join(pid).join("fd");
            fs::create_dir_all(&d).unwrap();
            d
        };
        std::os::unix::fs::symlink("/dev/null", fd_dir("100").join("0")).unwrap();
        std::os::unix::fs::symlink(dev, fd_dir("200").join("5")).unwrap();
        fs::create_dir_all(proc_root.join("self")).unwrap();

        assert_eq!(open_elsewhere(&proc_root, dev, 200), Some(false), "our own fd doesn't count");
        assert_eq!(open_elsewhere(&proc_root, dev, 1), Some(true));
        assert_eq!(open_elsewhere(&proc_root, Path::new("/dev/video8"), 1), Some(false));
        assert_eq!(open_elsewhere(&dir.path().join("missing"), dev, 1), None, "no /proc: nobody can tell");
    }

    #[test]
    fn frames_are_sized_for_the_camera() {
        let frames = Frames::new((3840, 2160));
        assert_eq!(frames.bgrx.len(), 3840 * 2160 * 4);
        assert!(frames.yuyv.capacity() >= 3840 * 2160 * 2);
    }

    #[test]
    fn bgrx_to_yuyv_converts_colors_and_rounds_odd_widths() {
        // 2x1 pure black and pure white pixels in BGRX.
        let bgrx = [
            0, 0, 0, 255, // black
            255, 255, 255, 255, // white
        ];
        let mut yuyv = Vec::new();
        bgrx_to_yuyv(&bgrx, 2, 1, &mut yuyv);
        assert_eq!(yuyv.len(), 4);
        assert_eq!(yuyv[0], 16, "black Y should be studio-swing 16");
        assert_eq!(yuyv[2], 235, "white Y should be studio-swing 235");
        assert!((126..=130).contains(&yuyv[1]), "neutral U should be ~128, got {}", yuyv[1]);
        assert!((126..=130).contains(&yuyv[3]), "neutral V should be ~128, got {}", yuyv[3]);

        // Odd width (3x2) rounds up to 4x2 -> 16 bytes of YUYV.
        let odd_bgrx = vec![0x80u8; 3 * 2 * 4];
        bgrx_to_yuyv(&odd_bgrx, 3, 2, &mut yuyv);
        assert_eq!(yuyv.len(), 4 * 2 * 2);
    }

    #[test]
    fn idle_frame_reuses_yuyv_until_the_label_changes() {
        let mut idle = IdleFrame::default();
        let mut bgrx = vec![0; (HD.0 * HD.1 * 4) as usize];
        let first = idle.yuyv(Some("Phone A"), &mut bgrx, HD).to_vec();
        // Overwrite scratch data to catch accidental rendering or conversion.
        bgrx.fill(0);
        assert_eq!(idle.yuyv(Some(" Phone A "), &mut bgrx, HD), first);
        assert_eq!(idle.yuyv(None, &mut bgrx, HD), first);
        assert!(bgrx.iter().all(|&byte| byte == 0));
        assert_ne!(idle.yuyv(Some("Phone B"), &mut bgrx, HD), first);
    }

    #[test]
    fn idle_frame_renders_again_at_a_new_size() {
        let mut idle = IdleFrame::default();
        let fhd = (1920, 1080);
        let mut bgrx = vec![0; (HD.0 * HD.1 * 4) as usize];
        assert_eq!(idle.yuyv(Some("Phone A"), &mut bgrx, HD).len(), (HD.0 * HD.1 * 2) as usize);
        let mut bgrx = vec![0; (fhd.0 * fhd.1 * 4) as usize];
        assert_eq!(idle.yuyv(Some("Phone A"), &mut bgrx, fhd).len(), (fhd.0 * fhd.1 * 2) as usize);
    }

    #[test]
    fn cached_idle_frame_survives_live_video() {
        let dir = tempfile::tempdir().unwrap();
        let map = SharedFrameMapping::open_or_create_at(&dir.path().join("frames")).unwrap();
        let mut idle = IdleFrame::default();
        let (w, h) = HD;
        let mut bgrx = vec![0; (w * h * 4) as usize];
        map.set_idle("Phone A");
        let placeholder = idle.yuyv(map.try_load_phone_name().as_deref(), &mut bgrx, HD).to_vec();

        // The live path can overwrite scratch data without invalidating the cache.
        let live_bgrx = vec![0x80; bgrx.len()];
        map.write_frame("Phone A", w, h, 0, &live_bgrx, false);
        assert_eq!(map.read_live_bgrx(w, h, &mut bgrx), Some(0));
        let mut live_yuyv = Vec::new();
        bgrx_to_yuyv(&bgrx, w, h, &mut live_yuyv);
        assert_ne!(live_yuyv, placeholder);

        map.set_idle("Phone A");
        assert_eq!(map.read_live_bgrx(w, h, &mut bgrx), None);
        assert_eq!(idle.yuyv(map.try_load_phone_name().as_deref(), &mut bgrx, HD), placeholder);
        assert_eq!(bgrx, live_bgrx);
    }

    #[test]
    fn find_v4l2loopback_in_sysfs_prefers_nectarlink_and_matches_loopback() {
        let dir = tempfile::tempdir().unwrap();
        let sysfs = dir.path().join("sys");
        let dev = dir.path().join("dev");
        let v0 = sysfs.join("class/video4linux/video0");
        let v1 = sysfs.join("class/video4linux/video1");
        fs::create_dir_all(&v0).unwrap();
        fs::create_dir_all(&v1).unwrap();
        fs::create_dir_all(&dev).unwrap();

        fs::write(v0.join("name"), "Integrated Camera: USB\n").unwrap();
        fs::write(v1.join("name"), "NectarLink Webcam\n").unwrap();
        fs::write(dev.join("video0"), b"").unwrap();
        fs::write(dev.join("video1"), b"").unwrap();

        let found = find_v4l2loopback_in_sysfs(&sysfs, &dev);
        assert_eq!(found, Some(dev.join("video1")));

        // Another app's camera beside a real one, with the module loaded: neither is ours.
        fs::write(v1.join("name"), "OBS Virtual Camera\n").unwrap();
        fs::create_dir_all(sysfs.join("module/v4l2loopback")).unwrap();
        assert_eq!(find_v4l2loopback_in_sysfs(&sysfs, &dev), None);
        fs::write(v1.join("name"), "Dummy video device (0x0000)\n").unwrap();
        assert_eq!(find_v4l2loopback_in_sysfs(&sysfs, &dev), Some(dev.join("video1")));
    }

    #[test]
    fn settings_says_why_a_set_up_didnt_finish() {
        use crate::platform::elevated::Error;
        assert_eq!(status_text(&Ok(0), true), None);
        assert_eq!(status_text(&Err(Error::Declined), true), None);
        let texts: Vec<_> = [Ok(NEEDS_RESTART), Ok(NO_MODULE), Ok(1), Err(Error::Other("no".into()))]
            .iter()
            .map(|result| status_text(result, true).unwrap())
            .collect();
        for (i, text) in texts.iter().enumerate() {
            assert!(!texts[..i].contains(text), "{text}");
        }
        assert_ne!(status_text(&Ok(NEEDS_RESTART), false), status_text(&Ok(NEEDS_RESTART), true));
    }

    #[test]
    fn the_root_scripts_are_valid_shell() {
        for script in [SET_UP_SCRIPT, REMOVE_SCRIPT] {
            let status = Command::new("/bin/sh").args(["-n", "-c", script]).status().unwrap();
            assert!(status.success(), "{script}");
        }
    }

    #[test]
    fn the_watch_tells_when_the_device_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let device = dir.path().join("video0");
        fs::write(&device, b"").unwrap();
        let watch = DeviceWatch::new(&device).unwrap();
        assert!(!watch.take_events());
        let waker = Waker::new().unwrap();
        let opened = fs::File::open(&device).unwrap();
        let started = Instant::now();
        waker.wait(Some(&watch), Duration::from_secs(10));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(watch.take_events());
        drop(opened);
        assert!(watch.take_events());
        assert!(!watch.take_events());
    }

    #[test]
    fn a_watched_camera_is_only_looked_for_after_an_event() {
        let mut gate = IdleFeedGate::new(true);
        let t0 = Instant::now();
        gate.mark_idle_written();
        // Once after the first frame, for an app that had it open already.
        assert!(!gate.should_write(t0, false, || Some(false)));
        let quiet = t0 + LOOK_FOR + Duration::from_secs(60);
        assert!(!gate.should_write(quiet, false, || panic!("nothing happened")));
        assert_eq!(gate.wait(quiet), WATCHED_WAIT);

        // Opened: not in /proc yet at the first look, there at the next.
        assert!(!gate.should_write(quiet, true, || Some(false)));
        assert_eq!(gate.wait(quiet), IDLE_CONSUMER_CHECK);
        assert!(gate.should_write(quiet + IDLE_CONSUMER_CHECK, false, || Some(true)));
        // Fed until it closes, without looking again.
        let later = quiet + Duration::from_secs(60);
        assert!(gate.should_write(later, false, || panic!("nothing happened")));
        assert!(!gate.should_write(later, true, || Some(false)));
    }

    #[test]
    fn idle_feed_gate_seeds_once_then_waits_for_consumer() {
        let mut gate = IdleFeedGate::new(false);
        let t0 = Instant::now();

        let mut probes = 0;
        assert!(gate.should_write(t0, false, || {
            probes += 1;
            Some(false)
        }));
        assert_eq!(probes, 0, "first idle frame seeds the loopback device without scanning /proc");
        gate.mark_idle_written();

        assert!(!gate.should_write(t0, false, || {
            probes += 1;
            Some(false)
        }));
        assert_eq!(probes, 1);

        assert!(!gate.should_write(t0 + Duration::from_millis(100), false, || {
            probes += 1;
            Some(true)
        }));
        assert_eq!(probes, 1, "consumer check is throttled until IDLE_CONSUMER_CHECK elapses");

        assert!(gate.should_write(t0 + IDLE_CONSUMER_CHECK, false, || {
            probes += 1;
            Some(true)
        }));
        assert_eq!(probes, 2);

        // When /proc cannot be read, keep feeding placeholder frames rather than stalling consumers.
        assert!(gate.should_write(t0 + IDLE_CONSUMER_CHECK * 2, false, || None));

        // Ending a live stream writes a fresh placeholder immediately.
        gate.mark_live();
        assert!(gate.should_write(t0 + IDLE_CONSUMER_CHECK * 2, false, || Some(false)));
    }

    #[test]
    fn virtual_camera_handle_starts_and_drops_cleanly() {
        let handle = VirtualCameraHandle::start().expect("should spawn vcam-v4l2 worker");
        drop(handle);
    }
}
