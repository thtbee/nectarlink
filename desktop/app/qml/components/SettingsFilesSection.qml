// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Files: both ways, folder sync and sending.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand receivedFolderPicker
    required property OnDemand recordingsFolderPicker
    required property OnDemand folderSyncSheet
}
