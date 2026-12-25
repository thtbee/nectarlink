// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Now playing's two dots that switch between the phone's and this PC's player.
Row {
    required property Item card

    visible: card.sourceSwitch
    spacing: 0
    height: 7

    Item {
        id: phoneDot
        objectName: "sourceDotPhone"
        anchors.verticalCenter: parent.verticalCenter
        width: phoneDotPill.width + 10
        height: 16
        activeFocusOnTab: (card.sourceSwitch && visible && enabled) || activeFocus
        Accessible.role: Accessible.Button
        Accessible.name: qsTranslate("NowPlaying", "Show phone media")
        Accessible.checkable: true
        Accessible.checked: !card.isLocalPc
        Accessible.onPressAction: {
            if (card.sourceSwitch)
                card.switchSource("phone")
        }
        Keys.onPressed: (event) => {
            if (card.sourceSwitch
                && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                card.switchSource("phone")
                event.accepted = true
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: 8
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(phoneDot)
        }
        Rectangle {
            id: phoneDotPill
            anchors.centerIn: parent
            width: !card.isLocalPc ? 14 : 5.5
            height: 5.5
            radius: 2.75
            color: !card.isLocalPc
                ? Theme.primary
                : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.28)
            Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
            Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: 180 } }
        }
        HoverHandler { cursorShape: Theme.controlCursor }
        TapHandler { onTapped: card.switchSource("phone") }
    }

    Item {
        id: pcDot
        objectName: "sourceDotPc"
        anchors.verticalCenter: parent.verticalCenter
        width: pcDotPill.width + 10
        height: 16
        activeFocusOnTab: (card.sourceSwitch && visible && enabled) || activeFocus
        Accessible.role: Accessible.Button
        Accessible.name: qsTranslate("NowPlaying", "Show PC media")
        Accessible.checkable: true
        Accessible.checked: card.isLocalPc
        Accessible.onPressAction: {
            if (card.sourceSwitch)
                card.switchSource("local")
        }
        Keys.onPressed: (event) => {
            if (card.sourceSwitch
                && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                card.switchSource("local")
                event.accepted = true
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: 8
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(pcDot)
        }
        Rectangle {
            id: pcDotPill
            anchors.centerIn: parent
            width: card.isLocalPc ? 14 : 5.5
            height: 5.5
            radius: 2.75
            color: card.isLocalPc
                ? Theme.primary
                : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.28)
            Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
            Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: 180 } }
        }
        HoverHandler { cursorShape: Theme.controlCursor }
        TapHandler { onTapped: card.switchSource("local") }
    }
}
