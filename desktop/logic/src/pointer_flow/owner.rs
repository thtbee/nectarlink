// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::sync::{Mutex, MutexGuard};

use nectarlink_core::DeviceId;

/// Whose mouse is where, one at a time: this computer's own is at home or on
/// another device, or another computer's is here. Two that reach for each other
/// at once would else steer each other in a circle, or pass the pointer back
/// and forth. Asking and taking are one step.
#[derive(Debug, Default)]
pub struct MouseOwner(Mutex<Whose>);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Whose {
    #[default]
    Home,
    /// On another device, or on its way there.
    Away,
    /// This computer's mouse is here. Whether the user was told, when they
    /// pushed this one's own against an edge.
    Guest(DeviceId, bool),
    /// It still is, and this one's is on its way to that computer, whose mouse
    /// goes home for it ([`MouseOwner::go_to`]). The guest stays if it doesn't.
    Swapping(DeviceId, bool),
}

impl MouseOwner {
    pub const fn new() -> Self {
        MouseOwner(Mutex::new(Whose::Home))
    }

    fn whose(&self) -> MutexGuard<'_, Whose> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// This computer's mouse wants to go over to another device. Not while
    /// another one's is here.
    pub fn go_away(&self) -> bool {
        let mut whose = self.whose();
        let may = matches!(*whose, Whose::Home | Whose::Away);
        if may {
            *whose = Whose::Away;
        }
        may
    }

    /// The same, to `device`: also while that one's own mouse is here. One pointer
    /// for both, whichever mouse is in the hand (Discussion #432).
    pub fn go_to(&self, device: DeviceId) -> bool {
        let mut whose = self.whose();
        match *whose {
            Whose::Home | Whose::Away => *whose = Whose::Away,
            Whose::Guest(guest, told) if guest == device => *whose = Whose::Swapping(guest, told),
            Whose::Guest(..) | Whose::Swapping(..) => return false,
        }
        true
    }

    /// It's back, or never left.
    pub fn come_back(&self) {
        let mut whose = self.whose();
        match *whose {
            Whose::Away => *whose = Whose::Home,
            Whose::Swapping(guest, told) => *whose = Whose::Guest(guest, told),
            Whose::Home | Whose::Guest(..) => {}
        }
    }

    /// The mouse of `from` wants to come in. Not while this one's is away, nor
    /// while a third one's is here.
    pub fn let_in(&self, from: DeviceId) -> bool {
        let mut whose = self.whose();
        let now = *whose;
        match now {
            Whose::Home => *whose = Whose::Guest(from, false),
            Whose::Guest(guest, _) if guest == from => {}
            Whose::Guest(..) | Whose::Swapping(..) | Whose::Away => return false,
        }
        true
    }

    /// The mouse of `from` went back.
    pub fn let_out(&self, from: DeviceId) {
        let mut whose = self.whose();
        match *whose {
            Whose::Guest(guest, _) if guest == from => *whose = Whose::Home,
            Whose::Swapping(guest, _) if guest == from => *whose = Whose::Away,
            _ => {}
        }
    }

    /// The computer whose mouse is here.
    pub fn guest(&self) -> Option<DeviceId> {
        match *self.whose() {
            Whose::Guest(guest, _) | Whose::Swapping(guest, _) => Some(guest),
            Whose::Home | Whose::Away => None,
        }
    }

    /// Whether to tell the user that another computer's mouse is here: once a visit.
    pub fn tell_of_guest(&self) -> bool {
        match &mut *self.whose() {
            Whose::Guest(_, told) | Whose::Swapping(_, told) => !std::mem::replace(told, true),
            Whose::Home | Whose::Away => false,
        }
    }
}
