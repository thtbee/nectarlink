// SPDX-License-Identifier: MPL-2.0
//! Files between two devices on a Wi-Fi network in software ([`air`]): this
//! app's own transfer, with any transport settings, beside LocalSend (HTTPS
//! over the kernel's TCP) on the same network. How to run it, and what it
//! found: docs/technical/transfer-speed.md.
//!
//! - `NECTARLINK_WIFI_AIR`: the networks, by name, comma-separated (all). One can be
//!   changed: `home:phy=4800:queue=500`.
//! - `NECTARLINK_WIFI_WITH`: what to compare, `;`-separated: `localsend`, or
//!   [`settings`] (`cubic`, `steady,nogso`, `newreno,window=4`).
//! - `NECTARLINK_WIFI_FILES`: `big`, `medium` and `small`, comma-separated.
//! - `NECTARLINK_WIFI_WAY`: `up` (phone to PC), `down`, or both.
//! - `NECTARLINK_WIFI_RUNS`: how many times each (3).
//! - `NECTARLINK_WIFI_BESIDE`: another app's TCP download runs too, from two seconds
//!   before: `same` goes the transfer's way, through the same queues; `own` goes the other
//!   way, so they share the air but no queue, as with an access point that has one per device; its speed alone and beside the transfer
//!   is a column of its own.

#[path = "air.rs"]
mod air;
#[path = "mirror.rs"]
mod mirror;

use std::{
    io::{Read, Write},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

use air::{Air, Host, Relay, cpu_of};
use nectarlink_core::TransportTuning;

use super::*;

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn airs() -> Vec<Air> {
    let home = Air { delay: ms(1), jitter: ms(1), retry: 0.05, ..Air::default() };
    vec![
        // A phone and a PC on one Wi-Fi 6 access point (160 MHz).
        Air { name: "home", ..home },
        // The PC on a cable: half the air time.
        Air { name: "wired-pc", pc_wired: true, phy_mbps: 1200.0, ..home },
        // Farther off: slower, and with more sent again.
        Air { name: "far", phy_mbps: 1200.0, retry: 0.15, delay: ms(3), jitter: ms(4), ..home },
        Air { name: "loss-0.1", loss: 0.001, burst: 1.0, ..home },
        Air { name: "bursts-0.1", loss: 0.001, burst: 20.0, ..home },
        Air { name: "bursts-1", loss: 0.01, burst: 20.0, ..home },
        Air { name: "reorder", reorder: 0.005, ..home },
        // The radio looks at other channels, or a neighbour talks.
        Air { name: "stalls", stall: ms(60), stall_every: ms(700), ..home },
        Air { name: "short-queue", queue: 250, ..home },
        // Not Wi-Fi: about what a phone on 4G gets, with the queue mobile networks have.
        Air {
            name: "mobile",
            pc_wired: true,
            phy_mbps: 50.0,
            delay: ms(25),
            jitter: ms(10),
            queue: 1000,
            ..Air::default()
        },
    ]
}

fn list(var: &str, default: &str, by: char) -> Vec<String> {
    let text = std::env::var(var).unwrap_or_else(|_| default.into());
    text.split(by).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
}

/// `default`, a controller's name, `window=` (MB) and `nogso`, comma-separated.
fn settings(spec: &str) -> TransportTuning {
    let part = |key: &str| spec.split(',').find_map(|p| p.trim().strip_prefix(key));
    let named = spec.split(',').next();
    let mut tuning = TransportTuning::parse(named, part("window="));
    tuning.segmentation_offload = part("nogso").is_none();
    tuning
}

/// Two devices, each on its own network and runtime.
struct Two {
    pc: Arc<Node>,
    phone: Arc<Node>,
    dirs: [TempDir; 2],
}

/// The capabilities an app adds to the core's, and the app.
type App = (&'static [&'static str], Arc<dyn Platform>);

struct Sides {
    pc: tokio::runtime::Runtime,
    phone: tokio::runtime::Runtime,
}

