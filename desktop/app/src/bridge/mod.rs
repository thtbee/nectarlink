// SPDX-License-Identifier: GPL-3.0-or-later
//! The Qt objects QML talks to. Each one is a thin view over the shared
//! [`crate::state::Hub`]: it subscribes to the parts it shows and refreshes
//! on the Qt thread, coalesced so a burst of core events costs one refresh
//! (lesson 1 of the Qt + Rust spike:
//! `git show 34985f5bc:spikes/s1-qt-rust/README.md`).

// cxx-qt generates FFI code with `unsafe`; these modules are the boundary.
#[allow(unsafe_code)]
pub mod agents;
#[allow(unsafe_code)]
pub mod app;
#[allow(unsafe_code)]
pub mod appearance;
#[cfg(test)]
pub(crate) mod bench;
#[allow(unsafe_code)]
pub mod calls;
#[allow(unsafe_code)]
pub mod chat;
#[allow(unsafe_code)]
pub mod clipboard_history;
#[allow(unsafe_code)]
pub mod clipboard_overlays;
#[allow(unsafe_code)]
pub mod deck;
#[allow(unsafe_code)]
pub mod devices;
#[allow(unsafe_code)]
pub mod diagnostics;
#[allow(unsafe_code)]
pub mod history;
#[allow(unsafe_code)]
pub mod home_discovery;
#[allow(unsafe_code)]
pub mod keymap;
#[allow(unsafe_code)]
pub mod media;
#[allow(unsafe_code)]
pub mod messages;
#[allow(unsafe_code)]
pub mod mirror;
#[allow(unsafe_code)]
pub mod mirror_drag;
#[allow(unsafe_code)]
pub mod native;
#[allow(unsafe_code)]
pub mod notifications;
#[allow(unsafe_code)]
pub mod pairing;
#[allow(unsafe_code)]
pub mod palette_results;
#[allow(unsafe_code)]
pub mod phone_files;
#[allow(unsafe_code)]
pub mod phone_install;
#[allow(unsafe_code)]
pub mod phone_mic;
#[allow(unsafe_code)]
pub mod phone_picker;
#[allow(unsafe_code)]
pub mod phone_picture;
#[allow(unsafe_code)]
pub mod photo_backup;
#[allow(unsafe_code)]
pub mod photos;
#[cfg(test)]
mod pins;
#[allow(unsafe_code)]
pub mod prefs;
#[allow(unsafe_code)]
pub mod prompts;
#[allow(unsafe_code)]
pub mod report;
pub(crate) use nectarlink_desktop_logic::rows;
#[allow(unsafe_code)]
pub mod setup;
#[allow(unsafe_code)]
pub mod shelf_items;
#[allow(unsafe_code)]
pub mod texts_backup;
#[allow(unsafe_code)]
pub mod timeline;
#[allow(unsafe_code)]
pub mod transfers;
#[allow(unsafe_code)]
pub mod updater;
#[allow(unsafe_code)]
pub mod web_share;
#[allow(unsafe_code)]
pub mod webcam;

pub(crate) use rows::{Edit, diff};

use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use nectarlink_core::DeviceId;

use crate::state::Changes;

/// Subscribes `qt`'s object to `interest`: `refresh` runs on the Qt thread
/// after changes, at most one call queued at a time. The subscription ends
/// when the object is destroyed.
pub(crate) fn subscribe<T>(qt: CxxQtThread<T>, interest: Changes, refresh: fn(Pin<&mut T>))
where
    T: Threading + 'static,
{
    let scheduled = Arc::new(AtomicBool::new(false));
    crate::core_host::host().hub.subscribe(interest, move || {
        if scheduled.swap(true, Ordering::AcqRel) {
            return true; // a refresh is already queued and will see this change
        }
        let scheduled = scheduled.clone();
        qt.queue(move |object| {
            // Clear first so changes during the refresh schedule another.
            scheduled.store(false, Ordering::Release);
            refresh(object);
        })
        .is_ok()
    });
}

/// Parses a device ID coming from QML.
pub(crate) fn parse_device(id: &QString) -> Option<DeviceId> {
    String::from(id).parse().ok()
}

