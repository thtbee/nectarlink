// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Inline undo bar shown briefly after dismissing a notification, group, or feed.
Rectangle {
    id: undoBanner
    height: undoRow.height + 16
    visible: NotificationList.undoLabel.length > 0
    radius: Theme.radiusMd
    color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.surfaceContainerHigh))
    border.width: Theme.graphite || Theme.glass ? 1 : 0
    border.color: Theme.glass ? Theme.cardBorder : Theme.outlineVariant

    Timer {
        id: undoTimer
        interval: 6000
        running: NotificationList.undoLabel.length > 0
        onTriggered: NotificationList.clearUndo()
    }
    Connections {
        target: NotificationList
        function onUndoLabelChanged() {
            if (NotificationList.undoLabel.length > 0)
                undoTimer.restart()
        }
    }
    Row {
        id: undoRow
        anchors.left: parent.left
        anchors.leftMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width - 24
        spacing: 8
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(60, parent.width - undoBtn.width - closeUndoBtn.width - 16)
            role: "bodySmall"
            elide: Text.ElideRight
            text: NotificationList.undoLabel
        }
        Button {
            id: undoBtn
            anchors.verticalCenter: parent.verticalCenter
            variant: "tonal"
            size: "sm"
            text: qsTr("Undo")
            onClicked: NotificationList.undoDismiss()
        }
        IconButton {
            id: closeUndoBtn
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.close
            label: qsTr("Dismiss")
            onClicked: NotificationList.clearUndo()
        }
    }
}