impl Sides {
    fn start(&self, tuning: Option<TransportTuning>) -> Two {
        self.start_as(tuning, [(&[], Arc::new(Clipboard)), (&[], Arc::new(Clipboard))])
    }

    /// With what the PC's and the phone's apps offer and do.
    fn start_as(&self, tuning: Option<TransportTuning>, [pc, phone]: [App; 2]) -> Two {
        let node = |rt: &tokio::runtime::Runtime, name: &str, kind, (offers, app): App| {
            let dir = TempDir::new().unwrap();
            let mut cfg = config(&dir, name, kind);
            cfg.capabilities.extend(offers.iter().map(|c| (*c).to_owned()));
            if let Some(tuning) = tuning {
                cfg.transport = tuning;
            }
            let node = rt.block_on(rt.spawn(Node::start(cfg, app))).unwrap().unwrap();
            (Arc::new(node), dir)
        };
        let (pc, pc_dir) = node(&self.pc, "Bench PC", DeviceKind::Desktop, pc);
        let (phone, phone_dir) = node(&self.phone, "Bench Phone", DeviceKind::Phone, phone);
        Two { pc, phone, dirs: [pc_dir, phone_dir] }
    }

    fn pair(&self, two: &Two) {
        let (pc, phone) = (two.pc.clone(), two.phone.clone());
        let mut events = pc.events();
        let uri =
            self.pc.block_on(self.pc.spawn(async move { pc.pairing_start_qr().await.unwrap() })).unwrap();
        let link = uri.to_uri();
        self.phone
            .block_on(self.phone.spawn(async move { phone.pairing_join(&link).await.map(|_| ()).unwrap() }))
            .unwrap();
        let id = two.phone.device_id();
        self.pc.block_on(wait(&mut events, Duration::from_secs(20), |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if *device == id => Some(()),
            _ => None,
        }));
    }

    fn rt(&self, pc: bool) -> &tokio::runtime::Runtime {
        if pc { &self.pc } else { &self.phone }
    }
}

#[derive(Default, Clone)]
struct Run {
    first: f64,
    total: f64,
    steady: f64,
    cpu: [f64; 2],
    /// Another app's round trips meanwhile, in ms.
    other: Vec<f64>,
    /// Small messages on the same connection meanwhile, in ms.
    ours: Vec<f64>,
    /// Another app's TCP download, in MB/s: alone, then meanwhile.
    beside: [f64; 2],
}

/// Round trips of small packets that aren't the transfer's, every 10 ms.
fn echo(pc: &Host, phone: &Host, stop: &AtomicBool) -> Vec<f64> {
    std::thread::scope(|s| {
        s.spawn(|| {
            phone.enter();
            let sock = std::net::UdpSocket::bind("10.77.0.2:7007").unwrap();
            sock.set_read_timeout(Some(ms(200))).unwrap();
            let mut buf = [0u8; 100];
            while !stop.load(Ordering::Relaxed) {
                if let Ok((n, from)) = sock.recv_from(&mut buf) {
                    let _ = sock.send_to(&buf[..n], from);
                }
            }
        });
        s.spawn(|| {
            pc.enter();
            let sock = std::net::UdpSocket::bind("10.77.0.1:0").unwrap();
            sock.connect("10.77.0.2:7007").unwrap();
            let start = Instant::now();
            let mut rtts = Vec::new();
            let mut buf = [0u8; 100];
            while !stop.load(Ordering::Relaxed) {
                let _ = sock.send(&(start.elapsed().as_nanos() as u64).to_le_bytes());
                let next = Instant::now() + ms(10);
                while let Some(left) = next.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
                    sock.set_read_timeout(Some(left)).unwrap();
                    if sock.recv(&mut buf).is_ok() {
                        let sent = u64::from_le_bytes(buf[..8].try_into().unwrap());
                        rtts.push((start.elapsed().as_nanos() as u64 - sent) as f64 / 1e6);
                    }
                }
            }
            rtts
        })
        .join()
        .unwrap()
    })
}

