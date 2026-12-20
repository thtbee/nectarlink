// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Sound and media: media controls, phone sound and the microphone.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand micOutputSheet
    required property Timer ringPreview
    required property OnDemand ringSoundPicker
}
