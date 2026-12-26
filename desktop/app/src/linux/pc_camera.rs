// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's webcam for a phone viewing this PC (`mirror.camera`): finds a
//! real capture device, never NectarLink's own virtual camera (the phone's
//! camera on this PC), and reads its picture through GStreamer as BGRx
//! frames for the screen's encoder.

#![allow(unsafe_code)]

use std::{
    fs::OpenOptions,
    io::{BufRead, BufReader, Read},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt, unix::process::CommandExt},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// `_IOR('V', 0, struct v4l2_capability)`, 104 bytes.
const VIDIOC_QUERYCAP: libc::c_ulong = 0x8068_5600;
/// `_IOWR('V', 74, struct v4l2_frmsizeenum)`, 44 bytes.
const VIDIOC_ENUM_FRAMESIZES: libc::c_ulong = 0xC02C_564A;
const V4L2_CAP_VIDEO_CAPTURE: u32 = 0x0000_0001;
const V4L2_CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const V4L2_FRMSIZE_TYPE_DISCRETE: u32 = 1;
const V4L2_PIX_FMT_MJPEG: u32 = 0x4750_4A4D; // 'M' 'J' 'P' 'G'
const V4L2_PIX_FMT_YUYV: u32 = 0x5659_5559; // 'Y' 'U' 'Y' 'V'

/// The largest picture asked of a camera: the phone's view tops out at 1080p.
const MAX_SIZE: (u32, u32) = (1920, 1080);
/// Uncompressed frames fill USB 2 quickly: at most 720p of them.
const MAX_RAW_PIXELS: u32 = 1280 * 720;
/// No frame for this long: the camera was unplugged or taken.
const FRAME_TIMEOUT: Duration = Duration::from_secs(8);
/// Log at most this many GStreamer warning lines, while still draining `stderr`
/// to EOF so the child never dies on `SIGPIPE`.
const MAX_STDERR_WARNINGS: usize = 20;

fn drain_stderr_warnings(stderr: impl Read, mut log: impl FnMut(&str)) {
    let mut reader = BufReader::new(stderr);
    let mut buf = Vec::new();
    for _ in 0..MAX_STDERR_WARNINGS {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                log(&String::from_utf8_lossy(&buf));
            }
        }
    }
    // Keep draining so GStreamer never dies on SIGPIPE after the warning cap.
    let _ = std::io::copy(&mut reader, &mut std::io::sink());
}

#[repr(C)]
struct V4l2Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct V4l2FrmSizeEnum {
    index: u32,
    pixel_format: u32,
    kind: u32,
    /// `discrete` (width, height) or `stepwise` (min_width, max_width,
    /// step_width, min_height, max_height, step_height).
    size: [u32; 6],
    reserved: [u32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Mjpeg,
    Yuyv,
}

/// A webcam and the picture asked of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Camera {
    pub path: PathBuf,
    pub name: String,
    pub format: Format,
    pub width: u32,
    pub height: u32,
}

/// The first webcam on this PC that can stream, or `None`.
pub fn find() -> Option<Camera> {
    let mut nodes: Vec<(u32, PathBuf)> = std::fs::read_dir("/dev")
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let n = name.to_str()?.strip_prefix("video")?.parse().ok()?;
            Some((n, entry.path()))
        })
        .collect();
    nodes.sort();
    nodes.into_iter().find_map(|(_, path)| probe(path))
}

/// Whether this PC has a webcam to share, looked for at most every few
/// seconds: capabilities are refreshed often.
pub fn is_available() -> bool {
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, found)) = *last
        && at.elapsed() < Duration::from_secs(10)
    {
        return found;
    }
    let found = find().is_some() && gst_elements_installed();
    *last = Some((Instant::now(), found));
    found
}

fn gst_elements_installed() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| {
        ["v4l2src", "jpegdec", "videoconvert", "videoscale", "fdsink"].iter().all(|element| {
            crate::platform::run_cmd_timeout(
                "gst-inspect-1.0",
                &["--exists", element],
                Duration::from_secs(2),
            )
            .is_some_and(|out| out.status.success())
        })
    })
}

fn query_capability(fd: libc::c_int) -> Option<V4l2Capability> {
    // SAFETY: `cap` is a plain C struct of the size VIDIOC_QUERYCAP writes.
    let mut cap: V4l2Capability = unsafe { std::mem::zeroed() };
    (unsafe { libc::ioctl(fd, VIDIOC_QUERYCAP, &mut cap) } >= 0).then_some(cap)
}

/// Whether `file` is a device of the v4l2loopback module.
pub(super) fn is_loopback(file: &std::fs::File) -> bool {
    query_capability(file.as_raw_fd()).is_some_and(|cap| c_text(&cap.driver).contains("loopback"))
}