/// Another app's TCP stream from one device to the other until `stop`, adding what
/// arrived to `arrived`.
fn download(from: &Host, to: &Host, to_ip: &str, stop: &AtomicBool, arrived: &AtomicU64) {
    let (ready, address) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        s.spawn(move || {
            to.enter();
            let listener = std::net::TcpListener::bind((to_ip, 0)).unwrap();
            ready.send(listener.local_addr().unwrap()).unwrap();
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = vec![0u8; 256 << 10];
            while let Ok(n @ 1..) = stream.read(&mut buf) {
                arrived.fetch_add(n as u64, Ordering::Relaxed);
            }
        });
        s.spawn(move || {
            from.enter();
            let mut stream = std::net::TcpStream::connect(address.recv().unwrap()).unwrap();
            let block = vec![0u8; 256 << 10];
            while !stop.load(Ordering::Relaxed) && stream.write_all(&block).is_ok() {}
        });
    });
}

fn log_to_stderr() {
    if let Ok(filter) = std::env::var("RUST_LOG") {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
            .with_ansi(false)
            .with_writer(std::io::stderr)
            .try_init();
    }
}

/// Packets this device's network dropped because the app's socket was full: UDP, and
/// TCP's (which its window should prevent).
fn full_socket(host: &Host) -> u64 {
    std::thread::scope(|s| {
        s.spawn(|| {
            host.enter();
            let text = std::fs::read_to_string("/proc/thread-self/net/snmp").unwrap();
            let mut udp = text.lines().filter(|l| l.starts_with("Udp:"));
            let (names, values) = (udp.next().unwrap(), udp.next().unwrap());
            let at = names.split(' ').position(|n| n == "RcvbufErrors").unwrap();
            values.split(' ').nth(at).unwrap().parse().unwrap()
        })
        .join()
        .unwrap()
    })
}

fn at(sorted: &mut [f64], q: f64) -> f64 {
    sorted.sort_by(f64::total_cmp);
    sorted
        .get(((sorted.len() as f64 * q) as usize).min(sorted.len().saturating_sub(1)))
        .copied()
        .unwrap_or(f64::NAN)
}

