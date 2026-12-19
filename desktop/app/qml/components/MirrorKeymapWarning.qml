// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// Shown once, the first time key mapping turns on: games may not all take it.
Rectangle {
    id: keymapWarning
    required property Window win
    required property Item video
}
