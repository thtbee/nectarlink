// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- What's saved ----

/// One phone's HDC setup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    #[serde(default)]
    pub enabled: bool,
    /// The `hdc` program the user picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
    /// The phone as HDC names it: a USB serial or a wireless `IP:port`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

impl Binding {
    /// Drops what can't be used: a program that isn't an `hdc` by absolute
    /// path, a target that could read as an option.
    pub(super) fn sanitized(mut self) -> Binding {
        if self.program.as_deref().is_some_and(|p| program_problem_by_name(p).is_some()) {
            self.program = None;
        }
        if self.target.as_deref().is_some_and(|t| !valid_target(t)) {
            self.target = None;
        }
        self
    }

    /// Everything it needs to send input: on, a program and a phone.
    pub fn ready(&self) -> bool {
        self.enabled && self.program.is_some() && self.target.is_some()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Saved {
    /// By device ID.
    #[serde(default)]
    pub(super) phones: HashMap<String, Binding>,
}

static SAVED: Mutex<Option<HashMap<String, Binding>>> = Mutex::new(None);

fn saved_path() -> PathBuf {
    core_host::host().data_dir.join("hdc.json")
}

fn with_saved<T>(f: impl FnOnce(&mut HashMap<String, Binding>) -> T) -> T {
    let mut lock = SAVED.lock().unwrap_or_else(|e| e.into_inner());
    let map = lock.get_or_insert_with(|| {
        std::fs::read_to_string(saved_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Saved>(&s).ok())
            .map(|s| s.phones.into_iter().map(|(k, b)| (k, b.sanitized())).collect())
            .unwrap_or_default()
    });
    f(map)
}

fn save(map: &HashMap<String, Binding>) {
    let path = saved_path();
    let saved = Saved { phones: map.clone() };
    let Ok(json) = serde_json::to_string_pretty(&saved) else { return };
    let tmp = path.with_extension("json.tmp");
    let written = crate::settings::create_private_file(&tmp)
        .and_then(|mut file| std::io::Write::write_all(&mut file, json.as_bytes()));
    match written.and_then(|()| std::fs::rename(&tmp, &path)) {
        Ok(()) => {}
        Err(error) => tracing::warn!(%error, "couldn't save the HDC settings"),
    }
}

/// `device`'s HDC setup (all off for a phone never set up).
pub fn binding(device: &DeviceId) -> Binding {
    with_saved(|m| m.get(&device.to_string()).cloned().unwrap_or_default())
}

pub(super) fn change(device: DeviceId, f: impl FnOnce(&mut Binding)) {
    with_saved(|m| {
        let key = device.to_string();
        let mut binding = m.get(&key).cloned().unwrap_or_default();
        f(&mut binding);
        if binding == Binding::default() {
            m.remove(&key);
        } else {
            m.insert(key, binding);
        }
        save(m);
    });
    core_host::host().hub.changed(Changes::MIRROR);
}

/// Turns HDC control for `device` on or off. Off stops whatever it's doing.
pub fn set_enabled(device: DeviceId, on: bool) {
    change(device, |b| b.enabled = on);
    if !on {
        stop_worker(&device);
    }
}

/// Uses the `hdc` at `path` for `device`, or says why it can't.
pub fn set_program(device: DeviceId, path: &Path) {
    if let Some(problem) = program_problem(path) {
        set_result(device, false, problem.describe());
        return;
    }
    change(device, |b| b.program = Some(path.to_owned()));
    stop_worker(&device);
    clear_result(device);
}

/// Sends `device`'s input to HDC's `target` (one `hdc list targets` gave).
pub fn set_target(device: DeviceId, target: &str) {
    if !valid_target(target) {
        return;
    }
    change(device, |b| b.target = Some(target.to_owned()));
    stop_worker(&device);
    clear_result(device);
}

/// Goes on with the HDC setup of the phone `old`, paired again as `new`.
pub fn move_device(old: DeviceId, new: DeviceId) -> bool {
    stop_worker(&old);
    with_saved(|m| {
        let Some(binding) = m.remove(&old.to_string()) else { return false };
        m.entry(new.to_string()).or_insert(binding);
        save(m);
        true
    })
}

/// A phone that went away forgets its HDC setup.
pub fn forget(device: DeviceId) {
    stop_worker(&device);
    let removed = with_saved(|m| {
        let removed = m.remove(&device.to_string()).is_some();
        if removed {
            save(m);
        }
        removed
    });
    if let Some(ui) = UI.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        ui.remove(&device);
    }
    if removed {
        core_host::host().hub.changed(Changes::MIRROR);
    }
}

/// Whether this PC sends `window`'s input through HDC: a phone's whole
/// screen, a phone that can't take input itself (`input.assist_blocked`),
/// and HDC on and set up for it.
pub fn controls(window: &Window) -> bool {
    window.session == MIRROR_SCREEN
        && binding(&window.device).ready()
        && crate::mirror::phone_input_blocked(&window.device)
}

// ---- Checks on what the user gives ----

/// Why a picked program can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramProblem {
    /// Not a full path.
    NotAbsolute,
    /// On a network share: it would run whatever someone else put there.
    NetworkShare,
    /// Not called `hdc` (`hdc.exe` on Windows).
    NotHdc,
    /// Isn't there.
    Missing,
}

