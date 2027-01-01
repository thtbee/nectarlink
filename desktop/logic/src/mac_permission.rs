// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where a Mac's user allows an app to move the mouse and type. macOS 27
//! renamed that list, and 27.3 split it in two: the one still called
//! Accessibility is only for screen readers and the like now.

/// The list in System Settings › Privacy & Security.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputPane {
    /// "Accessibility", up to macOS 26: a switch.
    Accessibility,
    /// "Device Control and Data Access", from 27.0 to 27.2: the same switch.
    DeviceControl,
    /// "System & App Protection Override", from 27.3: the app is added with +,
    /// and only its "Override System Protections" lets it move the mouse and type everywhere.
    ProtectionOverride,
}

impl InputPane {
    /// On macOS `major`.`minor`.
    pub fn of(major: i64, minor: i64) -> Self {
        match (major, minor) {
            (..=26, _) => Self::Accessibility,
            (27, ..=2) => Self::DeviceControl,
            _ => Self::ProtectionOverride,
        }
    }

    /// On the version `version` names ("27.3.1"); one that can't be read is a new one.
    pub fn of_version(version: &str) -> Self {
        let mut parts = version.split('.').map(|part| part.trim().parse().ok());
        let major = parts.next().flatten().unwrap_or(i64::MAX);
        Self::of(major, parts.next().flatten().unwrap_or(0))
    }

    /// As the window knows it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Accessibility => "accessibility",
            Self::DeviceControl => "device_control",
            Self::ProtectionOverride => "protection_override",
        }
    }

    /// What opens it. No link to the list 27.3 added is known, and the old one
    /// is for the list an app like this can't be in any more: there it opens
    /// Privacy & Security, which has it.
    pub fn url(self) -> &'static str {
        match self {
            Self::Accessibility | Self::DeviceControl => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
            Self::ProtectionOverride => "x-apple.systempreferences:com.apple.preference.security?Privacy",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_macos_has_its_own_list() {
        for (version, pane) in [
            ("14.4.1", InputPane::Accessibility),
            ("26.6", InputPane::Accessibility),
            ("27.0", InputPane::DeviceControl),
            ("27.2.1", InputPane::DeviceControl),
            ("27.3", InputPane::ProtectionOverride),
            ("27.10", InputPane::ProtectionOverride),
            ("28.0", InputPane::ProtectionOverride),
            ("", InputPane::ProtectionOverride),
        ] {
            assert_eq!(InputPane::of_version(version), pane, "{version}");
        }
        assert!(!InputPane::ProtectionOverride.url().contains("Accessibility"));
    }
}
