// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Now playing's list of the other players, to switch to one or play and pause it.
Column {
    required property Item card
    required property Item activeSection
    required property Item contentCol
    required property ListModel otherModel
}
