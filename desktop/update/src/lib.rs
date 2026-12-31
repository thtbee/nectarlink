// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! NectarLink's updater for Windows, and what it shares with the app.
//!
//! `nectarlink-updater.exe` lives in `updater` in the install folder, which an update leaves
//! alone, so it can wait for setup and works when the app doesn't. The update task runs it as
//! SYSTEM ([`service`]); setup runs it to swap the files ([`installed`]) and registers the tasks
//! ([`tasks`]); and the app leaves it waiting, as the user, to open the new version
//! ([`open`]) and watch it until it ran properly once ([`watch`]). When it never does, or the user
//! asks, it goes back to the version before ([`previous`]). Where a phone may answer administrator prompts, a
//! task has it start the app for that ([`prompts`]). It has no window, no Qt and no settings of its own.

pub mod download;
pub mod download_tries;
pub mod feed;
pub mod http;
#[cfg(windows)]
pub mod installed;
pub mod offer;
#[cfg(windows)]
pub mod older;
#[cfg(windows)]
pub mod open;
pub mod own_place;
pub mod previous;
pub mod prompts;
pub mod result;
#[cfg(windows)]
pub mod service;
pub mod shared;
pub mod swap;
pub mod tasks;
#[cfg(feature = "test-feed")]
pub mod test_feed;
pub mod version;
pub mod watch;
#[cfg(windows)]
pub mod win;

#[cfg(test)]
mod tests;
