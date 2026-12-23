// SPDX-License-Identifier: MPL-2.0
//! Small, repeatable probes for the performance program:
//!
//! - `clipboard_receive_growth`: how the core's buffer for a received
//!   clipboard image grows (`src/clipboard/payload.rs`, included here as
//!   the same source file): allocations and reallocations for 1, 16 and 32
//!   MiB images in whole and fragmented reads, the growth steps, and what a
//!   sender that declares 32 MiB and stalls makes the receiver set aside.
//! - `mirror_receive_allocations`: how many allocations, and how many bytes,
//!   reading one video or sound packet costs on the mirror receive path
//!   (`read_video_packet` behind the same `BufReader` the core uses), and
//!   roughly how much of the read time goes to the allocator. This is what
//!   decides whether pooling packet buffers is worth trying.
//! - `contended_store_workload`: the same fixed mix of store-backed `Node`
//!   calls (timeline pages and inserts, device toggles, the send queue) from
//!   1, 2, 4 and 8 threads, with per-call latency, and the wait for and
//!   hold of the store's lock itself from the core's own lock probe
//!   (`nectarlink_core::lock_timing`).
//!
//! All run in seconds and use fixed seeds, so every run does the same work.
//! Opt-in (the `perf-tests` feature), and meant for release builds:
//! `cargo test --release -p nectarlink-core --features perf-tests --test perf_benches -- --ignored --nocapture --test-threads 1`.
//!
//! Every result is one line: `[PERF] bench=<name> key=value ...`, with no
//! spaces inside values, so `scripts/perf/` and a plain `grep` can read it.

// Empty without the feature, also before Cargo.toml's [[test]] entry
// requires it.
#![cfg(feature = "perf-tests")]

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    future::Future,
    io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use nectarlink_core::{
    DeviceId, DeviceInfo, DeviceKind, Node, NodeConfig, NoopPlatform, PlainKeyProtector, TimelineKind,
    TimelineQuery, TimelineRetention, lock_timing,
};
use nectarlink_protocol::{PacketKind, read_video_packet, video_packet_header};
use tempfile::TempDir;
use tokio::io::{AsyncRead, AsyncReadExt, BufReader, ReadBuf};

// The core's receive buffer for clipboard images: the same source the core
// builds, so the growth measured is the growth shipped.
#[path = "../src/clipboard/payload.rs"]
mod payload;

// ---- Counting allocator ----

/// Counts allocations made on the thread that turned counting on, and
/// optionally the time spent inside the allocator. Other threads (the test
/// harness, a runtime) are never counted.
struct Counting;

#[global_allocator]
static ALLOC: Counting = Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static TIMING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
    static REALLOCS: Cell<u64> = const { Cell::new(0) };
    static FREES: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
    static ALLOC_NS: Cell<u64> = const { Cell::new(0) };
}

fn counting() -> bool {
    COUNTING.try_with(Cell::get).unwrap_or(false)
}

fn bump(cell: &'static std::thread::LocalKey<Cell<u64>>, by: u64) {
    let _ = cell.try_with(|c| c.set(c.get() + by));
}

/// Starts the allocator clock when timing is on.
fn clock() -> Option<Instant> {
    (counting() && TIMING.try_with(Cell::get).unwrap_or(false)).then(Instant::now)
}

fn stop(started: Option<Instant>) {
    if let Some(started) = started {
        bump(&ALLOC_NS, started.elapsed().as_nanos() as u64);
    }
}