impl ProgramProblem {
    pub fn describe(self) -> String {
        match self {
            ProgramProblem::NotAbsolute | ProgramProblem::Missing => {
                tr!("Hdc", "Couldn't find that program. Pick the hdc program again.")
            }
            ProgramProblem::NetworkShare => {
                tr!("Hdc", "Pick an hdc program on this PC, not on a network share.")
            }
            ProgramProblem::NotHdc => {
                tr!("Hdc", "That isn't the hdc program. Pick hdc from Huawei's command-line tools.")
            }
        }
    }
}

/// What can be told from the path alone.
pub(super) fn program_problem_by_name(path: &Path) -> Option<ProgramProblem> {
    if !path.is_absolute() {
        return Some(ProgramProblem::NotAbsolute);
    }
    let text = path.to_string_lossy();
    if text.starts_with(r"\\") || text.starts_with("//") {
        return Some(ProgramProblem::NetworkShare);
    }
    let stem_is_hdc =
        path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("hdc"));
    let extension_fits = match path.extension().and_then(|e| e.to_str()) {
        None => true,
        Some(e) => cfg!(windows) && e.eq_ignore_ascii_case("exe"),
    };
    (!stem_is_hdc || !extension_fits).then_some(ProgramProblem::NotHdc)
}

/// Why `path` can't be used as the `hdc` program, if it can't.
pub fn program_problem(path: &Path) -> Option<ProgramProblem> {
    program_problem_by_name(path).or_else(|| (!path.is_file()).then_some(ProgramProblem::Missing))
}

/// A phone as HDC names it: a USB serial or `IP:port`, nothing that could
/// read as an option (a leading `-`), a space or a shell character.
pub fn valid_target(target: &str) -> bool {
    !target.is_empty()
        && target.len() <= 128
        && !target.starts_with('-')
        && target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b'[' | b']'))
}

/// A phone's wireless debugging address as `hdc tconn` takes it: an IP
/// address and a port, written the standard way. No host names, so nothing
/// is looked up or scanned.
pub fn wireless_address(text: &str) -> Option<String> {
    text.trim().parse::<SocketAddr>().ok().filter(|a| a.port() != 0).map(|a| a.to_string())
}

/// The phones in `hdc list targets` output: one per line, its first word.
/// "[Empty]" and hdc's own "[Fail]..." lines aren't phones.
pub fn parse_targets(output: &str) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    for line in output.lines() {
        let Some(first) = line.split_whitespace().next() else { continue };
        if first.starts_with('[') && !first.contains("]:") {
            continue;
        }
        if valid_target(first) && !targets.iter().any(|t| t == first) {
            targets.push(first.to_owned());
        }
    }
    targets
}
