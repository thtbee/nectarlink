// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Local authenticated HTTP/JSON automation API (`127.0.0.1:<port>`, default
//! `53320`, off by default): lets local tools (such as a PowerToys Command
//! Palette or Raycast extension, AutoHotkey, or CLI scripts)
//! list paired phones, send files/links/clipboard text, trigger Continuity
//! Camera, ring a phone, or read recent timeline and clipboard items.
//!
//! API level 2 adds what a panel for a phone needs (first written for
//! @vladikchi's Noctalia plugin, D511): a phone's switches and sessions, typing
//! on it, and its Messages, Calls, Photos, Apps and the Deck a page at a time,
//! with the actions on them (`local_api/`). Level 3 adds what a desktop widget
//! shows, in one answer that can wait for a change (`widget.rs`).
//!
//! Security model:
//! - Strictly bound to loopback (`127.0.0.1`).
//! - Every request must carry `Authorization: Bearer <token>` matching the
//!   256-bit random hex secret in `<data_dir>/api-token.json` (verified in
//!   constant time). Only `GET /v1/hello` answers without it, to show that this
//!   is NectarLink (`nectarlink_actions::hello`).
//! - Any request carrying an `Origin` header is rejected with `403 Forbidden`
//!   so web pages opened in a browser cannot invoke the loopback API.
//! - What a tool does passes the gateway AI agents pass (`leave.rs`): the same
//!   questions in NectarLink's window, chosen folders and activity log.
//! - A phone's notifications, messages, call history and photos answer only
//!   while their own switch is on (`localApiPrivate`), and apps hidden on this
//!   PC stay out.

mod controls;
mod island;
mod leave;
mod pages;
mod privacy;
mod widget;

use std::{
    collections::HashMap,
    fs,
    io::Write,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use data_encoding::HEXLOWER;
use nectarlink_core::{DeviceId, FeatureState, LinkState, TaskNotify};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, oneshot},
};

use crate::settings::{DEFAULT_LOCAL_API_PORT, Settings};

/// Default loopback TCP port (`127.0.0.1:53320`).
pub const DEFAULT_PORT: u16 = DEFAULT_LOCAL_API_PORT;

/// What this API offers, in `GET /v1/devices` (`api`): 2 added sessions,
/// switches, typing and pages, 3 what a widget shows, 4 clearing notifications from one and a
/// program's status in Nectar Island (docs/api.md). Routes and fields only ever get added within `/v1`.
pub const API_LEVEL: u32 = 4;

/// File name inside `<data_dir>` storing the active port and 256-bit bearer token.
pub const TOKEN_FILE_NAME: &str = "api-token.json";

const MAX_REQUEST_BYTES: usize = 256 * 1024;
/// Maximum concurrent accepted connections handled at once.
const MAX_CONCURRENT_CONNECTIONS: usize = 64;
/// How long a client gets to send its request, and to take the answer.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a route gets to answer: a page waits up to 20 seconds for a phone.
const ROUTE_TIMEOUT: Duration = Duration::from_secs(25);

/// An answer: status code, reason phrase and JSON body.
type Reply = (u16, &'static str, Value);

mod http;
mod routes;
mod server;
mod token;

pub(crate) use http::*;
pub use leave::is_on;
use routes::*;
pub use server::*;
pub use token::*;

#[cfg(not(test))]
fn with_state<T>(f: impl FnOnce(&crate::state::AppState) -> T) -> Option<T> {
    Some(crate::core_host::host().hub.read(f))
}

#[cfg(test)]
fn with_state<T>(_f: impl FnOnce(&crate::state::AppState) -> T) -> Option<T> {
    None
}

#[cfg(not(test))]
fn try_node() -> Option<nectarlink_core::Node> {
    crate::core_host::node()
}

#[cfg(test)]
fn try_node() -> Option<nectarlink_core::Node> {
    None
}

#[cfg(test)]
static TEST_CLIPBOARD: Mutex<String> = Mutex::new(String::new());

pub(crate) fn read_pc_clipboard() -> String {
    #[cfg(test)]
    {
        return TEST_CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()).clone();
    }
    #[cfg(not(test))]
    {
        match crate::platform::clipboard::read() {
            crate::platform::clipboard::Clip::Text { text, .. } => text,
            _ => String::new(),
        }
    }
}

pub(crate) fn write_pc_clipboard(text: &str) -> Result<(), String> {
    #[cfg(test)]
    {
        *TEST_CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()) = text.to_owned();
        Ok(())
    }
    #[cfg(not(test))]
    {
        crate::platform::clipboard::write(text)
    }
}