/// One transfer of `paths`, to the PC when `up`.
fn transfer(
    sides: &Sides,
    two: &Two,
    hosts: &[Host; 2],
    up: bool,
    paths: &[PathBuf],
    localsend: bool,
) -> Run {
    let (from, to) = if up { (&two.phone, &two.pc) } else { (&two.pc, &two.phone) };
    let (from_rt, to_rt) = (sides.rt(!up), sides.rt(up));
    let peer = if localsend {
        let (node, ip) = (from.clone(), if up { "10.77.0.1" } else { "10.77.0.2" });
        from_rt
            .block_on(from_rt.spawn(async move { node.probe_localsend_peer(ip, 53317).await.unwrap().id }))
            .unwrap()
    } else {
        to.device_id()
    };
    let files = nectarlink_core::outgoing_paths(paths).unwrap();
    let size: u64 = files
        .iter()
        .map(|f| if let FileSource::Path(p) = &f.source { std::fs::metadata(p).unwrap().len() } else { 0 })
        .sum();
    let mut events = to.events();
    let stop = AtomicBool::new(false);
    let arrived = AtomicU64::new(0);
    let cpu = [cpu_of("pc"), cpu_of("phone")];
    let mut run = Run::default();
    std::thread::scope(|s| {
        if let Ok(beside) = std::env::var("NECTARLINK_WIFI_BESIDE") {
            let up = up == (beside != "own");
            let (from, to) = if up { (&hosts[1], &hosts[0]) } else { (&hosts[0], &hosts[1]) };
            let ip = if up { "10.77.0.1" } else { "10.77.0.2" };
            let (stop, arrived) = (&stop, &arrived);
            s.spawn(move || download(from, to, ip, stop, arrived));
            std::thread::sleep(ms(1000));
            let before = arrived.load(Ordering::Relaxed);
            std::thread::sleep(ms(1000));
            run.beside[0] = (arrived.load(Ordering::Relaxed) - before) as f64 / 1e6;
        }
        let already = arrived.load(Ordering::Relaxed);
        let other = s.spawn(|| echo(&hosts[0], &hosts[1], &stop));
        // As input and sound go: small, and with the data.
        let ours = s.spawn(|| {
            if localsend {
                return Vec::new();
            }
            let mut took = Vec::new();
            let mut events = to.events();
            let sender = from.device_id();
            while !stop.load(Ordering::Relaxed) {
                let (node, peer, at) = (from.clone(), to.device_id(), Instant::now());
                let text = format!("text {}", took.len());
                let _ = from_rt.block_on(from_rt.spawn(async move { node.send_clipboard(peer, text).await }));
                to_rt.block_on(wait(&mut events, Duration::from_secs(30), |e| match e {
                    NodeEvent::ClipboardReceived { device } if *device == sender => Some(()),
                    _ => None,
                }));
                took.push(at.elapsed().as_secs_f64() * 1e3);
                std::thread::sleep(ms(50));
            }
            took
        });
        let start = Instant::now();
        let node = from.clone();
        from_rt.block_on(from_rt.spawn(async move { node.send_files(peer, files).await.unwrap() })).unwrap();
        let mut marks: Vec<(f64, u64)> = Vec::new();
        let saved = to_rt.block_on(wait(&mut events, Duration::from_secs(600), |e| {
            let NodeEvent::Transfer(t) = e else { return None };
            match &t.state {
                TransferState::Requested => {
                    to.accept_transfer(&t.id);
                }
                TransferState::Running => {
                    if run.first == 0.0 {
                        run.first = start.elapsed().as_secs_f64();
                    }
                    marks.push((start.elapsed().as_secs_f64(), t.done));
                }
                TransferState::Done { saved } => return Some(saved.clone()),
                TransferState::Failed(_) | TransferState::Cancelled => panic!("{:?}", t.state),
                _ => {}
            }
            None
        }));
        run.total = start.elapsed().as_secs_f64();
        run.beside[1] = (arrived.load(Ordering::Relaxed) - already) as f64 / 1e6 / run.total;
        if std::env::var_os("NECTARLINK_WIFI_TIMELINE").is_some() {
            let line: Vec<String> =
                marks.iter().map(|(t, done)| format!("{t:.1}s {}", done * 100 / size.max(1))).collect();
            println!("[TIMELINE] {:.2}s: {}", run.total, line.join(", "));
        }
        stop.store(true, Ordering::Relaxed);
        run.other = other.join().unwrap();
        run.ours = ours.join().unwrap();
        // Between the first progress past a tenth and the last before the end.
        let begin = marks.iter().find(|(_, done)| *done >= size / 10);
        let end = marks.iter().rev().find(|(_, done)| *done < size);
        run.steady = match (begin, end) {
            (Some(a), Some(b)) if b.1 > a.1 => (b.1 - a.1) as f64 / 1e6 / (b.0 - a.0),
            _ => f64::NAN,
        };
        for path in saved {
            let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
        }
    });
    run.cpu = [cpu_of("pc") - cpu[0], cpu_of("phone") - cpu[1]].map(|d| d.as_secs_f64());
    run
}

fn mean_and_spread(values: impl Iterator<Item = f64>) -> (f64, f64) {
    let v: Vec<f64> = values.collect();
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let spread = v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min);
    (mean, spread / 2.0)
}

