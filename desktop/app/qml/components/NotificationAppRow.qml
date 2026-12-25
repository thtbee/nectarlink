// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A phone app in Settings › Notifications: its icon (its initial until one
// loads, #1072), its name and what its notifications do on this PC.
// Right-click, a long press, Shift+F10 or the Menu key asks for its menu,
// which can take it off the list (#1063).
Item {
    id: row
    property string app
    property string name
    // A file URL, or "".
    property string icon
    // "show", "quiet", "notWhenOpen" or "hidden".
    property string rule: "show"
    // The app has a version for this PC, so "Not when open on PC" is offered.
    property bool onPc: false
    signal ruleChosen(string rule)
    signal menuRequested(real x, real y, bool byKeyboard)

    // Taller when its choice wraps onto two lines in a narrow window.
    height: Math.max(54, choice.height + 12)
    activeFocusOnTab: true
    Accessible.role: Accessible.ListItem
    Accessible.name: name
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
            row.menuRequested(appIcon.x + appIcon.width, row.height / 2, true)
            event.accepted = true
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusSm
        color: "transparent"
        border.width: Theme.focusVisible(row) ? 2 : 0
        border.color: Theme.primary
    }
    // Under the choice: its clicks are its own.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.RightButton
        onClicked: (mouse) => row.menuRequested(mouse.x, mouse.y, false)
    }
    TapHandler {
        acceptedDevices: PointerDevice.TouchScreen
        onLongPressed: row.menuRequested(point.position.x, point.position.y, false)
    }

    Item {
        id: appIcon
        anchors.left: parent.left
        anchors.leftMargin: 4
        anchors.verticalCenter: parent.verticalCenter
        width: 28; height: 28
        Image {
            id: appImage
            objectName: "appIcon"
            anchors.fill: parent
            source: row.icon
            sourceSize: Qt.size(56, 56)
            asynchronous: true
            mipmap: true
            visible: status === Image.Ready
        }
        Avatar {
            objectName: "appInitial"
            anchors.fill: parent
            visible: appImage.status !== Image.Ready
            name: row.name
        }
    }
    Txt {
        anchors.left: appIcon.right
        anchors.leftMargin: 14
        anchors.right: choice.left
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        role: "body"
        text: row.name
        elide: Text.ElideRight
    }
    Segmented {
        id: choice
        objectName: "appRule"
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        // Leaves the app's name about 70 px; past that the choice wraps.
        maxWidth: row.width > 0 ? Math.max(120, row.width - 130) : 0
        options: [
            { value: "show", label: qsTr("Show") },
            { value: "quiet", label: qsTr("No pop-ups") }
        ].concat(row.onPc || row.rule === "notWhenOpen"
                 ? [{ value: "notWhenOpen", label: qsTr("Not when open on PC") }] : [],
                 [{ value: "hidden", label: qsTr("Hide") }])
        value: row.rule
        onPicked: (value) => row.ruleChosen(value)
    }
}
