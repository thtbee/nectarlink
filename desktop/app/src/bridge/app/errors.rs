// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A failed command explained in a sentence the user understands.

use super::*;

/// Explains a failed command in a sentence the user understands.
pub(crate) fn describe(error: &Error) -> String {
    match error {
        Error::Offline => tr!("Errors", "The device isn't connected right now."),
        Error::NotPaired => tr!("Errors", "That device isn't paired anymore."),
        Error::Timeout => tr!("Errors", "The device didn't answer in time."),
        Error::Denied | Error::Declined => tr!("Errors", "The device declined."),
        Error::PhoneAway => tr!("Errors", "The phone is away from this PC. Bring it closer and try again."),
        Error::AsksFirst => {
            tr!("Errors", "The phone asks before it shares its screen. Mirror it first, then try again.")
        }
        Error::Unsupported => tr!("Errors", "The device's app doesn't support that yet."),
        Error::QueueFull(q) => describe_queue_full(q),
        Error::NoSpace => tr!("Errors", "There isn't enough free space on the device."),
        Error::Unencrypted => tr!(
            "Errors",
            "That device doesn't encrypt what you send. To send to it anyway, use the LocalSend card on Home."
        ),
        other => tr!("Errors", "Something went wrong: %1", other),
    }
}

pub(super) fn describe_queue_full(q: &nectarlink_core::QueueFullError) -> String {
    use nectarlink_core::QueueFullKind;
    let size = crate::phone_files::size_text;
    match q.kind {
        QueueFullKind::BytesLimit if q.used > 0 => tr!(
            "Errors",
            "You picked %1, but only %2 of copied files can wait to be sent, and %3 already does. Wait for those or cancel them, then try again.",
            size(q.requested),
            size(q.limit),
            size(q.used)
        ),
        QueueFullKind::BytesLimit => tr!(
            "Errors",
            "You picked %1. Copied files that wait can be %2 in all. Send them in smaller groups.",
            size(q.requested),
            size(q.limit)
        ),
        QueueFullKind::TooManyItems => tr!(
            "Errors",
            "%1 items already wait to be sent, and %2 is the most. Wait for them or cancel some before sending more.",
            q.used,
            q.limit
        ),
        QueueFullKind::ClipboardImageTooLarge => tr!(
            "Errors",
            "This picture is %1. Only pictures up to %2 can wait for an offline device.",
            size(q.requested),
            size(q.limit)
        ),
    }
}

/// Whether `device` is connected over Bluetooth only, which carries light
/// messages and refuses the rest (#1220).
pub(crate) fn on_bluetooth(device: DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.devices.iter().any(|d| {
            d.id == device
                && matches!(
                    d.link,
                    LinkState::Online { path: nectarlink_core::ConnectionPath::Bluetooth, .. }
                )
        })
    })
}

/// Why a device on Bluetooth refused something.
pub(crate) fn needs_network() -> String {
    tr!(
        "Errors",
        "That needs Wi-Fi or a cable. Bluetooth carries notifications, texts, calls, clipboard text and quick settings."
    )
}

/// [`describe`] for a command to `device`: one it refused over Bluetooth says
/// so, rather than that its app is too old, and one that sleeps says what
/// wakes it.
pub(crate) fn describe_for(device: DeviceId, error: &Error) -> String {
    match error {
        Error::Unsupported if on_bluetooth(device) => needs_network(),
        Error::Offline => match crate::sleepers::asleep(&device) {
            Some(name) => crate::sleepers::wake_it(&name),
            None => describe(error),
        },
        _ => describe(error),
    }
}
