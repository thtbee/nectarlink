// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

// ---- Phone as webcam (docs/protocol/webcam.md) ----

/// Phone as microphone (`docs/protocol/mic.md`).
/// Elevated over USB (`docs/protocol/elevated-usb.md`): a phone without
/// wireless debugging asks the PC it's plugged into to start its Elevated
/// helper over USB debugging.
pub mod elevated {
    /// Offered by PCs that can start a USB-connected phone's helper.
    pub const USB: &str = "elevated.usb";
    /// The only package the PC runs anything for.
    pub const PACKAGE: &str = "app.nectarlink";
    /// The helper the PC starts, with `app_process`.
    pub const HELPER_CLASS: &str = "app.nectarlink.android.elevated.InputServer";
    /// Grants a request may carry, at most.
    pub const MAX_GRANTS: usize = 8;
}

/// Body of `elevated.usb.start`: start the helper from `apk` with `token`,
/// after running `grants` (each one of the phone's own, see [`is_valid_grant`]).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElevatedUsbStart {
    pub apk: String,
    pub token: String,
    #[serde(default)]
    pub grants: Vec<String>,
}

/// Never prints the token.
impl std::fmt::Debug for ElevatedUsbStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ElevatedUsbStart").field("apk", &self.apk).field("grants", &self.grants).finish()
    }
}

impl ElevatedUsbStart {
    pub fn is_valid(&self) -> bool {
        is_valid_app_apk(&self.apk)
            && (32..=64).contains(&self.token.len())
            && self.token.bytes().all(|b| b.is_ascii_hexdigit())
            && self.grants.len() <= elevated::MAX_GRANTS
            && self.grants.iter().all(|g| is_valid_grant(g))
    }
}

/// Body of `elevated.usb.ready`: the helper listens on this loopback port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElevatedUsbReady {
    pub port: u16,
}

/// Body of `adb.prove`: a phone asks a PC to hand `nonce` back through the phone's own
/// shell, which only a PC with debugging access to it can use
/// (`docs/protocol/elevated-usb.md` §4).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdbProve {
    /// 32 lowercase hexadecimal characters, new each time.
    pub nonce: String,
    /// The port the phone's own Wireless debugging listens on, when the phone looked it up:
    /// this PC's adb may not have found it by itself. Older PCs ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

/// Never prints the nonce.
impl std::fmt::Debug for AdbProve {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdbProve").finish_non_exhaustive()
    }
}

impl AdbProve {
    /// The nonce goes into a command in the phone's shell: hex digits and nothing else.
    pub fn is_valid(&self) -> bool {
        self.nonce.len() == 32 && self.nonce.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

/// Characters a path or command the PC passes to the phone's shell may use:
/// nothing the shell would read as more than a word.
fn is_shell_word(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._/=~+-:".contains(&b))
}

/// The app's own installed APK: `/data/app/<package>-<random>/base.apk`, or
/// since Android 11 `/data/app/~~<random>/<package>-<random>/base.apk`. Android
/// names the folder after the package, and package names never contain `-`, so
/// the folder's name up to its first `-` is the package. That has to be
/// NectarLink's own ([`is_own_package`]): another app whose name merely contains
/// it (`com.x.app.nectarlink.y`) would otherwise get its code run as the shell.
/// The path becomes `CLASSPATH`, which `:` splits into several entries, so it
/// may not hold one (Android's folder names never do).
pub fn is_valid_app_apk(apk: &str) -> bool {
    if apk.len() > 512 || apk.contains("..") || apk.contains(':') || !is_shell_word(apk) {
        return false;
    }
    let Some(dirs) = apk.strip_prefix("/data/app/").and_then(|p| p.strip_suffix("/base.apk")) else {
        return false;
    };
    let package_dir = match dirs.split('/').collect::<Vec<_>>().as_slice() {
        [dir] => *dir,
        [random, dir] if random.starts_with("~~") && random.len() > 2 => *dir,
        _ => return false,
    };
    package_dir.split_once('-').is_some_and(|(package, random)| is_own_package(package) && !random.is_empty())
}

/// NectarLink's package. Debug builds of the PC app also accept its local
/// test build (`app.nectarlink.dev`, the `applicationIdSuffix` of a
/// side-by-side build); release builds accept no other package.
pub fn is_own_package(p: &str) -> bool {
    p == elevated::PACKAGE || (cfg!(debug_assertions) && p.strip_prefix(elevated::PACKAGE) == Some(".dev"))
}

/// A grant the phone may ask for itself, and nothing else: a permission or
/// app op for NectarLink's own package, or its own notification listener.
pub fn is_valid_grant(grant: &str) -> bool {
    let words: Vec<&str> = grant.split(' ').collect();
    if !words.iter().all(|w| is_shell_word(w)) {
        return false;
    }
    match words.as_slice() {
        ["pm", "grant", p, perm] => is_own_package(p) && perm.starts_with("android.permission."),
        ["appops", "set", p, op, "allow"] => {
            is_own_package(p) && op.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
        }
        ["cmd", "notification", "allow_dnd", p] => is_own_package(p),
        ["cmd", "notification", "allow_listener", component] => {
            component.split_once('/').is_some_and(|(p, rest)| is_own_package(p) && !rest.is_empty())
        }
        _ => false,
    }
}
