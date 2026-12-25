// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The bar Home shows while it's arranged (#476): whose Home it is, Undo,
// Redo, Reset, Add cards and Done, and "Use for all phones" when there's
// more than one phone. Changes are saved as they're made; Done only ends
// arranging.
Rectangle {
    id: bar
    property HomeLayoutController controller
    // The other paired phones' IDs.
    property var otherPhones: []
    signal addRequested()

    implicitHeight: content.implicitHeight + 20
    radius: Theme.radiusLg
    color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
    border.width: Theme.graphite || Theme.glass ? 1 : 0
    border.color: Theme.outlineVariant

    Accessible.role: Accessible.ToolBar
    Accessible.name: qsTr("Customize Home")

    Column {
        id: content
        anchors.left: parent.left
        anchors.leftMargin: 14
        y: 10
        width: parent.width - 28
        spacing: 6

        Item {
            width: parent.width
            height: Math.max(who.implicitHeight, actions.height)

            Row {
                id: who
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                width: Math.max(0, parent.width - actions.width - 16)
                spacing: 8
                visible: width > 120
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: 20
                    name: Icons.edit
                    color: Theme.primary
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 26
                    role: "title"
                    size: 14
                    elide: Text.ElideRight
                    text: bar.controller ? qsTr("Customizing %1").arg(bar.controller.deviceName) : ""
                }
            }

            Row {
                id: actions
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 4
                IconButton {
                    objectName: "homeUndo"
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.undo
                    label: Format.withKeys(qsTr("Undo (Ctrl+Z)"))
                    enabled: Preferences.homeCanUndo
                    onClicked: bar.controller.undo()
                }
                IconButton {
                    objectName: "homeRedo"
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.redo
                    label: Format.withKeys(qsTr("Redo (Ctrl+Shift+Z)"))
                    enabled: Preferences.homeCanRedo
                    onClicked: bar.controller.redo()
                }
                Button {
                    objectName: "homeUseForAll"
                    anchors.verticalCenter: parent.verticalCenter
                    visible: bar.otherPhones.length > 0
                    variant: "text"
                    size: "sm"
                    iconPath: Icons.columns
                    text: qsTr("Use for all phones")
                    onClicked: bar.controller.useForAll(bar.otherPhones)
                }
                Button {
                    objectName: "homeReset"
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "text"
                    size: "sm"
                    iconPath: Icons.refresh
                    text: qsTr("Reset")
                    onClicked: bar.controller.reset()
                }
                Button {
                    objectName: "homeAddCards"
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.plus
                    text: qsTr("Add cards")
                    onClicked: bar.addRequested()
                }
                Button {
                    objectName: "homeDone"
                    anchors.verticalCenter: parent.verticalCenter
                    size: "sm"
                    iconPath: Icons.check
                    text: qsTr("Done")
                    onClicked: bar.controller.finishEditing()
                }
            }
        }

        Txt {
            width: parent.width
            role: "caption"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("Drag a card to move it, or its edges to resize it. With the keyboard, Tab to a card: arrow keys move it, Shift+arrow keys resize it. The call, webcam and transfers cards show only while something is on, and can't be hidden.")
        }
    }
}
