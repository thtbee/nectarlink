// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The keyboard's focus round its parent, drawn over what's in it.
Rectangle {
    // What has the focus, when that isn't the parent itself.
    property Item target: parent
    anchors.fill: parent
    anchors.margins: -3
    radius: (parent && parent.radius !== undefined ? parent.radius : Theme.radiusXs) + 3
    color: "transparent"
    border.width: 2
    border.color: Theme.primary
    visible: Theme.focusVisible(target)
}
