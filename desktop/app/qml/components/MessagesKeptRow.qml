// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A text to someone new that waits above the Messages list: it didn't go out, or was left
// unfinished. A click goes on with it.
Item {
    id: row
    // { id, to, name, body, attachment, state }
    required property var kept
    readonly property bool failed: kept.state === "failed"
    readonly property string who: kept.name.length > 0 ? kept.name : kept.to
    signal resume()
    signal drop()

    objectName: "keptText_" + kept.id
    height: 56
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: title.text + ". " + snippet.text
    Accessible.onPressAction: resume()
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            event.accepted = true
            if (!event.isAutoRepeat)
                row.resume()
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.leftMargin: 8
        anchors.rightMargin: 8
        radius: Theme.radiusLg
        color: hover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
                             : "transparent"
        border.width: Theme.focusVisible(row) ? 2 : 0
        border.color: Theme.primary
    }
    Item {
        anchors.left: parent.left
        anchors.leftMargin: 20
        anchors.right: dropButton.left
        anchors.rightMargin: 8
        height: parent.height
        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: row.resume() }
        Column {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            spacing: 2
            Txt {
                id: title
                width: parent.width
                role: "bodySmall"
                weight: 600
                elide: Text.ElideRight
                color: row.failed ? Theme.error : Theme.surfaceContent
                text: row.failed ? qsTranslate("MessagesPage", "Not sent: %1").arg(row.who)
                    : row.kept.state === "unsure" ? qsTranslate("MessagesPage", "Check on the phone: %1").arg(row.who)
                    : row.who.length > 0 ? qsTranslate("MessagesPage", "Draft: %1").arg(row.who)
                    : qsTranslate("MessagesPage", "Draft")
            }
            Txt {
                id: snippet
                width: parent.width
                role: "bodySmall"
                muted: true
                elide: Text.ElideRight
                maximumLineCount: 1
                text: row.kept.body.trim().length > 0 ? row.kept.body.trim().replace(/\s+/g, " ")
                                                      : qsTranslate("MessagesPage", "Attachment")
            }
        }
    }
    IconButton {
        id: dropButton
        objectName: "dropKept"
        anchors.right: parent.right
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        width: 32; height: 32
        iconPath: Icons.close
        label: qsTranslate("MessagesPage", "Delete")
        onClicked: row.drop()
    }
}