#[ignore = "benchmark; needs root on Linux or Android, see the top of the file"]
#[test]
fn bench_wifi() {
    log_to_stderr();
    if !air::allowed() {
        println!("[BENCH] wifi: skipped, needs root");
        return;
    }
    let hosts = [air::host(1), air::host(2)];
    let sides = Sides { pc: hosts[0].runtime("pc", 6), phone: hosts[1].runtime("phone", 6) };
    let all = airs();
    let wanted = list("NECTARLINK_WIFI_AIR", &all.iter().map(|a| a.name).collect::<Vec<_>>().join(","), ',');
    let with = list("NECTARLINK_WIFI_WITH", "default;localsend", ';');
    let kinds = list("NECTARLINK_WIFI_FILES", "big", ',');
    let ways = list("NECTARLINK_WIFI_WAY", "up,down", ',');
    let runs: usize = std::env::var("NECTARLINK_WIFI_RUNS").ok().and_then(|r| r.parse().ok()).unwrap_or(3);
    let src = TempDir::new().unwrap();
    let paths = |kind: &str| -> Vec<PathBuf> {
        let dir = src.path().join(kind);
        let made = dir.exists();
        std::fs::create_dir_all(&dir).unwrap();
        let (count, size) = match kind {
            "big" => (1, big_size()),
            "medium" => (20, 50 << 20),
            _ => (2000, 20 << 10),
        };
        let files: Vec<PathBuf> = (0..count).map(|i| dir.join(format!("{i:04}.bin"))).collect();
        if !made {
            files.iter().enumerate().for_each(|(i, p)| write_file(p, size, i as u64 + 1));
        }
        // Thousands of files come as a folder.
        if kind == "small" { vec![dir] } else { files }
    };
    println!(
        "air | files | way | with | start s | steady MB/s | total s | overall MB/s | CPU s sender/receiver | other apps ms p50/p95 | ours ms p50/p95 | lost: air, queue, socket | frames from sender/receiver | TCP beside, MB/s: alone, meanwhile"
    );
    let relay = Relay::start(&hosts[0], &hosts[1], Air::default());
    for wanted in &wanted {
        let mut parts = wanted.split(':');
        let name = parts.next().unwrap();
        let mut air = *all.iter().find(|a| a.name == name).unwrap_or_else(|| panic!("no air {name}"));
        for (key, value) in parts.filter_map(|p| p.split_once('=')) {
            let value: f64 = value.parse().unwrap();
            match key {
                "phy" => air.phy_mbps = value,
                "retry" => air.retry = value,
                "loss" => air.loss = value,
                "burst" => air.burst = value,
                "queue" => air.queue = value as usize,
                "delay" => air.delay = Duration::from_secs_f64(value / 1e3),
                "jitter" => air.jitter = Duration::from_secs_f64(value / 1e3),
                _ => panic!("no setting {key}"),
            }
        }
        let air = &air;
        for kind in &kinds {
            let files = paths(kind);
            let size = match kind.as_str() {
                "big" => big_size(),
                "medium" => 1000 << 20,
                _ => 2000 * (20 << 10),
            } as f64;
            for with in &with {
                // Anew for each: nothing learned on the network before.
                // Mobile data never was a quick network, which the controller would remember.
                relay.set(if air.name == "mobile" { *air } else { Air::default() });
                let localsend = with == "localsend";
                let two = sides.start((!localsend).then(|| settings(with)));
                if localsend {
                    for (rt, node) in [(&sides.pc, &two.pc), (&sides.phone, &two.phone)] {
                        let node = node.clone();
                        rt.block_on(rt.spawn(async move { node.use_localsend_for_now() })).unwrap();
                    }
                    std::thread::sleep(ms(500));
                } else {
                    sides.pair(&two);
                }
                relay.set(*air);
                for way in &ways {
                    let up = way == "up";
                    let c = &relay.counters;
                    let count = || {
                        let [lost, overflow, pc, phone] =
                            [&c.lost, &c.overflow, &c.from[0], &c.from[1]].map(|n| n.load(Ordering::Relaxed));
                        [lost, overflow, pc, phone, full_socket(&hosts[0]), full_socket(&hosts[1])]
                    };
                    let before = count();
                    let mut results: Vec<Run> =
                        (0..runs).map(|_| transfer(&sides, &two, &hosts, up, &files, localsend)).collect();
                    let n = count();
                    let n: Vec<u64> = n.iter().zip(before).map(|(a, b)| (a - b) / runs as u64).collect();
                    let (first, _) = mean_and_spread(results.iter().map(|r| r.first));
                    let (steady, steady_by) = mean_and_spread(results.iter().map(|r| r.steady));
                    let (total, total_by) = mean_and_spread(results.iter().map(|r| r.total));
                    let cpu = |i: usize| results.iter().map(|r| r.cpu[i]).sum::<f64>() / runs as f64;
                    let beside = |i: usize| results.iter().map(|r| r.beside[i]).sum::<f64>() / runs as f64;
                    let beside = [beside(0), beside(1)];
                    let (s, r) = if up { (1, 0) } else { (0, 1) };
                    let (cpu_s, cpu_r) = (cpu(s), cpu(r));
                    let mut other: Vec<f64> = results.iter_mut().flat_map(|r| r.other.drain(..)).collect();
                    let mut ours: Vec<f64> = results.iter_mut().flat_map(|r| r.ours.drain(..)).collect();
                    println!(
                        "{wanted} | {kind} | {way} | {with} | {first:.2} | {steady:.1} ±{steady_by:.1} | {total:.2} ±{total_by:.2} | {:.1} | {cpu_s:.2}/{cpu_r:.2} | {:.1}/{:.1} | {:.1}/{:.1} | {}, {}, {} | {}/{} | {:.1}, {:.1}",
                        size / 1e6 / total,
                        at(&mut other, 0.5),
                        at(&mut other, 0.95),
                        at(&mut ours, 0.5),
                        at(&mut ours, 0.95),
                        n[0],
                        n[1],
                        n[4 + r],
                        n[2 + s],
                        n[2 + r],
                        beside[0],
                        beside[1],
                    );
                }
                relay.set(Air::default());
                for (rt, node) in [(&sides.pc, &two.pc), (&sides.phone, &two.phone)] {
                    let node = node.clone();
                    rt.block_on(rt.spawn(async move { node.shutdown().await })).unwrap();
                }
                drop(two.dirs);
            }
        }
    }
}

