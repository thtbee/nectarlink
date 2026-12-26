// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS sound ringing ("find my PC" from phone): the sound picked in
//! Settings, or the system Ping, through `afplay`. A picked sound that
//! won't play falls back to Ping.

use std::{
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const MAX_RING: Duration = Duration::from_secs(60);
const DEFAULT_SOUND: &str = "/System/Library/Sounds/Ping.aiff";
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The `afplay` playing now: its ring's generation and its PID. Changed only
/// under this lock, where a stop also moves the generation on, so a ring's
/// worker never stores or clears another ring's player.
static PLAYER: Mutex<Option<(u64, u32)>> = Mutex::new(None);

fn player() -> MutexGuard<'static, Option<(u64, u32)>> {
    PLAYER.lock().unwrap_or_else(|e| e.into_inner())
}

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
                    let pid = child.id();
                    {
                        let mut current = player();
                        if GENERATION.load(Ordering::SeqCst) == generation {
                            *current = Some((generation, pid));
                        } else {
                            // Stopped since: no stop will find this one.
                            let _ = child.kill();
                        }
                    }
                    // A stop kills the player; only a failure on its own counts.
                    let status = child.wait();
                    {
                        let mut current = player();
                        if *current == Some((generation, pid)) {
                            *current = None;
                        }
                    }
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
        stop(Some(generation));
    });
}

pub fn stop_ringing() {
    stop(None);
}

/// Stops the ring sounding now, or only ring `generation` when given (a newer
/// ring keeps playing), and kills its player, whichever ring it belongs to.
fn stop(generation: Option<u64>) {
    let pid = {
        let mut current = player();
        if generation.is_some_and(|g| GENERATION.load(Ordering::SeqCst) != g) {
            return;
        }
        GENERATION.fetch_add(1, Ordering::SeqCst);
        current.take().map(|(_, pid)| pid)
    };
    if let Some(pid) = pid {
        let _ = std::process::Command::new("kill").arg("-9").arg(pid.to_string()).output();
    }
}
