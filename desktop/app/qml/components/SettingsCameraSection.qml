// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Camera: webcam, photos and scans.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand webcamVideoPicker
    required property Flickable contentFlickable
}