// A global allocator can only be written as an unsafe impl; every call goes
// straight to the system allocator.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let started = clock();
        // SAFETY: forwarded unchanged to the system allocator.
        let p = unsafe { System.alloc(layout) };
        if counting() {
            bump(&ALLOCS, 1);
            bump(&BYTES, layout.size() as u64);
        }
        stop(started);
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let started = clock();
        // SAFETY: forwarded unchanged to the system allocator.
        let p = unsafe { System.alloc_zeroed(layout) };
        if counting() {
            bump(&ALLOCS, 1);
            bump(&BYTES, layout.size() as u64);
        }
        stop(started);
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let started = clock();
        // SAFETY: forwarded unchanged to the system allocator.
        unsafe { System.dealloc(ptr, layout) };
        if counting() {
            bump(&FREES, 1);
        }
        stop(started);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let started = clock();
        // SAFETY: forwarded unchanged to the system allocator.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if counting() {
            bump(&REALLOCS, 1);
            bump(&BYTES, new_size.saturating_sub(layout.size()) as u64);
        }
        stop(started);
        p
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Counts {
    allocs: u64,
    reallocs: u64,
    frees: u64,
    bytes: u64,
    alloc_ns: u64,
}

/// Runs `f` with this thread's allocations counted (and timed, if `timed`).
fn counted<T>(timed: bool, f: impl FnOnce() -> T) -> (T, Counts) {
    for cell in [&ALLOCS, &REALLOCS, &FREES, &BYTES, &ALLOC_NS] {
        cell.with(|c| c.set(0));
    }
    TIMING.with(|t| t.set(timed));
    COUNTING.with(|c| c.set(true));
    let out = f();
    COUNTING.with(|c| c.set(false));
    TIMING.with(|t| t.set(false));
    let counts = Counts {
        allocs: ALLOCS.with(Cell::get),
        reallocs: REALLOCS.with(Cell::get),
        frees: FREES.with(Cell::get),
        bytes: BYTES.with(Cell::get),
        alloc_ns: ALLOC_NS.with(Cell::get),
    };
    (out, counts)
}

// ---- Helpers ----

/// Polls a future that never waits (its reader is all in memory) to its end,
/// without a runtime, so no runtime allocation is counted.
fn ready<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    match f.as_mut().poll(&mut cx) {
        Poll::Ready(out) => out,
        Poll::Pending => panic!("an in-memory read never waits"),
    }
}

/// A fixed-seed generator (PCG multiplier), so every run reads the same packets.
struct Lcg(u64);

impl Lcg {
    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

/// A stream that hands out at most `chunk` bytes per read, like a QUIC
/// receive stream handing out one received chunk at a time.
struct Chunked<'a> {
    data: &'a [u8],
    pos: usize,
    chunk: usize,
}

impl AsyncRead for Chunked<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let n = self.chunk.min(self.data.len() - self.pos).min(buf.remaining());
        let start = self.pos;
        buf.put_slice(&self.data[start..start + n]);
        self.pos += n;
        Poll::Ready(Ok(()))
    }
}

fn median(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 { sorted[n / 2] } else { (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0 }
}

/// Nearest-rank percentile of sorted values.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn sorted(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    values
}

/// What one allocator event's clock (two `Instant` reads) costs, so the
/// timed pass can take it back out.
fn clock_overhead_ns() -> f64 {
    let rounds = 20_000;
    let mut runs: Vec<f64> = (0..5)
        .map(|_| {
            let started = Instant::now();
            for _ in 0..rounds {
                std::hint::black_box(Instant::now().elapsed());
            }
            started.elapsed().as_nanos() as f64 / rounds as f64
        })
        .collect();
    runs.sort_by(f64::total_cmp);
    median(&runs)
}

