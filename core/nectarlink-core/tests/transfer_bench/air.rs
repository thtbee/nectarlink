// SPDX-License-Identifier: MPL-2.0
//! A Wi-Fi network in software: two network namespaces, each with a TAP
//! interface, and a relay between them that shares one radio channel the way
//! 802.11 does. Needs root on Linux or Android (an emulator will do).
//!
//! What a rate limit with a delay (netem) leaves out, and what matters here:
//! only one device sends at a time, so acknowledgements take air time from the
//! data; each turn costs the same however little it carries; frames go out
//! many at a time; one that's lost is sent again and holds back those after
//! it; and from a phone to a PC on the same Wi-Fi everything crosses the air
//! twice, once to the access point and once from it.

use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Write},
    os::fd::{AsRawFd, FromRawFd},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// The network to stand in for.
#[derive(Debug, Clone, Copy)]
pub struct Air {
    pub name: &'static str,
    /// What the radio sends at, in Mbit/s, headers and turns not counted.
    pub phy_mbps: f64,
    /// The PC is on a cable to the access point, so its frames cross no air.
    pub pc_wired: bool,
    /// Added to each frame after the air, each way.
    pub delay: Duration,
    /// Up to this much more, changing slowly; frames stay in order.
    pub jitter: Duration,
    /// The part of frames that has to be sent again.
    pub retry: f64,
    /// The part of frames that never arrives, in bursts of `burst` on average.
    pub loss: f64,
    pub burst: f64,
    /// The part of frames that arrives after later ones.
    pub reorder: f64,
    /// The channel is taken for `stall` about every `stall_every`.
    pub stall: Duration,
    pub stall_every: Duration,
    /// Frames each queue holds before it drops.
    pub queue: usize,
}

impl Default for Air {
    fn default() -> Self {
        Air {
            name: "clean",
            phy_mbps: 2400.0,
            pc_wired: false,
            delay: Duration::from_micros(500),
            jitter: Duration::ZERO,
            retry: 0.0,
            loss: 0.0,
            burst: 1.0,
            reorder: 0.0,
            stall: Duration::ZERO,
            stall_every: Duration::ZERO,
            queue: 2000,
        }
    }
}

/// A turn on the channel: waiting for it, the preamble and the block
/// acknowledgement.
const TURN: Duration = Duration::from_micros(170);
/// A turn's data takes at most this long, and carries at most this many frames.
const TURN_AT_MOST: Duration = Duration::from_micros(3000);
const FRAMES_AT_MOST: usize = 256;
/// What each frame costs beside its own bytes (802.11 and delimiter overhead).
const FRAME_OVERHEAD: usize = 44;

/// How late a frame out of order comes.
const LATE_BY: Duration = Duration::from_micros(400);

#[derive(Default)]
pub struct Counters {
    /// Frames taken from the PC's and the phone's interface.
    pub from: [AtomicU64; 2],
    /// Dropped by a full queue, and by the air.
    pub overflow: AtomicU64,
    pub lost: AtomicU64,
    pub turns: AtomicU64,
}

pub struct Host {
    ns: File,
    tap: File,
}

fn check(ret: libc::c_int, what: &str) {
    assert!(ret >= 0, "{what}: {}", std::io::Error::last_os_error());
}

#[repr(C, align(8))]
struct IfReq {
    name: [u8; 16],
    data: [u8; 24],
}

impl IfReq {
    fn new() -> IfReq {
        let mut name = [0; 16];
        name[..5].copy_from_slice(b"wlan0");
        IfReq { name, data: [0; 24] }
    }
}

/// `request` on the interface with `data` at the start of its union.
#[allow(unsafe_code)]
fn ioctl(fd: libc::c_int, request: u32, data: &[u8], what: &str) {
    let mut req = IfReq::new();
    req.data[..data.len()].copy_from_slice(data);
    // SAFETY: every request used here takes a pointer to an ifreq.
    check(unsafe { libc::ioctl(fd, request as _, &mut req) }, what);
}

/// Whether this may make networks: as root only.
#[allow(unsafe_code)]
pub fn allowed() -> bool {
    // SAFETY: takes nothing and can't fail.
    unsafe { libc::geteuid() == 0 }
}

