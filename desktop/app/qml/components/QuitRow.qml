// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Quit NectarLink, as Settings shows it (#814): at the foot of General, away
// from the sidebar category list. A quiet button, never red, with the keyboard
// shortcut beside it.
Rectangle {
    id: quitRow
    readonly property string shortcutText: Qt.platform.os === "osx" ? "⌘Q" : "Ctrl+Q"
    readonly property color fg: Theme.surfaceContentVariant

    // Search and the settings:quit link point here: focus it and flash it.
    function flash() {
        forceActiveFocus(Qt.OtherFocusReason)
        flashAnim.restart()
    }

    implicitHeight: 42
    radius: Theme.radiusMd
    activeFocusOnTab: true
    color: Theme.fluent
        ? (quitMouse.pressed ? Theme.subtleFillTertiary : (quitMouse.containsMouse ? Theme.subtleFillSecondary : "transparent"))
        : (quitMouse.containsMouse
            ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.06 : 0.04)
            : "transparent")
    border.width: Theme.focusVisible(quitRow) ? 2 : 0
    border.color: Theme.primary

    Accessible.role: Accessible.Button
    Accessible.name: qsTr("Quit NectarLink")
    Accessible.description: qsTr("Stop running on this PC until you open it again")
    Accessible.onPressAction: AppController.quitApp()
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            AppController.quitApp()
            event.accepted = true
        }
    }

    Row {
        anchors.left: parent.left
        anchors.leftMargin: 12
        anchors.right: hint.left
        anchors.rightMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        spacing: 12
        Icon {
            anchors.verticalCenter: parent.verticalCenter
            size: 20
            name: Icons.power
            color: quitRow.fg
        }
        Txt {
            width: parent.width - 32
            anchors.verticalCenter: parent.verticalCenter
            role: "label"
            size: 13
            text: qsTr("Quit NectarLink")
            color: quitRow.fg
            elide: Text.ElideRight
        }
    }

    Txt {
        id: hint
        anchors.right: parent.right
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        role: "caption"
        muted: true
        text: quitRow.shortcutText
    }

    // The flash when search or a link points here.
    Rectangle {
        id: flashRing
        anchors.fill: parent
        anchors.margins: -3
        radius: quitRow.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        opacity: 0
        SequentialAnimation {
            id: flashAnim
            NumberAnimation { target: flashRing; property: "opacity"; to: 1; duration: Theme.reduceMotion ? 0 : 120 }
            PauseAnimation { duration: 900 }
            NumberAnimation { target: flashRing; property: "opacity"; to: 0; duration: Theme.reduceMotion ? 0 : 400 }
        }
    }

    MouseArea {
        id: quitMouse
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Theme.controlCursor
        onClicked: AppController.quitApp()
    }
}
