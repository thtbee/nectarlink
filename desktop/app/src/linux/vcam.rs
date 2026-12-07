// SPDX-License-Identifier: GPL-3.0-or-later
//! Linux Virtual Camera (`v4l2loopback`) discovery, registration, and
//! shared-memory-to-V4L2 YUYV frame output for `"NectarLink Webcam"`.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use nectarlink_vcam::{
    DEFAULT_MAPPING_NAME, LOCAL_MAPPING_NAME, MAX_HEIGHT, MAX_WIDTH, SharedFrameMapping,
    render_placeholder_bgrx,
};

pub const CLSID_STR: &str = "{8E6C3B74-5D4A-4B9E-9A12-7C8F1E2D3A40}";
pub const FRIENDLY_NAME: &str = "NectarLink Webcam";
pub const REGISTER_ARG: &str = "--register-vcam";
pub const UNREGISTER_ARG: &str = "--unregister-vcam";

const MODULES_LOAD_CONF: &str = "/etc/modules-load.d/nectarlink-vcam.conf";
const MODPROBE_CONF: &str = "/etc/modprobe.d/nectarlink-vcam.conf";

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

/// Locates a `v4l2loopback` `/dev/videoN` device node by inspecting `/sys/class/video4linux`.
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

    if sysfs_root.join("module/v4l2loopback").exists() {
        for idx in 0..16 {
            let dev = dev_root.join(format!("video{idx}"));
            if dev.exists() {
                return Some(dev);
            }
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

/// Returns `true` if `v4l2loopback` is currently loaded in the kernel or exposes a loopback node.
pub fn is_registered() -> bool {
    find_v4l2loopback_device().is_some() || PathBuf::from("/sys/module/v4l2loopback").exists()
}

/// Ensures `v4l2loopback` is registered, attempting `register_hklm()` when not already active.
pub fn ensure_registered() -> bool {
    if is_registered() {
        return true;
    }
    register_hklm().is_ok() && is_registered()
}

fn run_modprobe(args: &[&str]) -> Result<(), String> {
    let bins = ["/sbin/modprobe", "/usr/sbin/modprobe", "modprobe"];
    let mut last_err = String::from("modprobe not found");
    for bin in bins {
        match Command::new(bin)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
        {
            Ok(out) if out.status.success() => return Ok(()),
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                last_err =
                    if stderr.is_empty() { format!("{bin} exited with {}", out.status) } else { stderr };
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

fn write_config_nofollow(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o644)
        .open(path)
    {
        let _ = f.write_all(content);
    }
}

/// Loads `v4l2loopback` with `"NectarLink Webcam"` and writes persistent module config files.
pub fn register_hklm() -> Result<(), String> {
    write_config_nofollow(Path::new(MODULES_LOAD_CONF), b"v4l2loopback\n");
    write_config_nofollow(
        Path::new(MODPROBE_CONF),
        format!("options v4l2loopback exclusive_caps=1 card_label=\"{FRIENDLY_NAME}\"\n").as_bytes(),
    );

    run_modprobe(&["v4l2loopback", "exclusive_caps=1", &format!("card_label={FRIENDLY_NAME}")])
}

/// Removes persistent `v4l2loopback` config files and unloads the kernel module.
pub fn unregister_hklm() -> Result<(), String> {
    let _ = fs::remove_file(MODULES_LOAD_CONF);
    let _ = fs::remove_file(MODPROBE_CONF);
    run_modprobe(&["-r", "v4l2loopback"])
}

/// Launches `nectarlink-desktop <arg>` under `pkexec` and invokes `on_done` when it exits.
pub fn run_elevated(arg: &'static str, on_done: impl FnOnce(bool) + Send + 'static) {
    thread::spawn(move || {
        let Ok(exe) = std::env::current_exe() else {
            on_done(false);
            return;
        };
        let ok = super::elevated::run_elevated(&exe, &[arg]).is_ok_and(|code| code == 0);
        on_done(ok);
    });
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
        let worker = thread::Builder::new()
            .name("vcam-v4l2".into())
            .spawn(move || v4l2_worker_loop(&stop_worker))
            .map_err(|e| format!("spawn vcam-v4l2 thread: {e}"))?;
        Ok(Self { stop, worker: Some(worker) })
    }
}

impl Drop for VirtualCameraHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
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
}

/// How often `/proc` is scanned for a reader while feeding the idle placeholder.
const IDLE_CONSUMER_CHECK: Duration = Duration::from_millis(500);
/// Poll interval while the virtual camera is idle and no application has it open.
const IDLE_WAIT: Duration = Duration::from_millis(100);

/// Decides whether the v4l2 worker needs to write an idle placeholder frame.
///
/// Always writes at least one frame after opening the device (or after a live
/// stream ends) so apps probing `v4l2loopback` see a valid frame immediately,
/// then pauses idle writes while no other process has the device open.
struct IdleFeedGate {
    seeded: bool,
    consumer_open: bool,
    next_check: Option<Instant>,
}

impl IdleFeedGate {
    fn new() -> Self {
        Self { seeded: false, consumer_open: false, next_check: None }
    }

    fn reset(&mut self) {
        self.seeded = false;
        self.consumer_open = false;
        self.next_check = None;
    }

    fn mark_live(&mut self) {
        self.reset();
    }

    fn mark_idle_written(&mut self) {
        self.seeded = true;
    }

    fn should_write(&mut self, now: Instant, in_use: impl FnOnce() -> Option<bool>) -> bool {
        if !self.seeded {
            return true;
        }
        if self.next_check.is_none_or(|at| now >= at) {
            self.consumer_open = in_use() != Some(false);
            self.next_check = Some(now + IDLE_CONSUMER_CHECK);
        }
        self.consumer_open
    }
}

fn v4l2_worker_loop(stop: &AtomicBool) {
    let mut mapping: Option<SharedFrameMapping> = None;
    let mut device: Option<(fs::File, PathBuf)> = None;
    let mut frames: Option<Frames> = None;
    // The size asked for, and whether the device turned it down.
    let mut request = SizeRequest::default();
    // A size waiting for apps to close the camera, logged once.
    let mut waiting: Option<(u32, u32)> = None;
    let mut next_resize = Instant::now();
    let mut last_live_ts = None;
    let mut idle_gate = IdleFeedGate::new();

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
            idle_gate.reset();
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
            thread::sleep(Duration::from_millis(50));
            continue;
        };

        let (w, h) = frames.size;
        let live_ts = map.read_live_bgrx(w, h, &mut frames.bgrx);
        let live = live_ts.is_some();
        if live && live_ts == last_live_ts {
            thread::sleep(Duration::from_millis(8));
            continue;
        }
        if !live && !idle_gate.should_write(Instant::now(), || camera_in_use(dev_path)) {
            thread::sleep(IDLE_WAIT);
            continue;
        }
        last_live_ts = live_ts;

        let yuyv = if live {
            idle_gate.mark_live();
            bgrx_to_yuyv(&frames.bgrx, w, h, &mut frames.yuyv);
            frames.yuyv.as_slice()
        } else {
            frames.idle.yuyv(map.try_load_phone_name().as_deref(), &mut frames.bgrx, frames.size)
        };
        if dev.write_all(yuyv).is_err() {
            device = None;
            idle_gate.reset();
            thread::sleep(Duration::from_millis(50));
        } else if !live {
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
    }

    #[test]
    fn idle_feed_gate_seeds_once_then_waits_for_consumer() {
        let mut gate = IdleFeedGate::new();
        let t0 = Instant::now();

        let mut probes = 0;
        assert!(gate.should_write(t0, || {
            probes += 1;
            Some(false)
        }));
        assert_eq!(probes, 0, "first idle frame seeds the loopback device without scanning /proc");
        gate.mark_idle_written();

        assert!(!gate.should_write(t0, || {
            probes += 1;
            Some(false)
        }));
        assert_eq!(probes, 1);

        assert!(!gate.should_write(t0 + Duration::from_millis(100), || {
            probes += 1;
            Some(true)
        }));
        assert_eq!(probes, 1, "consumer check is throttled until IDLE_CONSUMER_CHECK elapses");

        assert!(gate.should_write(t0 + IDLE_CONSUMER_CHECK, || {
            probes += 1;
            Some(true)
        }));
        assert_eq!(probes, 2);

        // When /proc cannot be read, keep feeding placeholder frames rather than stalling consumers.
        assert!(gate.should_write(t0 + IDLE_CONSUMER_CHECK * 2, || None));

        // Ending a live stream writes a fresh placeholder immediately.
        gate.mark_live();
        assert!(gate.should_write(t0 + IDLE_CONSUMER_CHECK * 2, || Some(false)));
    }

    #[test]
    fn virtual_camera_handle_starts_and_drops_cleanly() {
        let handle = VirtualCameraHandle::start().expect("should spawn vcam-v4l2 worker");
        drop(handle);
    }
}