/// A network namespace with `wlan0` at `10.77.0.<n>/24` in it.
#[allow(unsafe_code)]
pub fn host(n: u8) -> Host {
    std::thread::spawn(move || {
        // SAFETY: plain system calls on this thread, which ends right after.
        unsafe {
            check(libc::unshare(libc::CLONE_NEWNET), "unshare (run as root)");
            check(
                libc::mount(
                    c"none".as_ptr(),
                    c"/".as_ptr(),
                    std::ptr::null(),
                    libc::MS_REC | libc::MS_PRIVATE,
                    std::ptr::null(),
                ),
                "private mounts",
            );
        }
        let tap = ["/dev/net/tun", "/dev/tun"]
            .iter()
            .find_map(|p| File::options().read(true).write(true).open(p).ok())
            .expect("a TUN device");
        const TAP_NO_PI_VNET_HDR: u16 = 0x0002 | 0x1000 | 0x4000;
        ioctl(tap.as_raw_fd(), 0x4004_54ca, &TAP_NO_PI_VNET_HDR.to_ne_bytes(), "TUNSETIFF");
        // As a Wi-Fi chip has it: checksums and cutting large sends into packets are
        // left to the device, for TCP and UDP.
        const CSUM_TSO_USO: libc::c_ulong = 0x01 | 0x02 | 0x04 | 0x20 | 0x40;
        // SAFETY: takes its argument by value.
        check(unsafe { libc::ioctl(tap.as_raw_fd(), 0x4004_54d0u32 as _, CSUM_TSO_USO) }, "TUNSETOFFLOAD");
        // SAFETY: a new socket, owned here.
        let sock = unsafe {
            let fd = libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
            check(fd, "socket");
            File::from_raw_fd(fd)
        };
        let addr = |ip: [u8; 4]| {
            let mut a = [0u8; 16];
            a[..2].copy_from_slice(&(libc::AF_INET as u16).to_ne_bytes());
            a[4..8].copy_from_slice(&ip);
            a
        };
        let fd = sock.as_raw_fd();
        ioctl(fd, 0x8916, &addr([10, 77, 0, n]), "SIOCSIFADDR");
        ioctl(fd, 0x891c, &addr([255, 255, 255, 0]), "SIOCSIFNETMASK");
        ioctl(fd, 0x8943, &4000i32.to_ne_bytes(), "SIOCSIFTXQLEN");
        // Up, broadcast, running, multicast.
        ioctl(fd, 0x8914, &0x1043u16.to_ne_bytes(), "SIOCSIFFLAGS");
        let set = |path: &str, value: &str| {
            if let Err(e) = std::fs::write(path, value) {
                eprintln!("[AIR] can't set {path}: {e}");
            }
        };
        // What Android gives TCP on Wi-Fi.
        set("/proc/sys/net/ipv4/tcp_rmem", "524288 2097152 8388608");
        set("/proc/sys/net/ipv4/tcp_wmem", "262144 1048576 4194304");
        let ns = File::open("/proc/thread-self/ns/net").unwrap();
        Host { ns, tap }
    })
    .join()
    .unwrap()
}

impl Host {
    /// Moves the calling thread into this device's network.
    pub fn enter(&self) {
        enter(&self.ns);
    }

    /// A runtime whose every thread is on this device's network. Its threads
    /// carry `name`, by which [`cpu_of`] adds up what they used.
    pub fn runtime(&self, name: &str, threads: usize) -> tokio::runtime::Runtime {
        let ns = self.ns.try_clone().unwrap();
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(threads)
            .thread_name(name)
            .on_thread_start(move || enter(&ns))
            .build()
            .unwrap()
    }
}

#[allow(unsafe_code)]
fn enter(ns: &File) {
    // SAFETY: a namespace file, held open.
    check(unsafe { libc::setns(ns.as_raw_fd(), libc::CLONE_NEWNET) }, "setns");
}

/// CPU time the threads called `name` have used.
#[allow(unsafe_code)]
pub fn cpu_of(name: &str) -> Duration {
    let mut ticks = 0u64;
    for task in std::fs::read_dir("/proc/self/task").unwrap().flatten() {
        let Ok(stat) = std::fs::read_to_string(task.path().join("stat")) else { continue };
        let Some((head, tail)) = stat.rsplit_once(')') else { continue };
        if head.split_once('(').is_some_and(|(_, comm)| comm == name) {
            let fields: Vec<&str> = tail.split_whitespace().collect();
            ticks += fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
        }
    }
    // SAFETY: asks for a constant.
    let per_sec = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as u64;
    Duration::from_millis(ticks * 1000 / per_sec)
}

