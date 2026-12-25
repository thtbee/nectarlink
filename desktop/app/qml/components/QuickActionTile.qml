// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A quick action at the Small size (#1084): its icon with its name under it,
// drawn like the phone's toggles on Phone controls. QuickActionStrip sets
// every tile in a row to the same width and height.
//
// The name takes up to two lines, then ends in "…": two words such as
// "Send clipboard" fit whole on two short lines where one line would cut
// them off, and the full name is always its accessible name.
FocusScope {
    id: tile
    property string iconPath
    property string label
    // Something it started is running (mirroring, ringing, the webcam).
    property bool active: false
    // It turns something on and off, so it reports `active` as checked.
    property bool checkable: false
    // Whether it can be pressed; the card decides (offline sends queue).
    property bool available: true
    // AppController.featureState(...): says what unlocks it while it can't be pressed.
    property var feature: ({})
    // Read out with the name while it can be pressed (a status, such as the webcam's).
    property string subtitle
    signal clicked

    readonly property bool hovered: hover.hovered
    readonly property bool pressed: tap.pressed
    readonly property bool locked: !available && feature !== null && feature !== undefined
                                   && feature.state === "locked"
    // The name and the glyph, for the tests.
    readonly property alias labelItem: nameText
    readonly property alias iconItem: glyph

    implicitWidth: 72
    implicitHeight: Math.max(52, content.implicitHeight + 16)
    // Out of the Tab order once it can't be used, but only after focus has
    // left it: Qt won't take the focused item out (and keeps it in for good).
    activeFocusOnTab: available || activeFocus

    Accessible.role: Accessible.Button
    Accessible.name: label
    Accessible.checkable: checkable
    Accessible.checked: checkable && active
    Accessible.description: available ? subtitle
        : (lockInfo.label.length > 0 ? lockInfo.label : qsTr("When connected"))
    Accessible.onPressAction: if (tile.available) tile.clicked()
    Keys.onPressed: (event) => {
        if (tile.available && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                               || event.key === Qt.Key_Space)) {
            if (!event.isAutoRepeat)
                tile.clicked()
            event.accepted = true
        }
    }

    // On: the theme's accent, or in Graphite the ink itself, as the phone's toggles are.
    readonly property color fillColor: {
        if (active)
            return Theme.graphite ? Theme.surfaceContent : Theme.primary
        return Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
    }
    readonly property color contentColor: {
        if (active)
            return Theme.graphite ? Theme.surface : Theme.primaryContent
        return available ? Theme.surfaceContent : Theme.surfaceContentVariant
    }

    // What unlocks it, in words; never drawn.
    LockChip {
        id: lockInfo
        visible: false
        feature: tile.feature || ({})
    }

    Rectangle {
        id: body
        anchors.fill: parent
        radius: Theme.radiusMd
        color: tile.fillColor
        border.width: Theme.graphite || Theme.glass ? 1 : 0
        border.color: Theme.glass ? Theme.cardBorder : Theme.outlineVariant
        opacity: tile.available || tile.active ? 1 : 0.55
        scale: tap.pressed && tile.available ? Theme.pressScale : 1
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }

        // Hover and press: a light wash of the ink.
        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: tile.contentColor
            opacity: !tile.available ? 0 : (tap.pressed ? 0.10 : (hover.hovered ? 0.05 : 0))
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        }

        Column {
            id: content
            anchors.centerIn: parent
            width: parent.width - 8
            spacing: 4
            Icon {
                id: glyph
                anchors.horizontalCenter: parent.horizontalCenter
                size: Theme.iconMd
                name: tile.iconPath
                // On: the filled glyph.
                filled: tile.active
                color: tile.contentColor
                Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
            }
            Txt {
                id: nameText
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                role: "caption"
                size: 11
                font.letterSpacing: Theme.graphite || Theme.fluent || Theme.cjk || Theme.arabic ? 0 : nameText.spec.tracking * nameText.scaledSize
                color: tile.contentColor
                text: tile.label
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
                Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
            }
        }

        Icon {
            visible: tile.locked
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 4
            size: 12
            name: Icons.lock
            color: tile.contentColor
            opacity: 0.7
        }
    }

    // The keyboard's focus ring, just outside the tile.
    Rectangle {
        anchors.fill: body
        anchors.margins: -3
        radius: body.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: Theme.focusVisible(tile)
    }

    HoverHandler { id: hover; cursorShape: tile.available ? Theme.controlCursor : Qt.ArrowCursor }
    TapHandler {
        id: tap
        enabled: tile.available
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: tile.clicked()
    }
}
