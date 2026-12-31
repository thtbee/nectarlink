// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::Monitor;

/// The monitors as the system last said which they are. Windows doesn't say
/// while the PC is locked or asks for permission (UAC), and a device that
/// reconnects then would find its monitor gone.
#[derive(Debug, Default)]
pub struct KnownMonitors(Vec<(String, Monitor)>);

impl KnownMonitors {
    pub const fn new() -> Self {
        KnownMonitors(Vec::new())
    }

    /// Fills in `now`: each monitor with what the system calls it for the
    /// moment, and an empty `id` where it doesn't say which it is. One that has
    /// the name and place of a known one is that one; any other has its name for
    /// an ID until the system says. Also whether the system said it of all: one
    /// that took a known one's place meanwhile is only told from it then.
    pub fn complete(&mut self, now: Vec<(String, Monitor)>) -> (Vec<Monitor>, bool) {
        let mut all_said = true;
        let monitors = now
            .into_iter()
            .map(|(name, mut monitor)| {
                if !monitor.id.is_empty() {
                    self.0.retain(|(before, known)| *before != name && known.id != monitor.id);
                    self.0.push((name, monitor.clone()));
                    return monitor;
                }
                all_said = false;
                let same =
                    |(before, known): &&(String, Monitor)| *before == name && known.bounds == monitor.bounds;
                match self.0.iter().find(same) {
                    Some((_, known)) => {
                        monitor.id.clone_from(&known.id);
                        monitor.name.clone_from(&known.name);
                        monitor.number = known.number;
                    }
                    None => monitor.id = name,
                }
                monitor
            })
            .collect();
        (monitors, all_said)
    }
}
