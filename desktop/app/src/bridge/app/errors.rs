// SPDX-License-Identifier: GPL-3.0-or-later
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
            "Selected %1, but only %2 of copied files can wait in the send queue (%3 already waiting). Wait for queued items to finish or clear them, then try again.",
            size(q.requested),
            size(q.limit),
            size(q.used)
        ),
        QueueFullKind::BytesLimit => tr!(
            "Errors",
            "Selected %1, which exceeds the %2 limit for copied files in the send queue. Send them in smaller groups.",
            size(q.requested),
            size(q.limit)
        ),
        QueueFullKind::TooManyItems => tr!(
            "Errors",
            "The send queue already has %1 items waiting (limit %2). Wait for them to finish or clear them before sending more.",
            q.used,
            q.limit
        ),
        QueueFullKind::ClipboardImageTooLarge => tr!(
            "Errors",
            "This clipboard image is %1, which exceeds the %2 offline queue limit.",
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
/// so, rather than that its app is too old.
pub(crate) fn describe_for(device: DeviceId, error: &Error) -> String {
    if matches!(error, Error::Unsupported) && on_bluetooth(device) {
        needs_network()
    } else {
        describe(error)
    }
}
