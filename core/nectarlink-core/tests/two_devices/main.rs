// SPDX-License-Identifier: MPL-2.0
//! End-to-end tests: two real nodes talking over localhost.

use std::{
    future::Future,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use nectarlink_core::{
    Battery, DeviceId, DeviceInfo, DeviceKind, Direction, Error, FeatureState, FileSource, LinkState,
    MediaAction, MediaError, MediaPlayer, Node, NodeConfig, NodeEvent, Notification, NotificationAction,
    NotificationError, OutgoingFile, PairingEvent, PairingFailure, PairingUri, PlainKeyProtector, Platform,
    PowerAction, PowerLevel, Transfer, TransferFailure, TransferState,
    features::{Effort, Upgrade, UpgradeAction},
};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

const WAIT: Duration = Duration::from_secs(20);

// The opt-in chaos and soak runs (all `#[ignore]`, and built only with the
// `perf-tests` feature). This file is a crate root, so `mod` looks in tests/
// itself; the path points into tests/two_devices/. Drop the `#[path]` once
// this file becomes tests/two_devices/main.rs, where chaos.rs sits beside it.
#[cfg(feature = "perf-tests")]
#[path = "two_devices/chaos.rs"]
mod chaos;

mod audio;
mod clipboard;
mod communications;
mod controls;
mod files;
mod harness;
mod history;
mod input;
mod links;
mod localsend;
mod media;
mod mirror;
mod notifications;
mod pairing;
mod pc_mirror;
mod photos;
mod proximity;
mod queue;
mod reconnect;
mod resume;
mod status;
mod storage;
mod unlock;
mod usb;

use harness::*;