#[cfg(test)]
mod tests {
    /// `snake_case` as cxx-qt names it for C++.
    fn camel(snake: &str) -> String {
        let mut out = String::new();
        let mut up = false;
        for c in snake.chars() {
            if c == '_' {
                up = true;
            } else if up {
                out.extend(c.to_uppercase());
                up = false;
            } else {
                out.push(c);
            }
        }
        out
    }

    fn cxx_name(attributes: &[String]) -> Option<String> {
        let attribute = attributes.iter().find(|a| a.contains("cxx_name"))?;
        Some(attribute.split('"').nth(1)?.to_owned())
    }

    /// A QML call named like a property's setter (`setFoo` for `foo`) runs the setter, which
    /// only changes the property: an invokable with that name never runs. Every bridge file
    /// is checked.
    #[test]
    fn no_invokable_is_named_like_a_property_setter() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bridge");
        let mut checked = 0;
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let mut setters = Vec::new();
            let mut invokables = Vec::new();
            let mut attributes: Vec<String> = Vec::new();
            for line in source.lines().map(str::trim) {
                if let Some(rest) = line.strip_prefix("#[qproperty(") {
                    // `READ` alone (with `NOTIFY`) leaves out the setter.
                    let writable = !line.contains("READ") || line.contains("WRITE");
                    let mut parts = rest.split(',').map(str::trim);
                    let name = parts.nth(1).unwrap_or_default().trim_end_matches(")]");
                    let name = cxx_name(&[line.to_owned()]).unwrap_or_else(|| camel(name));
                    let mut chars = name.chars();
                    let first = chars.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                    if writable {
                        setters.push(format!("set{first}{}", chars.as_str()));
                    }
                } else if line.starts_with("#[") {
                    attributes.push(line.to_owned());
                } else if let Some(rest) = line.strip_prefix("fn ") {
                    if attributes.iter().any(|a| a == "#[qinvokable]") {
                        let rust = rest.split('(').next().unwrap_or_default();
                        invokables.push(cxx_name(&attributes).unwrap_or_else(|| camel(rust)));
                    }
                    attributes.clear();
                } else if !line.starts_with("//") {
                    attributes.clear();
                }
            }
            checked += invokables.len();
            for name in &invokables {
                assert!(
                    !setters.contains(name),
                    "{}: the invokable `{name}` is also the setter of a property; name it otherwise",
                    path.display()
                );
            }
        }
        // The scan found the bridge's invokables at all.
        assert!(checked > 100, "{checked}");
    }

    /// Outside a `#[auto_cxx_name]` block, cxx-qt gives QML the Rust name as it is: a
    /// `snake_case` property, invokable or signal needs its `cxx_name`, or QML reads
    /// `undefined` where it expects `camelCase` (the Keep phone screen off switch, #664).
    #[test]
    fn snake_case_names_reach_qml_as_camel_case() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bridge");
        let mut checked = 0;
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let (mut auto_next, mut auto) = (false, false);
            let mut attributes: Vec<String> = Vec::new();
            for line in source.lines().map(str::trim) {
                if line == "#[auto_cxx_name]" {
                    auto_next = true;
                } else if line.starts_with("unsafe extern \"RustQt\"") {
                    auto = std::mem::take(&mut auto_next);
                } else if let Some(rest) = line.strip_prefix("#[qproperty(") {
                    let name = rest.split(',').map(str::trim).nth(1).unwrap_or_default();
                    let name = name.trim_end_matches(")]");
                    checked += 1;
                    assert!(
                        auto || !name.contains('_') || line.contains("cxx_name"),
                        "{}: the property `{name}` reaches QML as `{name}`; give it cxx_name = \"{}\"",
                        path.display(),
                        camel(name)
                    );
                } else if line.starts_with("#[") {
                    attributes.push(line.to_owned());
                } else if let Some(rest) = line.strip_prefix("fn ") {
                    if attributes.iter().any(|a| a == "#[qinvokable]" || a == "#[qsignal]") {
                        let rust = rest.split('(').next().unwrap_or_default();
                        checked += 1;
                        assert!(
                            auto || !rust.contains('_') || cxx_name(&attributes).is_some(),
                            "{}: `{rust}` reaches QML as `{rust}`; give it cxx_name = \"{}\"",
                            path.display(),
                            camel(rust)
                        );
                    }
                    attributes.clear();
                } else if !line.starts_with("//") {
                    attributes.clear();
                }
            }
        }
        assert!(checked > 100, "{checked}");
    }
}
