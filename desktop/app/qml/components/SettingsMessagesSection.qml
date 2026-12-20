// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Messages: texts and chats, read and reply.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand textsBackupSaver
    required property OnDemand clearOneSheet
}