/// A name of a paired device.
#[derive(Debug, Clone, Copy)]
struct Named<'a> {
    device: DeviceId,
    name: &'a str,
    /// The user gave it on this PC; else it's what the device calls itself.
    given: bool,
}

/// The paired device `query` names: its full ID, the start of one, its name,
/// or part of its name. `None` when it names no paired device, or more than
/// one: a request never goes to a phone it didn't name. A whole name wins over
/// a part of another's only when the user gave it: a device can call itself
/// anything.
fn match_device<'a>(query: &str, devices: impl IntoIterator<Item = Named<'a>>) -> Option<DeviceId> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let devices = devices.into_iter().collect::<Vec<_>>();
    if let Ok(id) = query.parse::<DeviceId>() {
        return devices.iter().find(|d| d.device == id).map(|d| d.device);
    }
    let lower = query.to_lowercase();
    // A device can be here by two names: both say the same one.
    let only = |fits: &dyn Fn(&Named<'_>) -> bool| {
        let mut found = devices.iter().filter(|d| fits(d)).map(|d| d.device);
        let first = found.next()?;
        found.all(|id| id == first).then_some(first)
    };
    only(&|d| d.given && d.name.to_lowercase() == lower).or_else(|| {
        only(&|d| d.device.to_string().starts_with(&lower) || d.name.to_lowercase().contains(&lower))
    })
}

/// The paired devices by their own names, and by the ones the user gave them.
fn device_names(s: &crate::state::AppState) -> Vec<(DeviceId, String, bool)> {
    s.devices
        .iter()
        .flat_map(|d| {
            let nickname = crate::settings::nickname_for(&d.id.to_string()).map(|name| (d.id, name, true));
            std::iter::once((d.id, d.info.name.clone(), false)).chain(nickname)
        })
        .collect()
}

/// The paired device `query` names (see [`match_device`]).
fn find_device(s: &crate::state::AppState, query: &str) -> Option<DeviceId> {
    let names = device_names(s);
    match_device(
        query,
        names.iter().map(|(device, name, given)| Named { device: *device, name, given: *given }),
    )
}

/// A named device that isn't paired (or names more than one).
#[derive(Debug, PartialEq, Eq)]
struct NoSuchDevice;

/// The phone a request goes to: the one it names, or without a name, the
/// first online phone, else the first paired one (`None` with none paired).
fn target_device(requested: Option<&str>) -> Result<Option<DeviceId>, NoSuchDevice> {
    match requested.map(str::trim).filter(|s| !s.is_empty()) {
        Some(query) => with_state(|s| find_device(s, query)).flatten().map(Some).ok_or(NoSuchDevice),
        None => Ok(with_state(|s| {
            s.devices
                .iter()
                .find(|d| matches!(d.link, LinkState::Online { .. }))
                .or_else(|| s.devices.first())
                .map(|d| d.id)
        })
        .flatten()),
    }
}

fn no_device() -> Reply {
    (409, "Conflict", json!({ "ok": false, "error": "no_device" }))
}

/// The app has only just started, or can't run.
fn unavailable() -> Reply {
    (409, "Conflict", json!({ "ok": false, "error": "unavailable" }))
}

/// A device ID as `GET /v1/devices` writes it. Core messages carry the 32
/// raw bytes instead; that form isn't accepted here.
fn device_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<DeviceId, D::Error> {
    String::deserialize(deserializer)?.trim().parse().map_err(serde::de::Error::custom)
}

/// Whether `device` is paired and connected.
fn online(s: &crate::state::AppState, device: DeviceId) -> bool {
    s.device(&device).is_some_and(|d| matches!(d.link, LinkState::Online { .. }))
}

/// How `feature` stands on `device`; `None` while it isn't online, or hasn't
/// said what it can do.
fn feature_state(s: &crate::state::AppState, device: DeviceId, feature: &str) -> Option<FeatureState> {
    if !online(s, device) {
        return None;
    }
    s.matrices.get(&device)?.state(feature)
}

/// Whether `feature` works on `device` (fully or with a limit); `None` as
/// for [`feature_state`].
fn feature_access(s: &crate::state::AppState, device: DeviceId, feature: &str) -> Option<bool> {
    feature_state(s, device, feature)
        .map(|state| matches!(state, FeatureState::Available | FeatureState::Partial { .. }))
}

#[cfg(test)]
mod tests;
