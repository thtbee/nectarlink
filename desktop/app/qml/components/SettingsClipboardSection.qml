// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Clipboard: copy on one device, paste on another.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand clipboardExcludedAppsSheet
}
