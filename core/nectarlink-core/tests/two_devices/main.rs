// SPDX-License-Identifier: MPL-2.0
//! End-to-end tests: two real nodes talking over localhost.

use std::{
    future::Future,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use nectarlink_core::{
    AdbLook, AdbPhone, Battery, DeviceId, DeviceInfo, DeviceKind, Direction, Error, FeatureState, FileSource,
    LinkState, MediaAction, MediaError, MediaPlayer, Node, NodeConfig, NodeEvent, Notification,
    NotificationAction, NotificationError, OutgoingFile, PairingEvent, PairingFailure, PairingUri,
    PlainKeyProtector, Platform, PowerAction, PowerLevel, Transfer, TransferFailure, TransferState,
    features::{Effort, Upgrade, UpgradeAction},
};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

const WAIT: Duration = Duration::from_secs(20);

// The opt-in chaos and soak runs (built only with the `perf-tests` feature).
#[cfg(feature = "perf-tests")]
mod chaos;

mod audio;
mod bluetooth_only;
mod chat;
mod clipboard;
mod communications;
mod controls;
mod doorbell;
mod files;
mod harness;
mod history;
mod input;
mod iphone_bridge;
mod links;
mod localsend;
mod media;
mod mirror;
mod mirror_iphone;
mod mirror_pairs;
mod notifications;
#[cfg(unix)]
mod open_files;
mod pairing;
mod pc_mirror;
mod pc_to_pc;
mod phone_screen;
mod photos;
mod proximity;
mod queue;
mod reconnect;
mod released;
mod resume;
mod send_helper;
mod sleep;
mod status;
mod storage;
mod unlock;
mod unlock_iphone;
mod usb;
mod visit;
mod wifi;

use harness::*;
