// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Whom setup installs for, side by side: everyone on this PC, or only this
// account, which needs no administrator (#901).
Rectangle {
    id: root

    property color ink
    property color muted
    property color panel
    property color track
    property color focusColor

    implicitWidth: choices.implicitWidth
    implicitHeight: 34
    radius: height / 2
    color: track
    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("Install NectarLink")

    component Choice: Item {
        id: choice
        required property bool onlyMe
        required property string text
        property Choice other
        readonly property bool chosen: Setup.onlyMe === onlyMe
        width: label.implicitWidth + 36
        height: root.implicitHeight
        // Tab goes to the chosen one, and the arrows to the other.
        activeFocusOnTab: chosen
        Accessible.role: Accessible.RadioButton
        Accessible.name: text
        Accessible.checkable: true
        Accessible.checked: chosen
        Accessible.onPressAction: choose()
        Keys.onSpacePressed: choose()
        Keys.onLeftPressed: other.choose()
        Keys.onRightPressed: other.choose()

        // The focus first: the one that has it can't stop being Tab's.
        function choose() {
            if (other.activeFocus)
                choice.forceActiveFocus()
            Setup.chooseWho(onlyMe)
        }

        Rectangle {
            anchors.fill: parent
            anchors.margins: 3
            radius: height / 2
            color: root.panel
            border.width: 1
            border.color: Qt.rgba(root.ink.r, root.ink.g, root.ink.b, 0.10)
            opacity: choice.chosen ? 1 : 0
            Behavior on opacity { enabled: !Setup.reduceMotion; NumberAnimation { duration: 140 } }
        }
        Rectangle {
            anchors.fill: parent
            radius: height / 2
            color: "transparent"
            border.width: 2
            border.color: root.focusColor
            visible: choice.activeFocus
        }
        Text {
            id: label
            anchors.centerIn: parent
            font.family: "Figtree"
            font.pixelSize: 13
            // The same weight for both, or the row would change its width.
            font.weight: Font.DemiBold
            color: choice.chosen ? root.ink : root.muted
            text: choice.text
        }
        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: choice.choose()
        }
    }

    Row {
        id: choices
        Choice {
            id: everyone
            objectName: "everyoneChoice"
            onlyMe: false
            other: mine
            text: qsTr("For everyone")
        }
        Choice {
            id: mine
            objectName: "onlyMeChoice"
            onlyMe: true
            other: everyone
            text: qsTr("Only for me")
        }
    }
}
