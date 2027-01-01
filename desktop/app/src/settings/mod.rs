// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The desktop app's own preferences (look and behavior), stored as JSON next
//! to the core's data. Device settings live in the core.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

mod clipboard;
mod model;
mod moved;
mod persistence;
mod rescue;
mod runtime;
mod store;
pub mod transfer;
mod tray;
mod types;

pub use clipboard::*;
pub use model::*;
pub use moved::*;
pub(crate) use persistence::*;
pub use rescue::*;
pub use runtime::*;
pub use store::*;
pub use tray::*;
pub use types::*;

#[cfg(test)]
mod tests;
