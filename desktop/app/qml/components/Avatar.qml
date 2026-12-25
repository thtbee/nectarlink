// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A round device or app badge: an icon, or the first letter of a name.
Rectangle {
    id: avatar
    property string name
    property string iconPath
    // A stroke icon from StrokeIcons instead: Settings keeps its own set
    // until the reworked one lands.
    property string strokeIconPath
    // A picture (a file URL) over the initial, when it loads.
    property string photo
    property bool emphasized: false
    // A color of its own (a contact's), in Bloom; Graphite stays ink on paper.
    property real hue: -1
    readonly property bool tinted: hue >= 0 && !Theme.graphite

    implicitWidth: 36
    implicitHeight: 36
    radius: Theme.graphite ? Theme.radiusSm : width / 2
    color: Theme.graphite ? "transparent"
         : tinted ? Qt.hsla(hue, 0.42, Theme.dark ? 0.28 : 0.86, 1)
         : (emphasized ? Theme.primaryContainer : Theme.surfaceContainerHighest)
    border.width: Theme.graphite ? 1 : 0
    border.color: Theme.outlineVariant

    readonly property color ink: Theme.graphite ? Theme.surfaceContent
                               : tinted ? Qt.hsla(hue, 0.55, Theme.dark ? 0.85 : 0.25, 1)
                               : (emphasized ? Theme.primaryContainerContent : Theme.surfaceContentVariant)
    // Half the badge, on the size ramp (16, 18, 24, 32 for the usual badges).
    Icon {
        visible: avatar.iconPath.length > 0
        anchors.centerIn: parent
        size: avatar.width * 0.5
        name: avatar.iconPath
        color: avatar.ink
    }
    StrokeIcon {
        visible: avatar.strokeIconPath.length > 0 && avatar.iconPath.length === 0
        anchors.centerIn: parent
        width: avatar.width * 0.5; height: width
        path: avatar.strokeIconPath
        color: avatar.ink
    }
    Txt {
        visible: avatar.iconPath.length === 0 && avatar.strokeIconPath.length === 0
        anchors.centerIn: parent
        // The first whole character: an emoji is two of a string's units,
        // which Array.from() takes apart here.
        text: avatar.name.length > 0 ? [...avatar.name][0].toUpperCase() : ""
        role: "label"
        weight: 700
        color: avatar.ink
    }
    RoundedImage {
        anchors.fill: parent
        radius: avatar.radius
        visible: avatar.photo.length > 0 && status === Image.Ready
        source: avatar.photo
        sourceSize: Qt.size(Math.max(avatar.width, 1) * 2, Math.max(avatar.height, 1) * 2)
    }
}
