// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Calls: answer and place calls on this PC.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand callMicSheet
    required property OnDemand callAudioTestSheet
}
