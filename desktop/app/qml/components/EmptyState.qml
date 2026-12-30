// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// What a page, or a part of one, shows with nothing in it: a round icon, a
// title, one line and at most one thing to do, a little above the middle of
// the room it's given (it fills its parent). `offline` offers Reconnect;
// `actionText` anything else. More, such as a LockChip, goes inside.
Item {
    id: empty
    property string iconPath
    property string title
    property string body
    property string actionText
    property string actionIcon
    // What the page needs from the phone (AppController.featureState), when that's why it's
    // empty: with no `body` it says where to allow a permission that's missing there.
    property var needs: ({})
    // The phone isn't connected: the one thing to do about it.
    property bool offline: false
    default property alias extras: more.data
    signal action()

    anchors.fill: parent

    Column {
        id: content
        objectName: "emptyStateContent"
        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.round(Math.max(0, empty.height - height) * 0.42)
        width: Math.max(0, Math.min(360, empty.width - 40))
        spacing: 12
        // It comes in when the last of what was here is gone.
        Glide { item: content; comes: true }

        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: empty.iconPath.length > 0
            width: 48; height: 48
            radius: Theme.graphite ? Theme.radiusSm : 24
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.secondaryContainer))
            border.width: Theme.graphite || Theme.glass ? 1 : 0
            border.color: Theme.glass ? Theme.cardBorder : Theme.outlineVariant
            Icon {
                anchors.centerIn: parent
                size: Theme.iconLg
                name: empty.iconPath
                color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
            }
        }
        Column {
            width: parent.width
            spacing: 4
            Txt {
                objectName: "emptyTitle"
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "title"
                text: empty.title
            }
            Txt {
                objectName: "emptyBody"
                width: parent.width
                visible: text.length > 0
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: empty.body.length > 0 ? empty.body
                    : (empty.needs || {}).action === "grantPermission"
                      ? qsTranslate("LockChip", "Open NectarLink on your phone and allow this in Settings.") : ""
            }
        }
        Column {
            id: more
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 8
        }
        Button {
            objectName: "emptyReconnect"
            anchors.horizontalCenter: parent.horizontalCenter
            visible: empty.offline
            variant: "tonal"
            size: "sm"
            iconPath: Icons.refresh
            busy: trying.running
            text: qsTr("Reconnect")
            onClicked: {
                trying.restart()
                AppController.syncNow()
            }
            Timer { id: trying; interval: 6000 }
        }
        Button {
            objectName: "emptyAction"
            anchors.horizontalCenter: parent.horizontalCenter
            visible: !empty.offline && empty.actionText.length > 0
            variant: "tonal"
            size: "sm"
            iconPath: empty.actionIcon
            text: empty.actionText
            onClicked: empty.action()
        }
    }
}