fn meta_line() {
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let cpus = std::thread::available_parallelism().map_or(0, |n| n.get());
    println!(
        "[PERF] bench=meta profile={profile} os={} arch={} cpus={cpus}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
}

// ---- Clipboard receive growth ----

const MIB: usize = 1024 * 1024;
const CLIP_MAX: usize = nectarlink_protocol::messages::clip::MAX_IMAGE_BYTES as usize;

/// Feeds a fresh payload of `size` declared bytes `received` bytes in
/// `chunk`-byte pieces. Returns how many times its reservation changed, the
/// most it held against `max(64 KiB, received)`, and the payload.
fn grow(size: usize, received: usize, chunk: usize) -> (u32, f64, payload::Payload) {
    let mut payload = payload::Payload::new(size as u64).expect("valid size");
    let piece = vec![0x5au8; chunk];
    let (mut steps, mut worst, mut cap) = (0, 0.0f64, payload.capacity());
    while payload.received() < received {
        let n = chunk.min(received - payload.received());
        payload.push(&piece[..n]);
        if payload.capacity() != cap {
            cap = payload.capacity();
            steps += 1;
        }
        worst = worst.max(cap as f64 / (64 * 1024).max(payload.received()) as f64);
    }
    (steps, worst, payload)
}

#[ignore = "benchmark; run with --ignored --nocapture"]
#[test]
fn clipboard_receive_growth() {
    meta_line();
    // The whole read, as `take_image` does it: one 64 KiB scratch buffer plus
    // the image's own buffer and its growth.
    for size in [MIB, 16 * MIB, CLIP_MAX] {
        let stream: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        for chunk in [64 * 1024, 16 * 1024, 1_200] {
            let read = || {
                let mut sender = Chunked { data: &stream, pos: 0, chunk };
                ready(payload::read(&mut sender, size as u64)).expect("the bench stream is whole")
            };
            drop(read());
            let (bytes, counts) = counted(false, read);
            assert_eq!(bytes, stream, "every byte read");
            drop(bytes);
            let mut times = Vec::with_capacity(TIMED_RUNS);
            for _ in 0..TIMED_RUNS {
                let started = Instant::now();
                drop(std::hint::black_box(read()));
                times.push(started.elapsed().as_secs_f64() * 1e3);
            }
            let times = sorted(times);
            println!(
                "[PERF] bench=clip_rx case=read size={size} chunk={chunk} allocs={} reallocs={} frees={} \
                 alloc_bytes={} ms_median={:.3} ms_min={:.3} ms_max={:.3} runs={TIMED_RUNS}",
                counts.allocs,
                counts.reallocs,
                counts.frees,
                counts.bytes,
                median(&times),
                times[0],
                times[times.len() - 1],
            );
        }
    }

    // The growth steps alone, for whole and fragmented 32 MiB images and for
    // sizes that aren't a power of two (where a doubling buffer overshoots
    // the declared size).
    for (size, chunk) in [
        (CLIP_MAX, 64 * 1024),
        (CLIP_MAX, 1_200),
        (16 * MIB, 64 * 1024),
        (20 * MIB + 3, 64 * 1024),
        (MIB, 64 * 1024),
        (100_000, 64 * 1024),
    ] {
        let ((steps, worst, payload), counts) = counted(false, || grow(size, size, chunk));
        println!(
            "[PERF] bench=clip_rx case=growth size={size} chunk={chunk} steps={steps} allocs={} reallocs={} \
             alloc_bytes={} final_capacity={} over_declared={} worst_held_per_received={worst:.2}",
            counts.allocs,
            counts.reallocs,
            counts.bytes,
            payload.capacity(),
            payload.capacity().saturating_sub(size),
        );
    }

    // A sender that declares 32 MiB, sends a prefix in 64 KiB reads, then
    // stalls: what the receiver holds meanwhile.
    for received in [64 * 1024, 64 * 1024 + 1, MIB + 1, 4 * MIB + 1, 16 * MIB + 1] {
        let (_, worst, payload) = grow(CLIP_MAX, received, 64 * 1024);
        println!(
            "[PERF] bench=clip_rx case=stalled size={CLIP_MAX} received={received} held={} \
             held_per_received={:.2} worst_held_per_received={worst:.2}",
            payload.capacity(),
            payload.capacity() as f64 / received as f64,
        );
    }
}

// ---- Mirror receive allocations ----

/// One kind of mirroring stream.
struct Profile {
    name: &'static str,
    /// Frame packets after the format packet.
    packets: usize,
    /// Average frame packet size in bytes.
    avg: usize,
    /// A keyframe every this many packets (0 for none).
    key_every: usize,
    key_size: usize,
    /// The receive side's `BufReader` capacity (`core/mirror.rs`).
    buf_cap: usize,
}

const PROFILES: &[Profile] = &[
    // 8 Mbit/s at 60 fps, a keyframe every 2 s.
    Profile {
        name: "video_1080p60",
        packets: 1_000,
        avg: 16_667,
        key_every: 120,
        key_size: 160_000,
        buf_cap: 64 * 1024,
    },
    // 12 Mbit/s at 120 fps, a keyframe every 2 s.
    Profile {
        name: "video_1080p120",
        packets: 1_000,
        avg: 12_500,
        key_every: 240,
        key_size: 200_000,
        buf_cap: 64 * 1024,
    },
    // 48 kHz stereo 16-bit PCM in 10 ms packets, behind the sound stream's 16 KiB reader.
    Profile {
        name: "audio_pcm_10ms",
        packets: 1_000,
        avg: 1_920,
        key_every: 0,
        key_size: 0,
        buf_cap: 16 * 1024,
    },
];

/// Read sizes: one QUIC packet's worth, and a large stream chunk.
const CHUNKS: &[usize] = &[1_200, 16_384];
const TIMED_RUNS: usize = 5;

/// The whole stream for `profile`: its format packet, then its frames.
fn stream_for(profile: &Profile) -> Vec<u8> {
    let mut rng = Lcg(0x6e65_6374_6172_6c6b);
    let mut out = Vec::new();
    let config = [0xa5u8; 40];
    out.extend_from_slice(&video_packet_header(PacketKind::Config, 0, config.len()).expect("header"));
    out.extend_from_slice(&config);
    for i in 0..profile.packets {
        let key = profile.key_every > 0 && i.is_multiple_of(profile.key_every);
        let (kind, len) = if key {
            (PacketKind::Keyframe, profile.key_size)
        } else {
            let half = profile.avg / 2;
            (PacketKind::Frame, half + (rng.roll() as usize % profile.avg))
        };
        let time = (i as u64) * 16_667;
        out.extend_from_slice(&video_packet_header(kind, time, len).expect("header"));
        out.extend((0..len).map(|b| b as u8));
    }
    out
}

/// Reads every packet of `stream` the way the core's receive loop does, and
/// hands each one on (dropped here, as a sink that takes it would).
fn receive_all(reader: &mut BufReader<Chunked<'_>>) -> (usize, usize) {
    let (mut packets, mut bytes) = (0, 0);
    loop {
        match ready(read_video_packet(reader)) {
            Ok(Some(p)) => {
                packets += 1;
                bytes += p.data.len();
                drop(std::hint::black_box(p));
            }
            Ok(None) => return (packets, bytes),
            Err(e) => panic!("the bench stream is well formed: {e}"),
        }
    }
}

/// A reference reader for the same stream that reuses one buffer for every
/// packet: roughly what a pooled receive path could cost. It is a yardstick
/// only and checks nothing a real reader must.
fn receive_reused(reader: &mut BufReader<Chunked<'_>>, buf: &mut Vec<u8>) -> usize {
    let mut packets = 0;
    loop {
        let mut prefix = [0u8; 13];
        match ready(reader.read_exact(&mut prefix)) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return packets,
            Err(e) => panic!("the bench stream is well formed: {e}"),
        }
        let len = u32::from_be_bytes([prefix[0], prefix[1], prefix[2], prefix[3]]) as usize - 9;
        buf.clear();
        let read = ready((&mut *reader).take(len as u64).read_to_end(buf)).expect("read");
        assert_eq!(read, len);
        std::hint::black_box(&*buf);
        packets += 1;
    }
}

