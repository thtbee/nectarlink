// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A virtual monitor from a display driver, through the app's own capture and
//! encoders: is it listed, does its picture come, how late, and what happens
//! when it's taken away. It needs a PC that has one and nothing to lose, so it
//! only runs in `.github/workflows/monitor-trial.yml`, which installs a driver
//! on a throwaway runner. What it measures there, without a graphics card, is
//! the worst case.

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND},
        Graphics::Gdi::{
            CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, CreateSolidBrush, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
            DISPLAY_DEVICEW, DM_PELSHEIGHT, DM_PELSWIDTH, DM_POSITION, ENUM_CURRENT_SETTINGS,
            EnumDisplayDevicesW, EnumDisplaySettingsW, FillRect, GdiFlush, GetMonitorInfoW, MONITORINFOEXW,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
            SW_SHOWNOACTIVATE, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
    core::{PCWSTR, w},
};

use super::*;
use platform::{
    displays::{self, Display},
    extra_monitor,
};

/// The adapter's name in Windows, as its INF gives it.
const DRIVER: &str = "Virtual Display Driver";

/// `NECTARLINK_TRIAL_SIZE`, such as `3840x2160`.
fn wanted_size() -> (u32, u32) {
    let size = std::env::var("NECTARLINK_TRIAL_SIZE").expect("NECTARLINK_TRIAL_SIZE");
    let (w, h) = size.split_once('x').expect("<width>x<height>");
    (w.parse().unwrap(), h.parse().unwrap())
}

/// Gives the driver's monitor that size, to the right of the others.
fn set_size((width, height): (u32, u32)) {
    let right = displays::list().iter().map(|d| d.rect.right).max().unwrap_or(0);
    for index in 0..32 {
        let mut device = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        // SAFETY: `device` says its size, and outlives the call.
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), index, &mut device, 0) }.as_bool() {
            break;
        }
        let text = |wide: &[u16]| String::from_utf16_lossy(wide).trim_end_matches('\0').to_owned();
        println!("adapter {index}: {} ({})", text(&device.DeviceString), text(&device.DeviceName));
        if !text(&device.DeviceString).contains(DRIVER) {
            continue;
        }
        let now = displays::list().into_iter().find(|d| (d.width(), d.height()) == (width, height));
        if now.is_some_and(|d| !d.primary) {
            return;
        }
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        mode.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_POSITION;
        mode.dmPelsWidth = width;
        mode.dmPelsHeight = height;
        mode.Anonymous1.Anonymous2.dmPosition.x = right;
        // SAFETY: a mode of the size it says, for a device Windows just named.
        let changed = unsafe {
            ChangeDisplaySettingsExW(
                PCWSTR(device.DeviceName.as_ptr()),
                Some(&mode),
                None,
                CDS_UPDATEREGISTRY,
                None,
            )
        };
        println!("setting {width}x{height}: {}", changed.0);
        assert_eq!(changed, DISP_CHANGE_SUCCESSFUL, "Windows didn't take {width}x{height}");
        std::thread::sleep(Duration::from_secs(3));
        return;
    }
    panic!("{DRIVER} isn't among this PC's display adapters");
}

/// The driver's monitor at the wanted size, as the app lists it for a viewer.
fn virtual_monitor() -> Display {
    platform::browser::use_physical_pixels();
    let size = wanted_size();
    set_size(size);
    let listed = displays::list();
    for display in &listed {
        println!(
            "monitor {}: {}x{} at {},{}{}",
            display.id(),
            display.width(),
            display.height(),
            display.rect.left,
            display.rect.top,
            if display.primary { ", main" } else { "" }
        );
    }
    for said in displays::what_windows_says() {
        println!("WINDOWS {said}");
    }
    let labels = displays::labels(&listed);
    for (display, label) in listed.iter().zip(&labels) {
        println!("RESULT monitor {} main={} {label:?}", display.id(), display.primary);
    }
    let found = listed.iter().copied().find(|d| !d.primary && (d.width(), d.height()) == size);
    let found = found.expect("the virtual monitor is in the list the app gives a viewer");
    assert_eq!(displays::for_capture(Some(found.id())), Some(found), "a viewer can pick it");
    let of = |display: Display| labels[listed.iter().position(|d| *d == display).unwrap()].clone();
    let label = of(found);
    assert_eq!(label.is_virtual, Some(true), "the app knows it for a virtual one");
    assert!(label.number.is_some() && label.name.is_some(), "it has a number and a name: {label:?}");
    // The runner is a virtual machine: its own monitor can be anything but one of a driver's.
    let own = listed.iter().copied().find(|d| d.primary).expect("the runner's own monitor");
    assert_ne!(of(own).is_virtual, Some(true), "the runner's own isn't taken for one");
    // Sent as the list goes to a viewer, which then picks a monitor as its window does.
    let told = listed.iter().zip(&labels).map(|(d, label)| nectarlink_core::MirrorDisplay {
        id: d.id(),
        width: d.width(),
        height: d.height(),
        primary: d.primary,
        preview: Vec::new(),
        number: label.number,
        name: label.name.clone(),
        is_virtual: label.is_virtual,
    });
    let picked = crate::mirror::first_choice_for_a_monitor(told.collect());
    println!("RESULT monitor mode picks {picked:?}, the virtual one is {}", found.id());
    assert_eq!(picked, Some(found.id()), "monitor mode takes it");
    found
}

