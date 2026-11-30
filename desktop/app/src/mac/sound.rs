// SPDX-License-Identifier: GPL-3.0-or-later
//! macOS sound ringing ("find my PC" from phone): the sound picked in
//! Settings, or the system Ping, through `afplay`. A picked sound that
//! won't play falls back to Ping.

use std::{
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
    time::Duration,
};

const MAX_RING: Duration = Duration::from_secs(60);
const DEFAULT_SOUND: &str = "/System/Library/Sounds/Ping.aiff";
static GENERATION: AtomicU64 = AtomicU64::new(0);
static CURRENT_PID: AtomicU32 = AtomicU32::new(0);

pub fn start_ringing() {
    ring_for(MAX_RING);
}

/// Rings with the picked sound (or Ping) for at most `duration`.
pub fn ring_for(duration: Duration) {
    stop_ringing();
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = std::thread::Builder::new().name("mac-ring".into()).spawn(move || {
        let mut custom = crate::ring_sound::current();
        let start = std::time::Instant::now();
        while start.elapsed() < duration && GENERATION.load(Ordering::SeqCst) == generation {
            let sound = custom.clone().unwrap_or_else(|| DEFAULT_SOUND.into());
            let failed = match std::process::Command::new("afplay").arg(&sound).spawn() {
                Ok(mut child) => {
                    CURRENT_PID.store(child.id(), Ordering::SeqCst);
                    // A stop that came before the line above found no player
                    // to kill, and a long file would play to its end.
                    if GENERATION.load(Ordering::SeqCst) != generation {
                        let _ = child.kill();
                    }
                    // A stop kills the player; only a failure on its own counts.
                    let status = child.wait();
                    CURRENT_PID.store(0, Ordering::SeqCst);
                    GENERATION.load(Ordering::SeqCst) == generation
                        && !status.is_ok_and(|status| status.success())
                }
                Err(_) => true,
            };
            if failed && custom.is_some() {
                tracing::warn!("the ring sound won't play; ringing with the default");
                custom = None;
                continue;
            }
            std::thread::sleep(Duration::from_millis(600));
        }
    });
    // A long sound file still stops on time.
    let _ = std::thread::Builder::new().name("mac-ring-timeout".into()).spawn(move || {
        std::thread::sleep(duration);
        if GENERATION.load(Ordering::SeqCst) == generation {
            stop_ringing();
        }
    });
}

pub fn stop_ringing() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let pid = CURRENT_PID.swap(0, Ordering::SeqCst);
    if pid != 0 {
        let _ = std::process::Command::new("kill").arg("-9").arg(pid.to_string()).output();
    }
}