fn new_reader<'a>(stream: &'a [u8], chunk: usize, buf_cap: usize) -> BufReader<Chunked<'a>> {
    BufReader::with_capacity(buf_cap, Chunked { data: stream, pos: 0, chunk })
}

#[ignore = "benchmark; run with --ignored --nocapture"]
#[test]
fn mirror_receive_allocations() {
    meta_line();
    let clock_ns = clock_overhead_ns();
    for profile in PROFILES {
        let stream = stream_for(profile);
        for &chunk in CHUNKS {
            // Warm-up, then one counted pass. Counts don't depend on timing.
            receive_all(&mut new_reader(&stream, chunk, profile.buf_cap));
            let mut reader = new_reader(&stream, chunk, profile.buf_cap);
            let ((packets, bytes), counts) = counted(false, || receive_all(&mut reader));
            assert_eq!(packets, profile.packets + 1, "every packet read");

            let mut times = Vec::with_capacity(TIMED_RUNS);
            for _ in 0..TIMED_RUNS {
                let mut reader = new_reader(&stream, chunk, profile.buf_cap);
                let started = Instant::now();
                receive_all(&mut reader);
                times.push(started.elapsed().as_nanos() as f64 / packets as f64);
            }
            let times = sorted(times);

            // The allocator's share of the read time, from a pass with the
            // allocator timed, less what the clock itself cost. Page faults on
            // freshly allocated memory land in the copy, not here: the
            // reused-buffer saving below includes them.
            let mut reader = new_reader(&stream, chunk, profile.buf_cap);
            let started = Instant::now();
            let (_, timed) = counted(true, || receive_all(&mut reader));
            let clock_total = (timed.allocs + timed.reallocs + timed.frees) as f64 * clock_ns;
            let timed_total = started.elapsed().as_nanos() as f64 - clock_total;
            let alloc_ns = (timed.alloc_ns as f64 - clock_total).max(0.0);
            let alloc_pct = 100.0 * alloc_ns / timed_total.max(1.0);

            let mut reused = Vec::with_capacity(profile.key_size.max(profile.avg * 2) + 64 * 1024);
            let mut reader = new_reader(&stream, chunk, profile.buf_cap);
            let (_, reused_counts) = counted(false, || receive_reused(&mut reader, &mut reused));
            let mut ref_times = Vec::with_capacity(TIMED_RUNS);
            for _ in 0..TIMED_RUNS {
                let mut reader = new_reader(&stream, chunk, profile.buf_cap);
                let started = Instant::now();
                receive_reused(&mut reader, &mut reused);
                ref_times.push(started.elapsed().as_nanos() as f64 / packets as f64);
            }
            let ref_times = sorted(ref_times);

            let per = |v: u64| v as f64 / packets as f64;
            let reuse_saving_pct = 100.0 * (1.0 - median(&ref_times) / median(&times).max(1.0));
            println!(
                "[PERF] bench=mirror_rx profile={} chunk={chunk} packets={packets} data_bytes={bytes} \
                 allocs={} reallocs={} frees={} alloc_bytes={} allocs_per_packet={:.3} reallocs_per_packet={:.3} \
                 alloc_bytes_per_packet={:.0} ns_per_packet_median={:.0} ns_per_packet_min={:.0} ns_per_packet_max={:.0} \
                 alloc_time_pct={:.1} reused_allocs={} reused_reallocs={} reused_ns_per_packet_median={:.0} reuse_saving_pct={:.1} \
                 clock_ns={clock_ns:.0} runs={TIMED_RUNS}",
                profile.name,
                counts.allocs,
                counts.reallocs,
                counts.frees,
                counts.bytes,
                per(counts.allocs),
                per(counts.reallocs),
                per(counts.bytes),
                median(&times),
                times[0],
                times[times.len() - 1],
                alloc_pct,
                reused_counts.allocs,
                reused_counts.reallocs,
                median(&ref_times),
                reuse_saving_pct,
            );
        }
    }
}

