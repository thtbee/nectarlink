// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

pub(super) const DEFAULT_QUANTUM_TICKS: u64 = 100_000;
const ALIGN_WAIT: Duration = Duration::from_millis(20);
pub(super) const MAX_SUBTRACTORS: usize = 8;
/// The most packets a subtracted stream keeps waiting for the main one,
/// about 640 ms: while the main stream sends nothing (silent or stalled),
/// nothing drains them, and older ones would be passed over anyway.
const MAX_REF_PACKETS: usize = 64;

/// Returns whether `pid` equals `ancestor` or descends from it through `parents`.
pub(super) fn is_self_or_descendant(mut pid: u32, ancestor: u32, parents: &HashMap<u32, u32>) -> bool {
    if pid == 0 || ancestor == 0 {
        return false;
    }
    for _ in 0..64 {
        if pid == ancestor {
            return true;
        }
        let Some(&next) = parents.get(&pid) else { break };
        if next == 0 || next == pid {
            break;
        }
        pid = next;
    }
    false
}

/// Chooses process trees on non-default endpoints (`other_pids`) to subtract
/// from Windows' system-wide process loopback so virtual audio routers
/// (FxSound, Sonar, Voicemeeter, etc.) neither double desktop audio nor feed
/// NectarLink's phone audio back to the phone (#281).
///
/// Skips NectarLink itself, its descendants (already excluded), and its
/// ancestors (subtracting a parent like `explorer.exe` or a shell/terminal
/// process tree would subtract NectarLink itself via process-tree loopback),
/// and deduplicates nested candidates so a subtree is never subtracted twice.
/// Does not filter out PIDs that also appear in the default endpoint's
/// session list: Windows Core Audio reports WASAPI loopback capture sessions
/// (`AUDCLNT_STREAMFLAGS_LOOPBACK`, which routers like FxSound open on their
/// default virtual endpoint to read desktop audio) as `AudioSessionStateActive`
/// in `IAudioSessionManager2::GetSessionEnumerator()`, indistinguishable from
/// render sessions.
pub(super) fn select_subtraction_pids(
    self_pid: u32,
    other_pids: &[u32],
    parents: &HashMap<u32, u32>,
) -> Vec<u32> {
    let mut unique = Vec::new();
    for &pid in other_pids {
        if pid == 0 || unique.contains(&pid) {
            continue;
        }
        if is_self_or_descendant(pid, self_pid, parents) || is_self_or_descendant(self_pid, pid, parents) {
            continue;
        }
        unique.push(pid);
    }
    unique
        .iter()
        .copied()
        .filter(|&pid| {
            !unique.iter().any(|&other| other != pid && is_self_or_descendant(pid, other, parents))
        })
        .take(MAX_SUBTRACTORS)
        .collect()
}

pub(super) struct QuantumPacket {
    pub(super) qpc: u64,
    pub(super) arrived: Instant,
    pub(super) samples: Vec<f32>,
}

#[derive(Default)]
struct RefQueue {
    packets: VecDeque<QuantumPacket>,
    seen_any: bool,
}

/// Aligns Windows `PROCESS_LOOPBACK` streams by their shared AudioEngine
/// `qpc_pos` mix tick and subtracts unwanted non-default render streams (#281).
pub(super) struct QuantumMixer {
    main: VecDeque<QuantumPacket>,
    refs: HashMap<u32, RefQueue>,
    quantum_ticks: u64,
    last_main_qpc: Option<u64>,
}

impl QuantumMixer {
    pub(super) fn new() -> Self {
        Self {
            main: VecDeque::new(),
            refs: HashMap::new(),
            quantum_ticks: DEFAULT_QUANTUM_TICKS,
            last_main_qpc: None,
        }
    }

    pub(super) fn push_main(&mut self, qpc: u64, samples: Vec<f32>, now: Instant) {
        if let Some(prev) = self.last_main_qpc {
            let dt = qpc.saturating_sub(prev);
            if dt > 1_000 && dt < self.quantum_ticks * 4 {
                self.quantum_ticks = dt;
            }
        }
        self.last_main_qpc = Some(qpc);
        self.main.push_back(QuantumPacket { qpc, arrived: now, samples });
    }

    pub(super) fn push_ref(&mut self, pid: u32, qpc: u64, samples: Vec<f32>, now: Instant) {
        let entry = self.refs.entry(pid).or_default();
        entry.seen_any = true;
        entry.packets.push_back(QuantumPacket { qpc, arrived: now, samples });
        while entry.packets.len() > MAX_REF_PACKETS {
            entry.packets.pop_front();
        }
    }

    #[cfg(test)]
    pub(super) fn waiting_refs(&self, pid: u32) -> usize {
        self.refs.get(&pid).map_or(0, |queue| queue.packets.len())
    }

    pub(super) fn retain_refs(&mut self, active_pids: &HashSet<u32>) {
        self.refs.retain(|pid, _| active_pids.contains(pid));
        for &pid in active_pids {
            self.refs.entry(pid).or_default();
        }
    }

    pub(super) fn pop_ready(&mut self, now: Instant) -> Option<Vec<f32>> {
        let front = self.main.front()?;
        let tol = (self.quantum_ticks / 2).max(1);
        let q = front.qpc;
        let timed_out = now.duration_since(front.arrived) >= ALIGN_WAIT;

        for queue in self.refs.values_mut() {
            while let Some(r) = queue.packets.front() {
                if r.qpc + tol < q {
                    queue.packets.pop_front();
                } else {
                    break;
                }
            }
            if !timed_out && queue.seen_any && queue.packets.is_empty() {
                return None;
            }
        }

        let mut pkt = self.main.pop_front()?;
        for (&pid, queue) in &mut self.refs {
            if let Some(r) = queue.packets.front()
                && r.qpc.abs_diff(pkt.qpc) <= tol
            {
                let r_pkt = queue.packets.pop_front()?;
                if r_pkt.samples.len() == pkt.samples.len() {
                    for (dst, &sub) in pkt.samples.iter_mut().zip(&r_pkt.samples) {
                        *dst = (*dst - sub).clamp(-1.0, 1.0);
                    }
                } else {
                    tracing::debug!(
                        pid,
                        main_len = pkt.samples.len(),
                        ref_len = r_pkt.samples.len(),
                        "skipping audio subtraction due to mismatched packet length"
                    );
                }
            }
        }
        Some(pkt.samples)
    }
}
