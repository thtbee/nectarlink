// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One adb command the user typed for one phone (#1733), without Qt: what's typed becomes
//! adb's arguments, or is refused ([`parse`]); adb runs with them, started directly and
//! never through a shell on the PC ([`run`]); what it prints is kept as plain text of
//! a fixed size at most ([`Output`]); file names the phone won't take are found before a
//! copy ([`bad_names`]); and how far an install or a copy is comes from the
//! phone and the files themselves ([`Plan`]).

mod args;
mod names;
mod output;
mod process;
mod progress;

pub use args::{AdbCommand, MAX_COMMAND_BYTES, Refusal, full_args, parse, parse_list};
pub use names::{BadNames, NOT_IN_NAMES, bad_names};
pub use output::{MAX_BYTES, MAX_LINES, Output, Update};
pub use process::{Control, Ended, run};
pub use progress::{Meter, Plan, Progress, Step, Watch};
