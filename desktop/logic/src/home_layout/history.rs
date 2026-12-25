// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Undo and redo for one device's Home, and the edit session's start.
#[derive(Clone, Debug, Default)]
pub struct History {
    undo: Vec<HomeLayout>,
    redo: Vec<HomeLayout>,
    /// Where the open edit session started.
    session: Option<HomeLayout>,
    /// Where the last edit session started, while "Undo" on its toast can
    /// still put it back.
    ended: Option<HomeLayout>,
}

impl History {
    /// A change was made from `before`: it can be undone, and what was undone can't be redone.
    pub fn record(&mut self, before: HomeLayout) {
        self.undo.push(before);
        if self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.ended = None;
    }

    pub fn undo(&mut self, current: HomeLayout) -> Option<HomeLayout> {
        let previous = self.undo.pop()?;
        self.redo.push(current);
        Some(previous)
    }

    pub fn redo(&mut self, current: HomeLayout) -> Option<HomeLayout> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Edit mode opened: a fresh undo stack, and where the session started.
    pub fn begin_session(&mut self, current: HomeLayout) {
        self.undo.clear();
        self.redo.clear();
        self.ended = None;
        self.session = Some(current);
    }

    /// Edit mode closed. Whether the session changed anything, which "Undo"
    /// on its toast can then put back with [`History::revert_session`].
    pub fn end_session(&mut self, current: &HomeLayout) -> bool {
        let start = self.session.take();
        let changed = start.as_ref().is_some_and(|s| s != current);
        self.ended = if changed { start } else { None };
        changed
    }

    /// The layout the last edit session started from, as one more undo step.
    pub fn revert_session(&mut self, current: HomeLayout) -> Option<HomeLayout> {
        let start = self.ended.take()?;
        self.record(current);
        Some(start)
    }
}
