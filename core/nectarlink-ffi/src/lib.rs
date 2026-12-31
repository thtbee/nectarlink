// SPDX-License-Identifier: MPL-2.0
//! UniFFI bindings for `nectarlink-core`, used by the Android app.
//!
//! The boundary uses plain records and enums (see
//! docs/architecture/core-api.md). The node runs on its own Tokio runtime;
//! every async method executes there, so the foreign side can await it from
//! any executor (Kotlin coroutines). Events are delivered to a foreign
//! listener on a core thread; the listener should hand them off quickly.

use std::{path::PathBuf, sync::Arc, time::Duration};

use nectarlink_core as core;
use nectarlink_core::{
    ConnectionPath, DeviceId, LinkState, Node, NodeConfig, NodeEvent, PairingEvent,
    features::{CapabilityMatrix, FeatureState},
};
use tokio::{runtime::Runtime, sync::broadcast::error::RecvError};

uniffi::setup_scaffolding!();

mod convert;
mod foreign;
mod free;
mod input;
mod mirror_stream;
mod node;
mod offload;
mod records;
mod report;
mod secure_desktop;
mod sinks;
mod tuning;

use convert::*;
pub use foreign::*;
pub use free::*;
pub use input::*;
pub use mirror_stream::*;
pub use node::*;
pub use records::*;
pub use report::*;
pub use secure_desktop::*;
pub use sinks::*;

/// This phone's screen (or its sound) going to one PC.
#[derive(Debug, uniffi::Object)]
pub struct MirrorStream(core::MirrorStream);

struct PlatformAdapter(Arc<dyn Platform>, Arc<dyn EventListener>);

struct KeyProtectorAdapter(Arc<dyn KeyProtector>);

#[cfg(test)]
mod conversion_tests;

#[cfg(test)]
mod tests;
