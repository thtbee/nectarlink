// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A message a search found (MessagesFound): whose conversation it's in, when,
// and the piece of it with the words. It opens the conversation there.
Item {
    id: row
    required property Item page
    property var message
    readonly property string words: message.outgoing ? qsTranslate("NotificationItem", "You: %1").arg(message.text) : message.text
    height: 72
    activeFocusOnTab: true
    Accessible.role: Accessible.ListItem
    Accessible.name: message.title + ", " + Format.shortTime(message.date) + ". " + words
    Accessible.onPressAction: open()
    function open() {
        page.openFound(message)
    }
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            open()
            event.accepted = true
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.leftMargin: 8
        anchors.rightMargin: 8
        radius: Theme.radiusLg
        color: hover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06) : "transparent"
        border.width: Theme.focusVisible(row) ? 2 : 0
        border.color: Theme.primary
    }
    Avatar {
        id: face
        anchors.left: parent.left
        anchors.leftMargin: 20
        anchors.verticalCenter: parent.verticalCenter
        width: 40; height: 40
        photo: row.message.photo
        // As in the list: a number or a group gets an icon.
        readonly property bool named: !/^[\d+(#*]/.test(row.message.title)
        name: row.message.group || !named ? "" : row.message.title
        iconPath: row.message.group ? Icons.messages : named ? "" : Icons.person
        hue: named && !row.message.group ? row.page.hueOf(row.message.title) : -1
    }
    Column {
        anchors.left: face.right
        anchors.leftMargin: 12
        anchors.right: parent.right
        anchors.rightMargin: 20
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2
        Item {
            width: parent.width
            height: name.height
            Txt {
                id: name
                anchors.left: parent.left
                width: Math.min(implicitWidth, parent.width - when.width - 8)
                text: row.message.title
                role: "body"
                weight: 500
            }
            Txt {
                id: when
                anchors.right: parent.right
                anchors.baseline: name.baseline
                text: Format.shortTime(row.message.date)
                role: "bodySmall"
                muted: true
            }
        }
        Txt {
            width: parent.width
            text: row.words
            role: "bodySmall"
            muted: true
            maximumLineCount: 1
        }
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: row.open() }
}