fn probe(path: PathBuf) -> Option<Camera> {
    // Opening a node doesn't start the camera; only streaming does.
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&path).ok()?;
    let fd = file.as_raw_fd();
    let cap = query_capability(fd)?;
    let caps = if cap.capabilities & V4L2_CAP_DEVICE_CAPS != 0 { cap.device_caps } else { cap.capabilities };
    let driver = c_text(&cap.driver);
    let name = c_text(&cap.card);
    // The phone's camera on this PC is NectarLink's own: never back to the phone.
    if caps & V4L2_CAP_VIDEO_CAPTURE == 0
        || driver.contains("loopback")
        || name == crate::platform::vcam::FRIENDLY_NAME
    {
        return None;
    }
    let (format, (width, height)) = best_size(&frame_sizes(fd, V4L2_PIX_FMT_MJPEG), u32::MAX)
        .map(|size| (Format::Mjpeg, size))
        .or_else(|| {
            best_size(&frame_sizes(fd, V4L2_PIX_FMT_YUYV), MAX_RAW_PIXELS).map(|size| (Format::Yuyv, size))
        })?;
    Some(Camera { path, name, format, width, height })
}

fn c_text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
}

/// The sizes a camera streams `pixel_format` at; empty if it doesn't.
fn frame_sizes(fd: libc::c_int, pixel_format: u32) -> Vec<(u32, u32)> {
    let mut sizes = Vec::new();
    for index in 0..64 {
        let mut e = V4l2FrmSizeEnum { index, pixel_format, kind: 0, size: [0; 6], reserved: [0; 2] };
        // SAFETY: `e` is a plain C struct of the size VIDIOC_ENUM_FRAMESIZES reads and writes.
        if unsafe { libc::ioctl(fd, VIDIOC_ENUM_FRAMESIZES, &mut e) } < 0 {
            break;
        }
        if e.kind == V4L2_FRMSIZE_TYPE_DISCRETE {
            sizes.push((e.size[0], e.size[1]));
        } else {
            // Continuous or stepwise: min, max and step for width, then height.
            let [min_w, max_w, step_w, min_h, max_h, step_h] = e.size;
            sizes.extend(stepwise_sizes((min_w, max_w, step_w), (min_h, max_h, step_h)));
            break;
        }
    }
    sizes
}

/// Sizes a stepwise (or continuous) range really has, each `(min, max, step)`:
/// the largest within 1080p, 720p and 480p, on the steps from the minimum, and the minimum.
fn stepwise_sizes(width: (u32, u32, u32), height: (u32, u32, u32)) -> Vec<(u32, u32)> {
    // The largest of `min + k * step` up to `cap` and `max`, if the range reaches it.
    fn snap((min, max, step): (u32, u32, u32), cap: u32) -> Option<u32> {
        let top = max.min(cap);
        (min > 0 && top >= min).then(|| min + (top - min) / step.max(1) * step.max(1))
    }
    let mut sizes = Vec::new();
    for (cap_w, cap_h) in [MAX_SIZE, (1280, 720), (640, 480)] {
        if let (Some(w), Some(h)) = (snap(width, cap_w), snap(height, cap_h))
            && !sizes.contains(&(w, h))
        {
            sizes.push((w, h));
        }
    }
    if width.0 > 0 && height.0 > 0 && !sizes.contains(&(width.0, height.0)) {
        sizes.push((width.0, height.0));
    }
    sizes
}

/// The largest size within 1080p and `max_pixels`; the smallest when none is.
fn best_size(sizes: &[(u32, u32)], max_pixels: u32) -> Option<(u32, u32)> {
    let fits =
        |&&(w, h): &&(u32, u32)| w <= MAX_SIZE.0 && h <= MAX_SIZE.1 && w.saturating_mul(h) <= max_pixels;
    let area = |&&(w, h): &&(u32, u32)| u64::from(w) * u64::from(h);
    let usable = sizes.iter().filter(|(w, h)| *w > 0 && *h > 0);
    usable.clone().filter(fits).max_by_key(area).or_else(|| usable.min_by_key(area)).copied()
}

