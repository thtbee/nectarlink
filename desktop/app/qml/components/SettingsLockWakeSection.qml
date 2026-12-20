// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Lock, unlock and wake: from your phone, with your fingerprint.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property Component lockExtra
}