/// What a device sent in one go: a virtio-net header, then a packet that may
/// stand for many (`gso_size` bytes of payload each), which the air carries
/// one by one. Those that arrive together are handed over together again, as
/// a receiver's driver does (GRO).
struct Packet {
    data: Vec<u8>,
    /// Where the payload starts, and how much each frame has of it. 0: one frame.
    payload: usize,
    each: usize,
}

const VNET: usize = 10;
const ETH: usize = 14;

impl Packet {
    fn new(data: &[u8]) -> Packet {
        let (kind, each) = (data[1] & 0x7f, u16::from_ne_bytes([data[4], data[5]]));
        let l4 = VNET + usize::from(u16::from_ne_bytes([data[6], data[7]]));
        let payload = match kind {
            0 => 0,
            1 => l4 + usize::from(data[l4 + 12] >> 4) * 4,
            5 => l4 + 8,
            other => panic!("offload of kind {other}"),
        };
        Packet { data: data.to_vec(), payload, each: if kind == 0 { 0 } else { each.into() } }
    }

    fn frames(&self) -> usize {
        if self.each == 0 { 1 } else { (self.data.len() - self.payload).div_ceil(self.each) }
    }

    /// The bytes frame `i` has on the air.
    fn len(&self, i: usize) -> usize {
        if self.each == 0 {
            return self.data.len() - VNET;
        }
        let left = self.data.len() - self.payload - i * self.each;
        self.payload - VNET + left.min(self.each)
    }

    /// `count` frames from `first`, as one write to the other device.
    fn part(&self, first: usize, count: usize) -> Vec<u8> {
        if self.each == 0 || count == self.frames() {
            return self.data.clone();
        }
        let tcp = self.data[1] & 0x7f == 1;
        let from = self.payload + first * self.each;
        let to = (from + count * self.each).min(self.data.len());
        let mut out = self.data[..self.payload].to_vec();
        out.extend_from_slice(&self.data[from..to]);
        if count == 1 {
            out[1] = 0;
            out[4..6].fill(0);
        }
        // The IPv4 length and checksum, then the transport's own.
        let ip = VNET + ETH;
        let l4 = ip + usize::from(out[ip] & 0x0f) * 4;
        let ip_len = (out.len() - ip) as u16;
        out[ip + 2..ip + 4].copy_from_slice(&ip_len.to_be_bytes());
        out[ip + 10..ip + 12].fill(0);
        let sum = !sum16(&out[ip..l4]);
        out[ip + 10..ip + 12].copy_from_slice(&sum.to_be_bytes());
        let l4_len = (out.len() - l4) as u16;
        let check = if tcp {
            let seq = u32::from_be_bytes(out[l4 + 4..l4 + 8].try_into().unwrap());
            let seq = seq.wrapping_add((first * self.each) as u32);
            out[l4 + 4..l4 + 8].copy_from_slice(&seq.to_be_bytes());
            if to < self.data.len() {
                // FIN and PSH are the last one's.
                out[l4 + 13] &= !0x09;
            }
            l4 + 16
        } else {
            out[l4 + 4..l4 + 6].copy_from_slice(&l4_len.to_be_bytes());
            l4 + 6
        };
        // Only the pseudo-header's: the packet still says the rest is to be done.
        let mut pseudo = out[ip + 12..ip + 20].to_vec();
        pseudo.extend_from_slice(&[0, if tcp { 6 } else { 17 }]);
        pseudo.extend_from_slice(&l4_len.to_be_bytes());
        let sum = sum16(&pseudo);
        out[check..check + 2].copy_from_slice(&sum.to_be_bytes());
        out
    }
}

fn sum16(bytes: &[u8]) -> u16 {
    let mut sum: u32 =
        bytes.chunks(2).map(|c| u32::from(c[0]) << 8 | u32::from(*c.get(1).unwrap_or(&0))).sum();
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    sum as u16
}

struct Frame {
    packet: Arc<Packet>,
    index: usize,
    /// Since when it waits.
    at: Instant,
    /// Arrived at the end of this hop, and waits for those before it.
    over: bool,
}

struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The relay; stops when dropped.
pub struct Relay {
    pub counters: Arc<Counters>,
    air: Arc<Mutex<Air>>,
    stop: Arc<AtomicBool>,
    medium: Option<std::thread::JoinHandle<()>>,
}

