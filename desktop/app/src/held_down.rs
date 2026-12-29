// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Holds keys and mouse buttons down on this PC for phones (`input.hold`,
//! `docs/protocol/remote.md` §3.5). The rules are in
//! [`nectarlink_desktop_logic::held_input`]; this has its thread, the system's
//! keys and buttons, and the second copy of NectarLink that lets go of them
//! when this one dies.

use std::{
    io,
    process::{ChildStdin, Command, ExitCode, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, MouseButton, RemoteHold};
use nectarlink_desktop_logic::held_input::{
    Hands, Held, Hold, Leave, button_bit,
    guard::{Guard, left_down},
};

use crate::platform::input;

/// Starts the second copy instead of the app; see [`second_copy_main`].
const ARG: &str = "--let-go-of-keys";
/// How long quitting waits for everything to be let go.
const END_WITHIN: Duration = Duration::from_secs(1);
/// How often the second copy tries again while input doesn't reach the desktop.
const TRY_AGAIN: Duration = Duration::from_millis(500);
/// Set in a code the second copy gets for a button; the rest is its bit.
const BUTTON: u32 = 1 << 31;
const BUTTONS: [MouseButton; 3] = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];

enum Cmd {
    Set { phone: DeviceId, hold: Hold, came: Instant },
    Leave { phone: DeviceId, why: Leave },
    End(Sender<bool>),
}

static WORKER: OnceLock<Sender<Cmd>> = OnceLock::new();
/// NectarLink quits: nothing is pressed any more.
static ENDED: AtomicBool = AtomicBool::new(false);

/// `phone` said what it has down. Doesn't wait for it to be done.
pub fn set(phone: DeviceId, hold: RemoteHold) -> Result<(), String> {
    let hold = Hold {
        session: hold.session,
        n: hold.n,
        keys: hold.keys,
        buttons: hold.buttons.iter().fold(0, |bits, &button| bits | button_bit(button)),
    };
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        nectarlink_core::threads::spawn("held-keys", move || run(&rx));
        tx
    });
    worker
        .send(Cmd::Set { phone, hold, came: Instant::now() })
        .map_err(|_| "nothing can be held down here now".to_owned())
}

/// `phone`'s connection ended, or it isn't paired any more.
pub fn gone(phone: DeviceId) {
    if let Some(worker) = WORKER.get() {
        let now = crate::core_host::node().and_then(|node| node.session_epoch(&phone));
        let _ = worker.send(Cmd::Leave { phone, why: Leave::Gone { now } });
    }
}

/// `phone` may not control this PC any more.
pub fn not_allowed(phone: DeviceId) {
    if let Some(worker) = WORKER.get() {
        let _ = worker.send(Cmd::Leave { phone, why: Leave::NotAllowed });
    }
}

/// Lets go of everything, for good: NectarLink quits.
pub fn end() {
    ENDED.store(true, Ordering::Release);
    let Some(worker) = WORKER.get() else { return };
    let (done, wait) = mpsc::channel();
    if worker.send(Cmd::End(done)).is_err() {
        return;
    }
    if wait.recv_timeout(END_WITHIN) != Ok(true) {
        tracing::warn!("a held key couldn't be let go of before quitting; it's left to the second copy");
    }
}

