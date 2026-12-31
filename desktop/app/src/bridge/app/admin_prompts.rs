// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Settings' switch for answering this PC's administrator prompts from a
//! phone (`crate::platform::secure_desktop_service`, Windows).

use super::*;

/// Phones enrolled for admin prompts here that aren't paired any more.
#[cfg(windows)]
fn secure_desktop_orphan_ids() -> Vec<nectarlink_core::DeviceId> {
    let paired: Vec<nectarlink_core::DeviceId> = core_host::node()
        .and_then(|node| node.paired_devices().ok())
        .map(|devices| devices.into_iter().map(|d| d.id).collect())
        .unwrap_or_default();
    crate::platform::secure_desktop_service::allowed_devices()
        .into_iter()
        .filter(|id| !paired.contains(id))
        .collect()
}

/// What Settings shows for a turn of the admin-prompt switch.
#[cfg(windows)]
fn secure_desktop_outcome(
    outcome: Result<(), crate::platform::secure_desktop_service::ToggleError>,
) -> &'static str {
    use crate::platform::secure_desktop_service::ToggleError;
    match outcome {
        Ok(()) => {
            core_host::refresh_capabilities();
            "ok"
        }
        Err(ToggleError::NotProtectedFolder) => "needs_protected_folder",
        Err(ToggleError::Declined) => "declined",
        Err(ToggleError::NeedsAdminAccount) => "needs_admin_account",
        Err(ToggleError::CodeMismatch) => "code_mismatch",
        Err(ToggleError::PhoneUnavailable) => "phone_unavailable",
        Err(ToggleError::PhoneCant) => "phone_cant",
        Err(ToggleError::Interrupted) => "interrupted",
        Err(ToggleError::Failed(msg)) => {
            tracing::warn!(error = %msg, "secure-desktop toggle failed");
            "failed"
        }
    }
}

impl qobject::AppController {
    pub fn secure_desktop_enabled(&self, device: &QString) -> bool {
        #[cfg(windows)]
        {
            !crate::updater::only_me()
                && super::parse_device(device)
                    .is_some_and(|id| crate::platform::secure_desktop_service::is_device_allowed(&id))
        }
        #[cfg(not(windows))]
        {
            let _ = device;
            false
        }
    }

    pub fn secure_desktop_needs_protected_folder(&self) -> bool {
        #[cfg(windows)]
        {
            !crate::platform::secure_desktop_service::installed_in_protected_folder()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub fn set_secure_desktop_enabled(self: Pin<&mut Self>, device: &QString, on: bool) {
        #[cfg(windows)]
        if let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) {
            let qt = self.qt_thread();
            let device = device.clone();
            let rt = core_host::host().runtime.handle().clone();
            std::thread::spawn(move || {
                use crate::platform::secure_desktop_service;
                let outcome = if on {
                    secure_desktop_service::enroll_device(id, node, rt)
                } else {
                    secure_desktop_service::disable_devices(&[id])
                };
                let result = secure_desktop_outcome(outcome);
                let _ = qt.queue(move |mut object| {
                    let revision = object.toggles_revision.wrapping_add(1);
                    object.as_mut().set_toggles_revision(revision);
                    object.secure_desktop_result(device, QString::from(result));
                });
            });
            return;
        }
        let _ = on;
        self.secure_desktop_result(device.clone(), QString::from("failed"));
    }

    pub fn secure_desktop_orphans(&self) -> i32 {
        #[cfg(windows)]
        {
            i32::try_from(secure_desktop_orphan_ids().len()).unwrap_or(i32::MAX)
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    pub fn remove_secure_desktop_orphans(self: Pin<&mut Self>) {
        #[cfg(windows)]
        {
            let qt = self.qt_thread();
            std::thread::spawn(move || {
                let orphans = secure_desktop_orphan_ids();
                let result = secure_desktop_outcome(
                    crate::platform::secure_desktop_service::disable_devices(&orphans),
                );
                let _ = qt.queue(move |mut object| {
                    let revision = object.toggles_revision.wrapping_add(1);
                    object.as_mut().set_toggles_revision(revision);
                    object.secure_desktop_result(QString::from("orphans"), QString::from(result));
                });
            });
        }
        #[cfg(not(windows))]
        let _ = self;
    }
}