impl Relay {
    pub fn start(pc: &Host, phone: &Host, air: Air) -> Relay {
        let counters = Arc::new(Counters::default());
        let stop = Arc::new(AtomicBool::new(false));
        let shared_air = Arc::new(Mutex::new(air));
        let (into, frames) = mpsc::channel::<Sent>();
        let mut out = Vec::new();
        for (side, host) in [pc, phone].into_iter().enumerate() {
            let mut tap = host.tap.try_clone().unwrap();
            let (into, counters) = (into.clone(), counters.clone());
            // Ends with the process: a read can't be interrupted.
            std::thread::spawn(move || {
                let mut buf = vec![0u8; VNET + ETH + (64 << 10)];
                while let Ok(n) = tap.read(&mut buf) {
                    let packet = Arc::new(Packet::new(&buf[..n]));
                    counters.from[side].fetch_add(packet.frames() as u64, Ordering::Relaxed);
                    if into.send((side, packet, Instant::now())).is_err() {
                        return;
                    }
                }
            });
            let mut tap = host.tap.try_clone().unwrap();
            let (tx, rx) = mpsc::channel::<Due>();
            std::thread::spawn(move || deliver(&rx, &mut tap));
            out.push(tx);
        }
        let medium = {
            let (counters, stop, air) = (counters.clone(), stop.clone(), shared_air.clone());
            std::thread::spawn(move || run(&air, &frames, &out, &counters, &stop))
        };
        Relay { counters, air: shared_air, stop, medium: Some(medium) }
    }

    pub fn set(&self, air: Air) {
        *self.air.lock().unwrap() = air;
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(medium) = self.medium.take() {
            let _ = medium.join();
        }
    }
}

fn wait_until(at: Instant) {
    loop {
        let now = Instant::now();
        if now >= at {
            return;
        }
        if at - now > Duration::from_micros(300) {
            std::thread::sleep(at - now - Duration::from_micros(200));
        } else {
            std::hint::spin_loop();
        }
    }
}

/// From the PC (0) or the phone, and when.
type Sent = (usize, Arc<Packet>, Instant);

/// Something to write, when it's due, and whether later ones may go before it.
type Due = (Instant, bool, Vec<u8>);

