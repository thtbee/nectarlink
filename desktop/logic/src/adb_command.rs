// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One adb command the user typed for one phone (#1733), without Qt: what's typed becomes
//! adb's arguments, or is refused ([`parse`]); adb runs with them, started directly and
//! never through a shell on the PC ([`run`]); and what it prints is kept as plain text of
//! a fixed size at most ([`Output`]).

mod args;
mod output;
mod process;

pub use args::{AdbCommand, MAX_COMMAND_BYTES, Refusal, full_args, parse};
pub use output::{MAX_BYTES, MAX_LINES, Output, Update};
pub use process::{Control, Ended, run};