/// A window over a whole monitor, painted in one colour at a time.
struct Sheet(HWND, RECT);

impl Sheet {
    fn over(rect: RECT) -> Sheet {
        // SAFETY: a window of a system class on this thread, taken away with the sheet.
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                PCWSTR::null(),
                WS_POPUP,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                None,
                None,
                None,
                None,
            )
            .expect("a window on the monitor");
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            Sheet(window, rect)
        }
    }

    fn paint(&self, white: bool) {
        let all =
            RECT { left: 0, top: 0, right: self.1.right - self.1.left, bottom: self.1.bottom - self.1.top };
        // SAFETY: a brush and a device context made, used and given back here.
        unsafe {
            let dc = GetDC(Some(self.0));
            let brush = CreateSolidBrush(COLORREF(if white { 0x00FF_FFFF } else { 0 }));
            FillRect(dc, &all, brush);
            let _ = DeleteObject(brush.into());
            let _ = ReleaseDC(Some(self.0), dc);
            let _ = GdiFlush();
        }
    }

    fn pump(&self) {
        let mut message = MSG::default();
        // SAFETY: this thread's own messages.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: this thread's own window.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// How the picture gets from the monitor to the encoder.
enum Source {
    /// Desktop duplication, on the graphics card all the way.
    Gpu { capture: Box<DxgiScreenCapture>, nv12: Option<GpuFrameConverter> },
    /// GDI and the processor: what's left without one.
    Cpu { bgra: Vec<u8>, nv12: Vec<u8> },
}

/// One picture from capture to a viewer's decoder on this PC.
struct Path {
    source: Source,
    area: RECT,
    size: (u32, u32),
    encoder: ScreenEncoder,
    decoder: platform::h264::Decoder,
    started: Instant,
    stop: AtomicBool,
}

impl Path {
    fn gpu(display: Display, size: (u32, u32)) -> Result<Path, String> {
        let capture = DxgiScreenCapture::new(Some(display.rect)).map_err(|e| format!("duplication: {e}"))?;
        let (device, luid) = (capture.device().clone(), capture.adapter_luid());
        let encoder = ScreenEncoder::new_gpu("h264", size.0, size.1, 60, 20_000_000, &device, luid)
            .map_err(|e| format!("GPU encoder: {e}"))?;
        Path::with(Source::Gpu { capture: Box::new(capture), nv12: None }, display.rect, size, encoder)
    }

    fn cpu(display: Display, size: (u32, u32)) -> Result<Path, String> {
        let encoder = new_pc_encoder("h264", size.0, size.1, 60, 20_000_000)?;
        Path::with(Source::Cpu { bgra: Vec::new(), nv12: Vec::new() }, display.rect, size, encoder)
    }

    fn with(source: Source, area: RECT, size: (u32, u32), encoder: ScreenEncoder) -> Result<Path, String> {
        let decoder = platform::h264::Decoder::new_for_codec("h264").map_err(|e| e.to_string())?;
        let (started, stop) = (Instant::now(), AtomicBool::new(false));
        Ok(Path { source, area, size, encoder, decoder, started, stop })
    }

    /// Captures, encodes and decodes once: how light the middle of what came
    /// out is, `None` when nothing did, and an error when capture is lost.
    fn step(&mut self) -> Result<Option<u8>, String> {
        let (w, h) = self.size;
        let hns = (self.started.elapsed().as_micros() * 10) as i64;
        let packets = match &mut self.source {
            Source::Gpu { capture, nv12 } => {
                let device = capture.device().clone();
                let Some(picture) = capture.acquire_texture().map_err(|e| format!("capture: {e}"))? else {
                    return Ok(None);
                };
                let frame =
                    convert_to_gpu_nv12(nv12, &device, picture.texture, w, h).map_err(|e| e.to_string())?;
                encode_gpu_frame(&mut self.encoder, frame, hns, 166_666, &self.stop)
            }
            Source::Cpu { bgra, nv12 } => {
                if !capture_shown(Some(self.area), w, h, bgra) {
                    return Err("capture: GDI gave no picture".into());
                }
                bgra_to_nv12(bgra, w as usize, h as usize, nv12);
                self.encoder.encode(nv12, hns, 166_666, &self.stop)
            }
        }
        .map_err(|e| format!("encoder: {e}"))?;
        let mut light = None;
        for (_, data) in packets {
            for picture in self.decoder.decode(&data, hns as u64 / 10).map_err(|e| e.to_string())? {
                let middle = picture.stride * (h as usize / 2) + w as usize / 2;
                light = Some(picture.nv12[middle]);
            }
        }
        Ok(light)
    }

    /// Milliseconds from a change on the monitor to its picture out of the decoder.
    fn delays(&mut self, sheet: &Sheet) -> Result<Vec<u128>, String> {
        let mut delays = Vec::new();
        let until = Instant::now() + Duration::from_secs(20);
        let mut white = false;
        while delays.len() < 60 && Instant::now() < until {
            white = !white;
            let painted = Instant::now();
            sheet.paint(white);
            while painted.elapsed() < Duration::from_secs(5) {
                sheet.pump();
                if self.step()?.is_some_and(|light| (light > 125) == white) {
                    delays.push(painted.elapsed().as_millis());
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            // At no fixed beat with the monitor's refresh.
            std::thread::sleep(Duration::from_millis(20 + delays.len() as u64 % 17));
        }
        Ok(delays)
    }
}

#[test]
#[ignore = "needs a virtual monitor: monitor-trial.yml"]
fn a_virtual_monitor_is_listed_and_its_picture_comes() {
    let display = virtual_monitor();
    let size = dimensions_within(display.width(), display.height(), MAX_MONITOR_EDGE, MAX_MONITOR_EDGE);
    assert_eq!(size, wanted_size(), "pixel for pixel");
    let sheet = Sheet::over(display.rect);
    std::thread::sleep(Duration::from_secs(1));
    let mut worked = 0;
    for (name, path) in [("gpu", Path::gpu(display, size)), ("cpu", Path::cpu(display, size))] {
        let measured = path.and_then(|mut path| {
            let backend = path.encoder.info.name.clone();
            path.delays(&sheet).map(|delays| (backend, delays))
        });
        match measured {
            Ok((backend, mut delays)) if delays.len() >= 5 => {
                delays.sort_unstable();
                let at = |percent: usize| delays[(delays.len() - 1) * percent / 100];
                println!(
                    "RESULT {name} {}x{} encoder={backend:?} changes={} median_ms={} p95_ms={} worst_ms={}",
                    size.0,
                    size.1,
                    delays.len(),
                    at(50),
                    at(95),
                    at(100)
                );
                worked += 1;
            }
            Ok((_, delays)) => println!("RESULT {name} only {} changes came through", delays.len()),
            Err(error) => println!("RESULT {name} unavailable: {error}"),
        }
    }
    assert!(worked > 0, "no way of capturing it gave a picture");
}

/// What nobody looks at goes off the desktop and comes back, also when NectarLink was
/// closed meanwhile, and the PC's own monitor hears nothing of it (#1808).
#[test]
#[ignore = "needs a virtual monitor: monitor-trial.yml"]
fn an_unused_virtual_monitor_goes_and_comes_back() {
    let stop = AtomicBool::new(false);
    let display = virtual_monitor();
    let known = displays::known(display).expect("Windows says what it is");
    let own = displays::for_capture(None).expect("the main monitor");
    let own_known = displays::known(own).expect("Windows says what the main one is");
    let own_mode = refresh_and_size(own);
    let is_as_it_was = |when: &str| {
        let now = displays::for_capture(None).expect("the main monitor");
        assert_eq!((now.rect, refresh_and_size(now)), (own.rect, own_mode), "the main monitor {when}");
        assert_eq!(displays::known(now).map(|k| k.monitor), Some(own_known.monitor.clone()), "{when}");
    };
    let goes = |round: &str| {
        let started = Instant::now();
        extra_monitor::leave();
        println!("RESULT {round}: off the desktop after_ms={}", started.elapsed().as_millis());
        assert!(displays::by_monitor(&known.monitor).is_none(), "{round}: it's off the desktop");
        assert_eq!(displays::list().len(), 1, "{round}");
        is_as_it_was(round);
        let away = extra_monitor::away(&displays::list());
        assert_eq!(away.len(), 1, "{round}: a viewer still has it to pick");
        assert_eq!((&away[0].monitor, &away[0].name), (&known.monitor, &known.label.name));
        away[0].id
    };
    let comes_back = |round: &str, id: u32| {
        let started = Instant::now();
        let back = extra_monitor::for_capture(Some(id), &stop).expect("it comes back");
        println!("RESULT {round}: back after_ms={}", started.elapsed().as_millis());
        assert_eq!(back.rect, display.rect, "{round}: at its size and in its place");
        assert_eq!(extra_monitor::id_of(back), id, "{round}: a viewer knows it by the same ID");
        assert_eq!(displays::known(back).map(|k| k.monitor), Some(known.monitor.clone()));
        assert!(extra_monitor::away(&displays::list()).is_empty());
        is_as_it_was(round);
    };

    // The main monitor never goes, whoever says that it was one of these.
    extra_monitor::used(own);
    extra_monitor::leave();
    is_as_it_was("asked to go itself");
    assert!(displays::by_monitor(&known.monitor).is_some(), "nobody used that one yet");

    extra_monitor::used(display);
    let id = goes("first");
    assert_eq!(id, display.id());
    comes_back("first", id);
    goes("again");
    extra_monitor::start_anew();
    let id = extra_monitor::away(&displays::list())[0].id;
    comes_back("after a restart", id);
    assert!(extra_monitor::for_capture(Some(id), &stop).is_some(), "and it's simply there now");

    // Uninstalled while it's off: whoever has it finds it on the desktop.
    goes("before an uninstall");
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join(extra_monitor::FILE), extra_monitor::kept()).unwrap();
    extra_monitor::give_back_uninstalled(data.path());
    let until = Instant::now() + Duration::from_secs(5);
    while displays::by_monitor(&known.monitor).is_none() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(displays::by_monitor(&known.monitor).map(|d| d.rect), Some(display.rect), "uninstalled");
    is_as_it_was("after an uninstall");
    // Going back to an older version: it's back, and left alone from then on.
    extra_monitor::used(displays::by_monitor(&known.monitor).unwrap());
    goes("before going back");
    extra_monitor::give_back();
    assert_eq!(displays::by_monitor(&known.monitor).map(|d| d.rect), Some(display.rect), "went back");
    extra_monitor::leave();
    assert!(displays::by_monitor(&known.monitor).is_some(), "it stays while the updater works");

    // Its picture comes as before.
    let back = displays::by_monitor(&known.monitor).unwrap();
    let mut path = Path::cpu(back, (back.width(), back.height())).unwrap();
    assert!((0..60).any(|_| path.step().is_ok_and(|light| light.is_some())), "its picture");
}

/// How `display` is set up now: its size and refresh rate.
fn refresh_and_size(display: Display) -> (u32, u32, u32) {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    // SAFETY: both say their size and outlive the calls; the name is the one just written.
    let known = unsafe {
        GetMonitorInfoW(display.monitor, (&raw mut info).cast()).as_bool()
            && EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode)
                .as_bool()
    };
    assert!(known, "Windows says how a monitor is set up");
    (mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency)
}

/// `NECTARLINK_TRIAL_NEFCON` is the tool that installed the driver, and takes its device away.
#[test]
#[ignore = "needs a virtual monitor: monitor-trial.yml"]
fn capture_ends_when_the_virtual_monitor_goes() {
    let nefcon = std::env::var("NECTARLINK_TRIAL_NEFCON").expect("NECTARLINK_TRIAL_NEFCON");
    let display = virtual_monitor();
    let size = (display.width(), display.height());
    let mut path = Path::gpu(display, size)
        .or_else(|error| {
            println!("GPU capture unavailable ({error}); through the processor");
            Path::cpu(display, size)
        })
        .expect("a way to capture it");
    for _ in 0..10 {
        path.step().expect("a picture while it's there");
    }
    let started = Instant::now();
    let removing = std::thread::spawn(move || {
        std::process::Command::new(nefcon).args(["remove", r"Root\MttVDD"]).status()
    });
    let mut lost = None;
    // What the capture loop does for each frame: the monitor first, then its picture.
    while display.current_area().is_some() {
        assert!(started.elapsed() < Duration::from_secs(60), "the monitor is still there");
        let step = Instant::now();
        if let Err(error) = path.step() {
            lost.get_or_insert_with(|| (started.elapsed().as_millis(), error));
        }
        assert!(step.elapsed() < Duration::from_secs(10), "a frame hung while the monitor went away");
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("RESULT removed after_ms={} capture_lost={lost:?}", started.elapsed().as_millis());
    // 3010: Windows would like a restart.
    let code = removing.join().unwrap().expect("nefcon runs").code();
    assert!(matches!(code, Some(0 | 3010)), "nefcon says {code:?}");
    let closing = Instant::now();
    drop(path);
    assert!(closing.elapsed() < Duration::from_secs(10), "closing the capture hung");
    assert!(displays::for_capture(Some(display.id())).is_none(), "its ID stands for no other monitor");
    // The PC's own monitor is shared as before.
    let main = displays::for_capture(None).expect("the main monitor");
    let mut own = Path::cpu(main, target_dimensions(main.width(), main.height(), 1920)).unwrap();
    assert!((0..60).any(|_| own.step().is_ok_and(|light| light.is_some())), "the main monitor's picture");
}