/// Writes frames to a device's interface when they're due, a late one after
/// those that were due before it.
fn deliver(rx: &mpsc::Receiver<Due>, tap: &mut File) {
    let mut late: VecDeque<(Instant, Vec<u8>)> = VecDeque::new();
    loop {
        let next = match late.front() {
            None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            Some((due, _)) => rx.recv_timeout(due.saturating_duration_since(Instant::now())),
        };
        let at = match &next {
            Ok((at, ..)) => *at,
            Err(mpsc::RecvTimeoutError::Timeout) => Instant::now(),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        while late.front().is_some_and(|(due, _)| *due <= at) {
            let (due, data) = late.pop_front().unwrap();
            wait_until(due);
            let _ = tap.write(&data);
        }
        match next {
            Ok((at, true, data)) => late.push_back((at, data)),
            Ok((at, false, data)) => {
                wait_until(at);
                let _ = tap.write(&data);
            }
            Err(_) => {}
        }
    }
}

/// The hops: 0 PC to access point, 1 access point to phone, 2 phone to access
/// point, 3 access point to PC.
fn run(
    air: &Mutex<Air>,
    frames: &mpsc::Receiver<Sent>,
    out: &[mpsc::Sender<Due>],
    counters: &Counters,
    stop: &AtomicBool,
) {
    let mut hops: [VecDeque<Frame>; 4] = Default::default();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut free_at = Instant::now();
    let mut turn = 0usize;
    let mut burst_left = 0u32;
    let mut next_stall: Option<Instant> = None;
    let mut last_out = [Instant::now(); 2];
    let mut wander = 0.5f64;
    while !stop.load(Ordering::Relaxed) {
        let air = *air.lock().unwrap();
        let mut enqueue = |hops: &mut [VecDeque<Frame>; 4], hop: usize, frame: Frame, rng: &mut Rng| {
            // The first hop is where frames are lost for good.
            if hop == 0 || hop == 2 || air.pc_wired {
                if burst_left > 0 {
                    burst_left -= 1;
                    counters.lost.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                if air.loss > 0.0 && rng.unit() < air.loss / air.burst {
                    burst_left = (-(1.0 - rng.unit()).ln() * (air.burst - 1.0)).round() as u32;
                    counters.lost.fetch_add(1, Ordering::Relaxed);
                    return;
                }
            }
            if hops[hop].len() >= air.queue {
                counters.overflow.fetch_add(1, Ordering::Relaxed);
                return;
            }
            hops[hop].push_back(frame);
        };
        let mut take = |hops: &mut _, (side, packet, at): Sent, rng: &mut _| {
            let hop = if side == 0 { usize::from(air.pc_wired) } else { 2 };
            for index in 0..packet.frames() {
                enqueue(hops, hop, Frame { packet: packet.clone(), index, at, over: false }, rng);
            }
        };
        while let Ok(sent) = frames.try_recv() {
            take(&mut hops, sent, &mut rng);
        }
        let now = Instant::now();
        if now < free_at {
            std::hint::spin_loop();
            continue;
        }
        if hops.iter().all(VecDeque::is_empty) {
            match frames.recv_timeout(Duration::from_millis(5)) {
                Ok(sent) => take(&mut hops, sent, &mut rng),
                Err(_) => continue,
            }
            if hops.iter().all(VecDeque::is_empty) {
                continue;
            }
        }
        if !air.stall.is_zero() {
            let due = *next_stall.get_or_insert(now + air.stall_every);
            if now >= due {
                free_at = now + air.stall.mul_f64(0.5 + rng.unit());
                next_stall = Some(free_at + air.stall_every.mul_f64(0.5 + rng.unit()));
                continue;
            }
        }
        // Whoever has something to send gets a turn: the PC, the access point
        // (for one of its two, in turn) and the phone.
        let ready: Vec<usize> = [0usize, 1, 2, 3].into_iter().filter(|h| !hops[*h].is_empty()).collect();
        let stations: Vec<usize> = {
            let mut s: Vec<usize> = ready.iter().map(|h| [0, 1, 2, 1][*h]).collect();
            s.dedup();
            s.sort_unstable();
            s.dedup();
            s
        };
        let station = stations[((rng.unit() * stations.len() as f64) as usize).min(stations.len() - 1)];
        turn += 1;
        let hop = match station {
            0 => 0,
            2 => 2,
            _ if hops[1].is_empty() => 3,
            _ if hops[3].is_empty() => 1,
            _ => [1, 3][turn % 2],
        };
        let start = free_at.max(hops[hop].front().unwrap().at);
        let per_byte = 8.0 / (air.phy_mbps * 1e6);
        let (mut on_air, mut sent) = (0.0, 0);
        for frame in hops[hop].iter_mut().take(FRAMES_AT_MOST) {
            if frame.over || frame.at > start.max(now) {
                continue;
            }
            let t = (frame.packet.len(frame.index) + FRAME_OVERHEAD) as f64 * per_byte;
            if sent > 0 && on_air + t > TURN_AT_MOST.as_secs_f64() {
                break;
            }
            on_air += t;
            sent += 1;
            frame.over = air.retry == 0.0 || rng.unit() >= air.retry;
        }
        counters.turns.fetch_add(1, Ordering::Relaxed);
        free_at = start + TURN + Duration::from_secs_f64(on_air);
        // What's delivered together: a run of frames of one packet, by its first and count.
        let mut run: Option<(Arc<Packet>, usize, usize)> = None;
        let side = usize::from(hop == 1);
        wander = (wander + (rng.unit() - 0.5) * 0.2).clamp(0.0, 1.0);
        let at = (free_at + air.delay + air.jitter.mul_f64(wander)).max(last_out[side]);
        let hand_over = |(packet, first, count): (Arc<Packet>, usize, usize), late: bool| {
            let at = if late { at + LATE_BY } else { at };
            let _ = out[side].send((at, late, packet.part(first, count)));
        };
        while hops[hop].front().is_some_and(|f| f.over) {
            let mut frame = hops[hop].pop_front().unwrap();
            let last_hop = matches!(hop, 1 | 3) || (hop == 2 && air.pc_wired);
            if !last_hop {
                (frame.at, frame.over) = (free_at, false);
                if hops[hop + 1].len() >= air.queue {
                    counters.overflow.fetch_add(1, Ordering::Relaxed);
                } else {
                    hops[hop + 1].push_back(frame);
                }
                continue;
            }
            last_out[side] = at;
            if air.reorder > 0.0 && rng.unit() < air.reorder {
                hand_over((frame.packet, frame.index, 1), true);
                continue;
            }
            run = match run.take() {
                Some((packet, first, count))
                    if Arc::ptr_eq(&packet, &frame.packet) && first + count == frame.index =>
                {
                    Some((packet, first, count + 1))
                }
                before => {
                    if let Some(before) = before {
                        hand_over(before, false);
                    }
                    Some((frame.packet, frame.index, 1))
                }
            };
        }
        if let Some(run) = run {
            hand_over(run, false);
        }
    }
}