/// Frames an hour on a link nobody uses, with the phone's screen on and off (#1729): each of the
/// PC's can wake a phone that sleeps. `NECTARLINK_WIFI_IDLE_SECS` is how long each is
/// watched (300).
#[ignore = "benchmark; needs root on Linux or Android, see the top of the file"]
#[test]
fn bench_idle() {
    log_to_stderr();
    if !air::allowed() {
        println!("[BENCH] idle: skipped, needs root");
        return;
    }
    let secs = std::env::var("NECTARLINK_WIFI_IDLE_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    let hosts = [air::host(1), air::host(2)];
    let sides = Sides { pc: hosts[0].runtime("pc", 6), phone: hosts[1].runtime("phone", 6) };
    // A sleeping phone's Wi-Fi answers late, which has iroh look for a better path.
    let airs = [
        Air { name: "near", delay: ms(1), ..Air::default() },
        Air { name: "asleep", delay: ms(60), jitter: ms(40), ..Air::default() },
    ];
    let relay = Relay::start(&hosts[0], &hosts[1], Air::default());
    println!("air | screen | frames/h to the phone | frames/h from it");
    for air in airs {
        relay.set(Air::default());
        let two = sides.start(None);
        sides.pair(&two);
        relay.set(air);
        for screen_on in [true, false] {
            let phone = two.phone.clone();
            sides
                .phone
                .block_on(sides.phone.spawn(async move { phone.set_screen_interactive(screen_on) }))
                .unwrap();
            // Two looks at a quiet link, and the keep-alives due by then.
            std::thread::sleep(Duration::from_secs(35));
            let (pc, phone) = (two.pc.device_id(), two.phone.device_id());
            assert_eq!(two.phone.link_rests(&pc), !screen_on, "the phone's end");
            assert_eq!(two.pc.link_rests(&phone), !screen_on, "the PC's end");
            let frames = || [0, 1].map(|i| relay.counters.from[i].load(Ordering::Relaxed));
            let before = frames();
            std::thread::sleep(Duration::from_secs(secs));
            let [to, from] = [0, 1].map(|i| (frames()[i] - before[i]) * 3600 / secs);
            println!("{} | {} | {to} | {from}", air.name, if screen_on { "on" } else { "off" });
        }
        relay.set(Air::default());
        for (rt, node) in [(&sides.pc, &two.pc), (&sides.phone, &two.phone)] {
            let node = node.clone();
            rt.block_on(rt.spawn(async move { node.shutdown().await })).unwrap();
        }
        drop(two.dirs);
    }
}
