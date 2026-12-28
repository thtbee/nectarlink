// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! For the app dying with a key down. Windows, macOS and X11 leave a key that a
//! program pressed down when the program ends, however it ends. So before
//! the first one, NectarLink starts a second, small copy of itself and tells it
//! through a pipe what it's about to press, and what it let go of. The pipe closes
//! when NectarLink is gone, by a crash or from the Task Manager too, and the copy
//! lets go of what's left.

use std::{
    collections::BTreeSet,
    io::{self, BufRead, Write},
    time::{Duration, Instant},
};

/// How long the second copy stays once nothing is down.
pub const REST_AFTER: Duration = Duration::from_secs(60);

/// This side of the pipe. `start` starts the second copy.
pub struct Guard<W: Write, F: FnMut() -> io::Result<W>> {
    start: F,
    pipe: Option<W>,
    /// What's down now, or about to be.
    owed: BTreeSet<u32>,
    idle_since: Option<Instant>,
}

impl<W: Write, F: FnMut() -> io::Result<W>> std::fmt::Debug for Guard<W, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Guard")
            .field("runs", &self.pipe.is_some())
            .field("owed", &self.owed.len())
            .finish_non_exhaustive()
    }
}

impl<W: Write, F: FnMut() -> io::Result<W>> Guard<W, F> {
    pub fn new(start: F) -> Self {
        Self { start, pipe: None, owed: BTreeSet::new(), idle_since: None }
    }

    /// To be called before `code` is pressed. `false` when the second copy
    /// can't be told: then it must not be pressed.
    pub fn about_to_press(&mut self, code: u32) -> bool {
        self.owed.insert(code);
        self.idle_since = None;
        let told = self.pipe.as_mut().is_some_and(|pipe| tell(pipe, '+', code).is_ok());
        if told || self.start_anew().is_ok() {
            return true;
        }
        self.owed.remove(&code);
        self.pipe = None;
        false
    }

    /// To be called once `code` was let go of.
    pub fn let_go(&mut self, code: u32, now: Instant) {
        self.owed.remove(&code);
        // One it doesn't hear of is let go of twice, which does nothing.
        if let Some(pipe) = &mut self.pipe {
            let _ = tell(pipe, '-', code);
        }
        if self.owed.is_empty() {
            self.idle_since = Some(now);
        }
    }

    /// Ends the second copy when nothing has been down for [`REST_AFTER`]. How long
    /// until that, or `None` when there's nothing to wait for.
    pub fn rest(&mut self, now: Instant) -> Option<Duration> {
        self.pipe.as_ref()?;
        let left = REST_AFTER.saturating_sub(now.saturating_duration_since(self.idle_since?));
        if left.is_zero() {
            self.pipe = None;
            return None;
        }
        Some(left)
    }

    /// Starts a second copy and tells it everything that's down.
    fn start_anew(&mut self) -> io::Result<()> {
        // The old one, if it's there, lets go of what it knew when its pipe closes: only
        // after a failed write, which says it isn't.
        self.pipe = None;
        let mut pipe = (self.start)()?;
        for &code in &self.owed {
            tell(&mut pipe, '+', code)?;
        }
        self.pipe = Some(pipe);
        Ok(())
    }
}

fn tell(pipe: &mut impl Write, what: char, code: u32) -> io::Result<()> {
    pipe.write_all(format!("{what}{code}\n").as_bytes())?;
    pipe.flush()
}

/// The second copy's part: reads until the pipe closes, and gives what was left down.
pub fn left_down(mut pipe: impl BufRead) -> BTreeSet<u32> {
    let mut down = BTreeSet::new();
    let mut line = String::new();
    loop {
        line.clear();
        match pipe.read_line(&mut line) {
            Ok(0) | Err(_) => return down,
            Ok(_) => {}
        }
        // One without its end was cut off as the app died, before the press.
        let Some(line) = line.strip_suffix('\n') else { return down };
        if let Some(code) = line.strip_prefix('+').and_then(|code| code.parse().ok()) {
            down.insert(code);
        } else if let Some(code) = line.strip_prefix('-').and_then(|code| code.parse().ok()) {
            down.remove(&code);
        }
    }
}