fn run(rx: &Receiver<Cmd>) {
    let mut held = Held::new(System { guard: Guard::new(start_second_copy) });
    loop {
        let now = Instant::now();
        let waits = [held.next_look(now), held.hands().guard.rest(now)];
        let next = match waits.into_iter().flatten().min() {
            Some(wait) => rx.recv_timeout(wait),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(Cmd::Set { phone, hold, came }) if !ENDED.load(Ordering::Acquire) => {
                held.set(phone, hold, came, Instant::now());
            }
            Ok(Cmd::Set { .. }) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Cmd::Leave { phone, why }) => held.leave(phone, why, Instant::now()),
            Ok(Cmd::End(done)) => {
                let _ = done.send(held.end(Instant::now()));
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = Instant::now();
        if held.next_look(now).is_some() {
            for phone in held.look(now) {
                tracing::info!(peer = %phone.short(), "a phone went quiet with keys held down; let go of them");
            }
        }
    }
}

/// This PC's keyboard and mouse.
struct System {
    guard: Guard<ChildStdin, fn() -> io::Result<ChildStdin>>,
}

impl Hands for System {
    type Pressed = input::HeldKey;

    fn reaches(&mut self) -> bool {
        input::held_input_reaches()
    }

    fn press(&mut self, key: &'static str) -> Option<input::HeldKey> {
        let held = input::held_key(key)?;
        if let Some(code) = held.code()
            && !self.guard.about_to_press(code)
        {
            tracing::warn!("a key isn't held down: nothing would let go of it if NectarLink crashed");
            return None;
        }
        // Part of a failed one may have arrived: let go of, now or as soon as it can be.
        if input::hold_key(&held) || !self.release(&held) { Some(held) } else { None }
    }

    fn repeat(&mut self, held: &input::HeldKey) {
        input::repeat_held_key(held);
    }

    fn release(&mut self, held: &input::HeldKey) -> bool {
        let taken = input::let_go_of_key(held);
        // Looked at after it was sent: a prompt that came up just before swallowed it.
        if !taken || !input::held_input_reaches() {
            return false;
        }
        if let Some(code) = held.code() {
            self.guard.let_go(code, Instant::now());
        }
        true
    }

    fn buttons(&mut self, phone: DeviceId, before: u8, now: u8) -> bool {
        let code = |button| BUTTON | u32::from(button_bit(button));
        let mut may = now;
        if input::held_buttons_outlive_us() {
            for button in BUTTONS {
                let bit = button_bit(button);
                if now & !before & bit != 0 && !self.guard.about_to_press(code(button)) {
                    may &= !bit;
                }
            }
        }
        crate::remote::hold_buttons(phone, before, may);
        if before & !now != 0 && !input::held_input_reaches() {
            return false;
        }
        for button in BUTTONS {
            // Another phone may hold it still.
            if before & !now & button_bit(button) != 0 && !crate::remote::is_button_held(button) {
                self.guard.let_go(code(button), Instant::now());
            }
        }
        true
    }

    fn repeats(&mut self) -> Option<(Duration, Duration)> {
        input::held_key_repeats()
    }
}

/// Starts this program again as the second copy, and gives the pipe to it.
fn start_second_copy() -> io::Result<ChildStdin> {
    // The file may have been replaced by an update since this one started.
    #[cfg(target_os = "linux")]
    let mut command = Command::new("/proc/self/exe");
    #[cfg(not(target_os = "linux"))]
    let mut command = Command::new(std::env::current_exe()?);
    #[cfg(target_os = "linux")]
    crate::platform::launch_env::for_own_program(&mut command);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child =
        command.arg(ARG).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let pipe = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    // It ends by itself once the pipe closes.
    nectarlink_core::threads::spawn("held-keys-copy", move || child.wait());
    Ok(pipe)
}

/// The second copy: `nectarlink-desktop --let-go-of-keys` waits until the app is
/// gone and lets go of what that had down. `None` for any other command line.
pub fn second_copy_main() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(ARG.as_ref()) || args.next().is_some() {
        return None;
    }
    // A first look now, while the desktop is the user's: it tells a PC where the look
    // never works from one with another user in front later.
    let _ = input::held_input_reaches();
    let mut left = left_down(io::stdin().lock());
    loop {
        left.retain(|&code| !let_go_of_code(code));
        if left.is_empty() {
            return Some(ExitCode::SUCCESS);
        }
        // The lock screen, say: for as long as it takes.
        std::thread::sleep(TRY_AGAIN);
    }
}

/// Lets go of what another copy pressed. `false` when it may not have arrived.
fn let_go_of_code(code: u32) -> bool {
    if !input::held_input_reaches() {
        return false;
    }
    if code & BUTTON != 0 {
        for button in BUTTONS.into_iter().filter(|&button| code & u32::from(button_bit(button)) != 0) {
            input::release_button_of_another_copy(button);
        }
    } else if let Some(held) = input::HeldKey::of_code(code) {
        if !input::let_go_of_key(&held) {
            return false;
        }
    }
    input::held_input_reaches()
}
