// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A section's problem, on its header (#293): "need" is something switched
// on that can't work yet (warning outline and icon, so it isn't told by
// color alone); "limited" works with a limit (neutral outline). Healthy and
// switched off both show nothing.
Rectangle {
    id: chip
    property string kind: "need"
    property string text
    readonly property color ink: kind === "need" ? Theme.warning : Theme.surfaceContentVariant

    implicitWidth: row.implicitWidth + 18
    implicitHeight: Math.max(22, label.implicitHeight + 4)
    radius: Theme.graphite ? Theme.radiusSm : Theme.pill(height)
    color: "transparent"
    border.width: 1
    border.color: kind === "need" ? Theme.warning : Theme.outlineVariant

    Accessible.role: Accessible.StaticText
    Accessible.name: text

    Row {
        id: row
        anchors.centerIn: parent
        spacing: 5
        // Settings' own stroke set, until its reworked icons land.
        StrokeIcon {
            visible: chip.kind === "need"
            anchors.verticalCenter: parent.verticalCenter
            width: 14
            height: 14
            path: StrokeIcons.settingsWarning
            color: chip.ink
        }
        Txt {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            text: chip.text
            role: "label"
            size: label.overline ? Theme.labelStyle.size : 12
            weight: 600
            color: chip.ink
            elide: Text.ElideNone
        }
    }
}
