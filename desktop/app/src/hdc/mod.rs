// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Taps, keys and text on a HarmonyOS phone's mirrored screen through
//! Huawei's HDC tool (#541). HarmonyOS 5 and later run Android apps in a
//! container that won't run accessibility services, so the phone app can't
//! take this PC's input; the phone's own debugging bridge can.
//!
//! Off by default and set per phone in Settings › Control. The user picks
//! the `hdc` program (never bundled, never looked for on PATH) and the
//! phone it should reach; input for that phone's whole-screen window then
//! goes to `hdc -t <phone> shell <command>` instead of the phone app.
//!
//! Only fixed command templates with numbers and quoted text are ever sent:
//! nothing typed anywhere becomes a shell command of its own. Each command is
//! one short `hdc` run (the reporter measured that a kept-open shell saves
//! little), one at a time per phone; a gesture goes when the mouse is let
//! go, because a command takes about a fifth of a second.

use std::{
    collections::{HashMap, VecDeque},
    io::Read,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, MIRROR_SCREEN, MirrorInput, TouchAction};
use serde::{Deserialize, Serialize};

use crate::{core_host, i18n::tr, mirror::Window, state::Changes};

mod commands;
mod input;
mod saved;
mod ui;
mod worker;

pub use commands::*;
pub use input::*;
pub use saved::*;
pub use ui::*;
use worker::*;

#[cfg(test)]
mod tests;