/// gst-launch's arguments: `camera`'s picture as raw BGRx frames of
/// `dst_w` x `dst_h` on its stdout.
fn pipeline_args(camera: &Camera, (dst_w, dst_h): (u32, u32)) -> Vec<String> {
    let mut args: Vec<String> =
        vec!["-q".into(), "v4l2src".into(), format!("device={}", camera.path.display())];
    match camera.format {
        Format::Mjpeg => args.extend([
            "!".into(),
            format!("image/jpeg,width={},height={}", camera.width, camera.height),
            "!".into(),
            "jpegdec".into(),
        ]),
        Format::Yuyv => args.extend([
            "!".into(),
            format!("video/x-raw,format=YUY2,width={},height={}", camera.width, camera.height),
        ]),
    }
    args.extend(
        [
            "!",
            "videoconvert",
            "!",
            "videoscale",
            "!",
            &format!("video/x-raw,format=BGRx,width={dst_w},height={dst_h}"),
            "!",
            "fdsink",
            "fd=1",
            "sync=false",
        ]
        .map(str::to_owned),
    );
    args
}

/// The camera's newest picture. Its buffers go round between the camera, this
/// and the encoder, so no picture is copied.
#[derive(Default)]
struct Latest {
    /// When the last one came.
    at: Option<Instant>,
    /// Not taken yet.
    fresh: bool,
    pixels: Vec<u8>,
}

impl Latest {
    fn put(&mut self, pixels: &mut Vec<u8>) {
        std::mem::swap(&mut self.pixels, pixels);
        self.at = Some(Instant::now());
        self.fresh = true;
    }

    /// Swaps the newest picture into `pixels`; false when that one was taken already.
    fn take(&mut self, pixels: &mut Vec<u8>) -> bool {
        let fresh = std::mem::take(&mut self.fresh);
        if fresh {
            std::mem::swap(&mut self.pixels, pixels);
        }
        fresh
    }
}