// ---- Contended store workload ----

fn node_config(dir: &TempDir) -> NodeConfig {
    let mut cfg = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: "Perf PC".into(),
            kind: DeviceKind::Desktop,
            os: "windows".into(),
            os_ver: "11".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        "0.1.0-perf",
    );
    cfg.lan_discovery = false;
    cfg.away_mode = false;
    cfg.localsend_port = 0;
    cfg.key_protector = Some(Arc::new(PlainKeyProtector));
    cfg
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    TimelinePage,
    TimelineSearch,
    TimelineInsert,
    TogglesRead,
    ToggleWrite,
    QueueList,
}

const OPS: [Op; 6] = [
    Op::TimelinePage,
    Op::TimelineSearch,
    Op::TimelineInsert,
    Op::TogglesRead,
    Op::ToggleWrite,
    Op::QueueList,
];

impl Op {
    /// The fixed mix, in percent: reads of what the pages show, writes of
    /// what arrives, and a user flipping a toggle now and then.
    fn pick(roll: u64) -> Op {
        match roll % 100 {
            0..35 => Op::TimelinePage,
            35..45 => Op::TimelineSearch,
            45..70 => Op::TimelineInsert,
            70..85 => Op::TogglesRead,
            85..95 => Op::ToggleWrite,
            _ => Op::QueueList,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Op::TimelinePage => "timeline_page",
            Op::TimelineSearch => "timeline_search",
            Op::TimelineInsert => "timeline_insert",
            Op::TogglesRead => "toggles_read",
            Op::ToggleWrite => "toggle_write",
            Op::QueueList => "queue_list",
        }
    }
}

