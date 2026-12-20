// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Devices: the paired devices, this PC's name and hotspots.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand unpairSheet
    required property OnDemand hotspotSheet
}