/// A webcam streaming to the phone. The camera turns off when it's dropped.
pub struct CameraCapture {
    child: Child,
    latest: Arc<Mutex<Latest>>,
    started: Instant,
}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl CameraCapture {
    /// Starts `camera`, scaled to `size`.
    pub fn start(camera: &Camera, size: (u32, u32)) -> anyhow::Result<Self> {
        let mut cmd = Command::new("gst-launch-1.0");
        cmd.args(pipeline_args(camera, size))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: runs in the child between fork and exec, and only makes an
        // async-signal-safe system call.
        unsafe {
            cmd.pre_exec(|| {
                let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;
        let mut stdout = child.stdout.take().expect("GStreamer stdout is piped");
        let stderr = child.stderr.take().expect("GStreamer stderr is piped");
        let latest = Arc::new(Mutex::new(Latest::default()));
        let slot = Arc::clone(&latest);
        let frame_bytes = (size.0 as usize) * (size.1 as usize) * 4;
        let spawned = std::thread::Builder::new().name("pc-camera-log".into()).spawn(move || {
            drain_stderr_warnings(stderr, |line| {
                tracing::warn!(detail = %line, "GStreamer webcam capture");
            });
        });
        let spawned = spawned.and_then(|_| {
            std::thread::Builder::new().name("pc-camera-reader".into()).spawn(move || {
                let mut buf = vec![0u8; frame_bytes];
                while stdout.read_exact(&mut buf).is_ok() {
                    for px in buf.as_chunks_mut::<4>().0 {
                        px[3] = 0xFF;
                    }
                    slot.lock().unwrap_or_else(|e| e.into_inner()).put(&mut buf);
                    buf.resize(frame_bytes, 0);
                }
            })
        });
        if let Err(error) = spawned {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
        tracing::info!(camera = %camera.name, format = ?camera.format, camera.width, camera.height,
            "streaming this PC's webcam to the phone");
        Ok(Self { child, latest, started: Instant::now() })
    }

    /// The latest picture into `bgra`: `Ok(false)` while there's no new one.
    pub fn capture(&mut self, bgra: &mut Vec<u8>) -> anyhow::Result<bool> {
        if let Some(status) = self.child.try_wait()? {
            anyhow::bail!("the webcam stopped ({status}); another app may be using it");
        }
        let mut latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        match latest.at {
            Some(at) if at.elapsed() >= FRAME_TIMEOUT => {
                anyhow::bail!("the webcam stopped sending pictures")
            }
            Some(_) => Ok(latest.take(bgra)),
            None if self.started.elapsed() >= FRAME_TIMEOUT => anyhow::bail!("the webcam sent no picture"),
            None => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_handed_over_once() {
        let (mut latest, mut camera, mut encoder) = (Latest::default(), vec![1; 4], vec![0; 4]);
        assert!(!latest.take(&mut encoder));
        latest.put(&mut camera);
        assert!(latest.take(&mut encoder));
        assert_eq!(encoder, [1; 4]);
        assert!(!latest.take(&mut encoder), "nothing new");
        assert_eq!(encoder, [1; 4], "and the last one stays");
        latest.put(&mut vec![2; 4]);
        latest.put(&mut vec![3; 4]);
        assert!(latest.take(&mut encoder));
        assert_eq!(encoder, [3; 4], "the newest");
    }

    #[test]
    fn a_stepwise_range_gives_sizes_on_its_steps() {
        // 160x120 up to 4096x2160 in steps of 16x8: 1080p, 720p and 480p are on the steps.
        let sizes = stepwise_sizes((160, 4096, 16), (120, 2160, 8));
        assert_eq!(sizes, [(1920, 1080), (1280, 720), (640, 480), (160, 120)]);
        // Steps that miss 1080p land below it, never above or off the grid.
        let sizes = stepwise_sizes((100, 3000, 300), (100, 2000, 300));
        assert_eq!(sizes[0], (1900, 1000));
        assert!(sizes.iter().all(|&(w, h)| (w - 100) % 300 == 0 && (h - 100) % 300 == 0));
        // A range that starts above 1080p has only its minimum.
        assert_eq!(stepwise_sizes((2560, 3840, 1), (1440, 2160, 1)), [(2560, 1440)]);
        // Continuous (step 1) up to 720p.
        assert_eq!(stepwise_sizes((320, 1280, 1), (240, 720, 1)), [(1280, 720), (640, 480), (320, 240)]);
        assert_eq!(best_size(&stepwise_sizes((320, 1280, 1), (240, 720, 1)), u32::MAX), Some((1280, 720)));
    }

    #[test]
    fn picks_the_largest_size_within_1080p() {
        let sizes = [(640, 480), (1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)];
        assert_eq!(best_size(&sizes, u32::MAX), Some((1920, 1080)));
        assert_eq!(best_size(&sizes, MAX_RAW_PIXELS), Some((1280, 720)), "raw frames stop at 720p");
        assert_eq!(
            best_size(&[(3840, 2160), (2560, 1440)], u32::MAX),
            Some((2560, 1440)),
            "else the smallest"
        );
        assert_eq!(best_size(&[], u32::MAX), None);
    }

    #[test]
    fn the_pipeline_decodes_mjpeg_and_scales_to_the_stream() {
        let camera = Camera {
            path: "/dev/video1".into(),
            name: "Webcam".into(),
            format: Format::Mjpeg,
            width: 1920,
            height: 1080,
        };
        let args = pipeline_args(&camera, (1280, 720)).join(" ");
        assert_eq!(
            args,
            "-q v4l2src device=/dev/video1 ! image/jpeg,width=1920,height=1080 ! jpegdec ! videoconvert ! \
             videoscale ! video/x-raw,format=BGRx,width=1280,height=720 ! fdsink fd=1 sync=false"
        );
        let raw =
            pipeline_args(&Camera { format: Format::Yuyv, width: 640, height: 480, ..camera }, (640, 480));
        assert!(raw.join(" ").contains("video/x-raw,format=YUY2,width=640,height=480 ! videoconvert"));
    }

    #[test]
    fn struct_sizes_match_the_kernel() {
        assert_eq!(std::mem::size_of::<V4l2Capability>(), 104);
        assert_eq!(std::mem::size_of::<V4l2FrmSizeEnum>(), 44);
    }

    #[test]
    fn stderr_drain_caps_warnings_without_closing_pipe() {
        // Start with non-UTF-8 bytes, emit >20 lines, and write >1 MiB so even
        // 64 KiB-page Linux kernels hit SIGPIPE if the reader closes early.
        let mut child = Command::new("sh")
            .args([
                "-c",
                "printf '\\377non-utf8\\n' >&2; i=0; while [ $i -lt 30 ]; do printf 'warn-%02d\\n' $i >&2; i=$((i+1)); done; head -c 1100000 /dev/zero >&2; printf ok",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sh");
        let stderr = child.stderr.take().expect("piped stderr");
        let mut stdout = child.stdout.take().expect("piped stdout");
        let reader = std::thread::spawn(move || {
            let mut logged = Vec::new();
            drain_stderr_warnings(stderr, |line| logged.push(line.to_owned()));
            logged
        });
        let mut out = String::new();
        stdout.read_to_string(&mut out).expect("read stdout");
        let status = child.wait().expect("wait child");
        let logged = reader.join().expect("join stderr reader");
        assert!(status.success(), "child should not die from SIGPIPE: {status}");
        assert_eq!(out, "ok");
        assert_eq!(logged.len(), MAX_STDERR_WARNINGS);
        assert!(logged[0].contains("non-utf8"));
        assert_eq!(logged[1], "warn-00");
        assert_eq!(logged[MAX_STDERR_WARNINGS - 1], "warn-18");
    }
}
