// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Control: both ways, mouse, keyboard and Deck.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property Component controlExtra
}