const SEED_ROWS: usize = 2_000;
/// Calls per phase, split evenly across its threads, so every phase does the same work.
const TOTAL_OPS: usize = 2_400;
const THREADS: &[usize] = &[1, 2, 4, 8];

fn insert(node: &Node, peer: DeviceId, i: usize) {
    node.record_timeline(
        TimelineKind::File,
        peer,
        i.is_multiple_of(2),
        format!("item_{i:05}.dat"),
        format!("detail for entry {i}"),
        format!("C:\\perf\\item_{i:05}.dat"),
        (i as u64 + 1) * 1024,
        0,
        Some(format!("perf-{i:05}")),
    )
    .expect("timeline row recorded");
}

fn run_op(node: &Node, peer: DeviceId, op: Op, n: usize) {
    match op {
        Op::TimelinePage => {
            let page = node
                .timeline_page(&TimelineQuery { limit: 50, ..Default::default() })
                .expect("timeline page");
            std::hint::black_box(page);
        }
        Op::TimelineSearch => {
            let query =
                TimelineQuery { search: Some(format!("item_0{}", n % 10)), limit: 50, ..Default::default() };
            std::hint::black_box(node.timeline_page(&query).expect("timeline search"));
        }
        Op::TimelineInsert => insert(node, peer, 100_000 + n),
        Op::TogglesRead => {
            std::hint::black_box(node.device_toggles(peer).expect("toggles"));
        }
        Op::ToggleWrite => {
            node.set_device_toggle(peer, "clipboard", n.is_multiple_of(2)).expect("toggle set")
        }
        Op::QueueList => {
            std::hint::black_box(node.send_queue(None).expect("send queue"));
        }
    }
}

/// One phase: `threads` threads share `TOTAL_OPS` calls; returns each call's
/// kind and latency, and the phase's wall time.
fn run_phase(node: &Node, peer: DeviceId, threads: usize) -> (Vec<(Op, Duration)>, Duration) {
    let per_thread = TOTAL_OPS / threads;
    let barrier = Arc::new(std::sync::Barrier::new(threads + 1));
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            let node = node.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                // The same schedule for thread `t` in every run.
                let mut rng = Lcg(0x5354_4f52_4500_0000 ^ ((threads as u64) << 8) ^ t as u64);
                let schedule: Vec<Op> = (0..per_thread).map(|_| Op::pick(rng.roll())).collect();
                let mut out = Vec::with_capacity(per_thread);
                barrier.wait();
                for (i, op) in schedule.into_iter().enumerate() {
                    let started = Instant::now();
                    run_op(&node, peer, op, t * per_thread + i);
                    out.push((op, started.elapsed()));
                }
                out
            })
        })
        .collect();
    barrier.wait();
    let started = Instant::now();
    let mut all = Vec::with_capacity(TOTAL_OPS);
    for handle in handles {
        all.extend(handle.join().expect("worker thread"));
    }
    (all, started.elapsed())
}

