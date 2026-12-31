// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Touches into gestures ----

/// How far a finger moves before it's a swipe, as a share of the screen.
const MOVE_SLOP: f32 = 0.02;
/// Held this long without moving, it's a long press.
const LONG_PRESS_AFTER: Duration = Duration::from_millis(500);
/// A long press is held at least this long on the phone, and at most the other.
const LONG_PRESS_MIN_MS: u32 = 650;
const LONG_PRESS_MAX_MS: u32 = 3000;
/// A swipe takes at least this long on the phone (shorter flings), and at most the other.
const SWIPE_MIN_MS: u32 = 100;
const SWIPE_MAX_MS: u32 = 1000;

/// A finger on the window, turned into one gesture when it's lifted.
#[derive(Debug, Default)]
pub struct Finger {
    pub(super) down: Option<(Point, Instant)>,
    pub(super) last: Option<Point>,
}

impl Finger {
    /// The gesture a touch finishes, if it finishes one. An up with no down
    /// before it does nothing.
    pub fn touch(&mut self, action: TouchAction, at: Point, now: Instant) -> Option<Command> {
        match action {
            TouchAction::Down => {
                self.down = Some((at, now));
                self.last = Some(at);
                None
            }
            TouchAction::Move => {
                if self.down.is_some() {
                    self.last = Some(at);
                }
                None
            }
            TouchAction::Up => {
                let (start, when) = self.down.take()?;
                self.last = None;
                let held = now.saturating_duration_since(when);
                let ms = u32::try_from(held.as_millis()).unwrap_or(u32::MAX);
                let moved = (at.x - start.x).abs().max((at.y - start.y).abs()) > MOVE_SLOP;
                Some(if moved {
                    Command::Swipe(start, at, ms.clamp(SWIPE_MIN_MS, SWIPE_MAX_MS))
                } else if held >= LONG_PRESS_AFTER {
                    Command::LongPress(start, ms.clamp(LONG_PRESS_MIN_MS, LONG_PRESS_MAX_MS))
                } else {
                    Command::Tap(start)
                })
            }
        }
    }
}

// ---- The queue ----

/// Most commands waiting for one phone; past it the oldest that isn't typing goes.
pub const MAX_QUEUED: usize = 16;

/// HarmonyOS key codes for Enter and Tab, which typed text uses for line
/// breaks and tabs.
pub(super) const KEY_ENTER: u16 = 2054;
pub(super) const KEY_TAB: u16 = 2049;

/// Part of what's being typed: text, or the Enter and Tab between its lines and fields.
fn is_typing(command: &Command) -> bool {
    matches!(command, Command::Text(_) | Command::Key(KEY_ENTER | KEY_TAB))
}

/// Commands waiting for one phone, in order. Wheel notches at the same spot
/// and typed text join the one before them, so a burst is one command.
#[derive(Debug, Default)]
pub struct Queue {
    pub(super) items: VecDeque<Command>,
    dropped: usize,
    /// Its worker ended: nobody takes anything from here any more.
    pub(super) closed: bool,
}

impl Queue {
    pub fn push(&mut self, command: Command) {
        match (self.items.back_mut(), &command) {
            (Some(Command::Scroll(at, dx, dy)), Command::Scroll(to, more_x, more_y))
                if (at.x - to.x).abs() <= MOVE_SLOP && (at.y - to.y).abs() <= MOVE_SLOP =>
            {
                *dx += more_x;
                *dy += more_y;
                return;
            }
            (Some(Command::Text(text)), Command::Text(more))
                if text.chars().count() + more.chars().count() <= MAX_TEXT_CHARS =>
            {
                text.push_str(more);
                return;
            }
            _ => {}
        }
        if self.items.len() >= MAX_QUEUED {
            // Typed or pasted text is never lost, its line breaks and tabs
            // included: the oldest other command makes room. Typing alone can
            // run past the limit, bounded by what was pasted.
            if let Some(i) = self.items.iter().position(|c| !is_typing(c)) {
                self.items.remove(i);
                self.dropped += 1;
            }
        }
        self.items.push_back(command);
    }

    pub fn pop(&mut self) -> Option<Command> {
        self.items.pop_front()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How many were dropped since last asked.
    pub(super) fn take_dropped(&mut self) -> usize {
        std::mem::take(&mut self.dropped)
    }
}

// ---- Input from the mirror window ----

static FINGERS: Mutex<Option<HashMap<DeviceId, Finger>>> = Mutex::new(None);

/// `window`'s input (one [`controls`]) for the phone, through HDC.
pub fn input(window: Window, input: MirrorInput) {
    let commands: Vec<Command> = match input {
        MirrorInput::Touch { action, x, y, pointer: 0 } => {
            let mut fingers = FINGERS.lock().unwrap_or_else(|e| e.into_inner());
            let finger = fingers.get_or_insert_with(HashMap::new).entry(window.device).or_default();
            finger.touch(action, Point { x, y }, Instant::now()).into_iter().collect()
        }
        // One finger only: HDC's touches are whole gestures.
        MirrorInput::Touch { .. } | MirrorInput::Gamepad { .. } | MirrorInput::Mouse { .. } => Vec::new(),
        MirrorInput::Scroll { x, y, dx, dy, .. } => vec![Command::Scroll(Point { x, y }, dx, dy)],
        MirrorInput::Key { key } => match key_command(&key) {
            Some(command) => vec![command],
            None => {
                tracing::debug!(%key, "HDC has no such key; skipped");
                Vec::new()
            }
        },
        MirrorInput::Text { text } => text_commands(&text),
    };
    if commands.is_empty() {
        return;
    }
    // One that was just ending is replaced by the next.
    let mut worker = worker(window.device);
    while worker.queue.lock().unwrap_or_else(|e| e.into_inner()).closed {
        worker = super::worker::worker(window.device);
    }
    {
        let mut queue = worker.queue.lock().unwrap_or_else(|e| e.into_inner());
        for command in commands {
            queue.push(command);
        }
        let dropped = queue.take_dropped();
        if dropped > 0 {
            tracing::info!(dropped, "HDC fell behind; dropped the oldest input");
        }
    }
    worker.wake.notify_one();
}

/// The phone's screen is showing through HDC: says so, and reads its screen
/// size now so the first tap doesn't wait for it.
pub fn showing(window: Window) {
    crate::mirror::set_notice(window, tr!("Mirror", "Controlling through HDC"));
    let worker = worker(window.device);
    worker.prepare.store(true, Ordering::Relaxed);
    worker.wake.notify_one();
}

/// The window closed: nothing more goes to the phone.
pub fn window_closed(device: DeviceId) {
    stop_worker(&device);
    if let Some(fingers) = FINGERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        fingers.remove(&device);
    }
}
