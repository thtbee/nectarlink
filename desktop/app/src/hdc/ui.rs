// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Settings: phones, wireless, test ----

/// What Settings shows for one phone while it does something.
#[derive(Debug, Clone, Default)]
pub struct Ui {
    /// The phones `hdc list targets` gave, once asked.
    pub targets: Option<Vec<String>>,
    /// "", "listing", "connecting" or "testing".
    pub busy: &'static str,
    /// The last test or problem: worked, and what to say.
    pub result: Option<(bool, String)>,
}

pub(super) static UI: Mutex<Option<HashMap<DeviceId, Ui>>> = Mutex::new(None);

/// `device`'s Settings state.
pub fn ui(device: &DeviceId) -> Ui {
    UI.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(device).cloned())
        .unwrap_or_default()
}

fn with_ui(device: DeviceId, f: impl FnOnce(&mut Ui)) {
    {
        let mut lock = UI.lock().unwrap_or_else(|e| e.into_inner());
        f(lock.get_or_insert_with(HashMap::new).entry(device).or_default());
    }
    core_host::host().hub.changed(Changes::MIRROR);
}

pub(super) fn set_result(device: DeviceId, ok: bool, text: String) {
    with_ui(device, |u| u.result = Some((ok, text)));
}

pub(super) fn clear_result(device: DeviceId) {
    with_ui(device, |u| u.result = None);
}

/// Starts `job` on its own thread with `busy` showing, unless one runs.
fn busy_job(device: DeviceId, busy: &'static str, job: impl FnOnce(&Path) + Send + 'static) {
    let Some(program) = binding(&device).program else {
        set_result(device, false, tr!("Hdc", "Pick the hdc program first."));
        return;
    };
    let mut started = false;
    with_ui(device, |u| {
        if u.busy.is_empty() {
            u.busy = busy;
            u.result = None;
            started = true;
        }
    });
    if !started {
        return;
    }
    let ran = nectarlink_core::threads::spawn("hdc-settings", move || {
        job(&program);
        with_ui(device, |u| u.busy = "");
    });
    if ran.is_none() {
        with_ui(device, |u| u.busy = "");
    }
}

/// Lists the phones HDC sees (`hdc list targets`).
pub fn refresh_targets(device: DeviceId) {
    busy_job(device, "listing", move |program| match run(program, &["list", "targets"], None) {
        Ok(out) => {
            let targets = parse_targets(&out);
            with_ui(device, |u| u.targets = Some(targets));
        }
        Err(error) => set_result(device, false, error.describe()),
    });
}

/// Connects HDC to a phone's wireless debugging address (`hdc tconn`) and
/// uses it for `device`.
pub fn add_wireless(device: DeviceId, address: &str) {
    let Some(address) = wireless_address(address) else {
        set_result(
            device,
            false,
            tr!("Hdc", "Type the address as the phone shows it, like 192.168.1.20:5555."),
        );
        return;
    };
    busy_job(device, "connecting", move |program| match run(program, &["tconn", &address], None) {
        Ok(out) if !out.contains("[Fail]") => {
            change(device, |b| b.target = Some(address.clone()));
            stop_worker(&device);
            let targets = run(program, &["list", "targets"], None).map(|out| parse_targets(&out)).ok();
            with_ui(device, |u| {
                let mut list = targets.unwrap_or_default();
                if !list.contains(&address) {
                    list.push(address.clone());
                }
                u.targets = Some(list);
            });
        }
        Ok(out) => set_result(device, false, first_line(&out)),
        Err(error) => set_result(device, false, error.describe()),
    });
}

/// Presses Home on the phone through HDC and says how it went.
pub fn test(device: DeviceId) {
    let Some(target) = binding(&device).target else {
        set_result(device, false, tr!("Hdc", "Choose the phone first."));
        return;
    };
    busy_job(device, "testing", move |program| {
        let home = shell_line(&Command::Key(1), Screen { width: 1, height: 1 }, TextWay::AtFocus);
        let result = home.map(|line| run_line_reconnecting(program, &target, &line, None));
        match result {
            Some(Ok((Outcome::Done, _))) => set_result(device, true, tr!("Hdc", "Worked")),
            Some(Ok((Outcome::Failed(_, first) | Outcome::Unreachable(first), _))) => {
                let text = if first.is_empty() { tr!("Hdc", "HDC couldn't reach the phone.") } else { first };
                set_result(device, false, text);
            }
            Some(Err(error)) => set_result(device, false, error.describe()),
            None => {}
        }
    });
}

fn first_line(out: &str) -> String {
    out.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(200).collect())
        .unwrap_or_else(|| tr!("Hdc", "HDC couldn't reach the phone."))
}
