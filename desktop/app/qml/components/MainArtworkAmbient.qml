// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import QtQuick.Effects
import app.nectarlink

// The main window's Glass backdrop: a blurred colour mesh under a veil, so
// cards and text stay crisp over it.
Item {
    id: artworkAmbient
    required property Window window
}