#[ignore = "benchmark; run with --ignored --nocapture"]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn contended_store_workload() {
    meta_line();
    for &threads in THREADS {
        // A fresh node per phase, so every phase starts from the same store.
        let dir = TempDir::new().expect("temp dir");
        let peer = nectarlink_core::add_ui_check_phone(dir.path()).expect("paired test phone");
        let node = Node::start(node_config(&dir), Arc::new(NoopPlatform)).await.expect("node starts");
        node.set_timeline_retention(TimelineRetention { max_days: 3650, max_entries: 100_000 })
            .expect("retention");
        let worker = node.clone();
        let ((samples, wall), lock) = tokio::task::spawn_blocking(move || {
            for i in 0..SEED_ROWS {
                insert(&worker, peer, i);
            }
            // Count the phase's own calls, not the seeding.
            lock_timing::reset();
            let phase = run_phase(&worker, peer, threads);
            (phase, lock_timing::snapshot())
        })
        .await
        .expect("phase ran");
        assert_eq!(samples.len(), TOTAL_OPS / threads * threads);

        let ops_per_s = samples.len() as f64 / wall.as_secs_f64().max(1e-9);
        println!(
            "[PERF] bench=store_contended threads={threads} ops={} seed_rows={SEED_ROWS} wall_ms={:.1} ops_per_s={:.0}",
            samples.len(),
            wall.as_secs_f64() * 1e3,
            ops_per_s
        );
        let all = sorted(samples.iter().map(|(_, d)| d.as_secs_f64() * 1e6).collect());
        print_op_line(threads, "all", &all);
        for op in OPS {
            let us = sorted(
                samples.iter().filter(|(o, _)| *o == op).map(|(_, d)| d.as_secs_f64() * 1e6).collect(),
            );
            print_op_line(threads, op.name(), &us);
        }
        print_lock_line(threads, &lock);
        node.shutdown().await;
    }
}

/// The store lock's wait and hold over one phase, from the core's probe.
/// Waits growing with threads while holds stay flat mean the calls queue on
/// the one connection rather than each getting slower.
fn print_lock_line(threads: usize, lock: &lock_timing::LockTimes) {
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    let mean = |d: Duration, n: u64| if n == 0 { 0.0 } else { us(d) / n as f64 };
    println!(
        "[PERF] bench=store_lock threads={threads} taken={} released={} \
         wait_total_ms={:.1} wait_mean_us={:.1} wait_max_us={:.1} \
         hold_total_ms={:.1} hold_mean_us={:.1} hold_max_us={:.1}",
        lock.taken,
        lock.released,
        ms(lock.wait_total),
        mean(lock.wait_total, lock.taken),
        us(lock.wait_max),
        ms(lock.hold_total),
        mean(lock.hold_total, lock.released),
        us(lock.hold_max)
    );
}

/// Median and worst always; p95 only from 100 or more calls.
fn print_op_line(threads: usize, op: &str, us: &[f64]) {
    let p95 = if us.len() >= 100 { format!("{:.1}", percentile(us, 95.0)) } else { "na".into() };
    println!(
        "[PERF] bench=store_contended_op threads={threads} op={op} n={} median_us={:.1} p95_us={p95} max_us={:.1}",
        us.len(),
        median(us),
        us.last().copied().unwrap_or(0.0)
    );
}
