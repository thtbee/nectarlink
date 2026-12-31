// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// One of NectarLink's own pop-ups for a phone notification (OwnPopupsWindow):
// what it says, its actions, a reply, and Dismiss. A click opens it, as with
// the system's pop-ups.
Rectangle {
    id: card
    // A row of OwnPopups.items.
    property var popup: ({})
    // Its time runs: it's to be seen, and nobody is busy with one of them.
    property bool counting: false
    readonly property int seconds: Preferences.ownPopupSeconds
    property int secondsLeft: seconds
    onSecondsChanged: secondsLeft = seconds
    readonly property int alert: popup.alert || 0
    onAlertChanged: {
        secondsLeft = seconds
        say()
    }

    property bool writing: false
    // Its notification went while a reply was being written: only that is left, to copy.
    readonly property bool gone: popup.gone === true
    onGoneChanged: if (gone && typeof card.Accessible.announce === "function") card.Accessible.announce(goneNote.text)
    readonly property alias replyField: input
    readonly property string who: popup.title && popup.title.length > 0 ? popup.title : (popup.source || "")
    // The window has to take the keyboard for the reply; the reply is done with it.
    signal keysWanted()
    signal keysDone()
    signal dismissed()
    signal timeUp()

    function startReply() {
        writing = true
        keysWanted()
        input.forceActiveFocus()
    }
    function endReply() {
        writing = false
        input.text = ""
        keysDone()
    }
    function send() {
        const text = input.text
        if (text.trim().length === 0 || gone)
            return
        writing = false
        keysDone()
        // Gone a moment ago: the reply stays.
        if (OwnPopups.reply(popup.id, text) === false)
            startReply()
    }
    // To a screen reader, without taking the keyboard.
    function say() {
        if (visible && typeof card.Accessible.announce === "function")
            card.Accessible.announce(card.Accessible.name)
    }
    Component.onCompleted: Qt.callLater(say)

    Timer {
        interval: 1000
        repeat: true
        running: card.counting && card.seconds > 0 && !card.writing
        onTriggered: {
            card.secondsLeft -= 1
            if (card.secondsLeft <= 0) {
                stop()
                card.timeUp()
            }
        }
    }

    height: content.height + 28
    radius: Theme.graphite ? Theme.radiusMd : Theme.radiusXl
    color: Theme.surface
    border.width: 1
    border.color: Theme.outlineVariant

    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: [popup.source, popup.title, popup.text].filter(s => s && s.length > 0).join(", ")
    Accessible.onPressAction: OwnPopups.open(popup.id)
    Keys.onPressed: (event) => {
        if (writing)
            return
        if (event.key === Qt.Key_Delete) {
            event.accepted = true
            card.dismissed()
        } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            event.accepted = true
            if (!event.isAutoRepeat)
                OwnPopups.open(popup.id)
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: card.radius
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: Theme.focusVisible(card)
    }

    MouseArea {
        anchors.fill: parent
        enabled: !card.writing
        cursorShape: enabled ? Theme.controlCursor : Qt.ArrowCursor
        onClicked: OwnPopups.open(card.popup.id)
    }

    Item {
        id: appIcon
        anchors.left: parent.left
        anchors.leftMargin: 14
        y: 14
        width: 32
        height: 32
        Image {
            id: iconImage
            anchors.fill: parent
            source: card.popup.icon || ""
            sourceSize: Qt.size(64, 64)
            mipmap: true
            visible: status === Image.Ready
        }
        Avatar {
            anchors.fill: parent
            visible: iconImage.status !== Image.Ready
            name: card.popup.source || ""
        }
    }

    IconButton {
        id: closeButton
        objectName: "popupDismiss"
        anchors.right: parent.right
        anchors.rightMargin: 8
        y: 8
        compact: true
        iconPath: Icons.close
        label: qsTranslate("NotificationItem", "Dismiss")
        onClicked: card.dismissed()
    }

    Column {
        id: content
        anchors.left: appIcon.right
        anchors.leftMargin: 12
        anchors.right: parent.right
        anchors.rightMargin: 14
        y: 14
        spacing: 4

        Txt {
            anchors.left: parent.left
            width: parent.width - closeButton.width
            role: "caption"
            muted: true
            verbatim: true
            elide: Text.ElideRight
            text: card.popup.source || ""
        }
        Txt {
            anchors.left: parent.left
            width: parent.width - closeButton.width
            visible: text.length > 0
            role: "title"
            size: 14
            elide: Text.ElideRight
            maximumLineCount: 1
            text: card.popup.title || ""
        }
        Txt {
            objectName: "popupText"
            width: parent.width
            visible: text.length > 0
            role: "body"
            wrapMode: Text.Wrap
            maximumLineCount: 5
            elide: Text.ElideRight
            text: card.popup.text || ""
        }

        Column {
            id: progress
            readonly property var bar: card.popup.progress || null
            readonly property bool known: bar !== null && bar.value !== null && bar.value !== undefined
            visible: bar !== null
            width: parent.width
            spacing: 4
            topPadding: 2
            ProgressBar {
                width: parent.width
                visible: progress.known
                value: progress.known ? progress.bar.value : 0
            }
            Txt {
                width: parent.width
                role: "caption"
                muted: true
                elide: Text.ElideRight
                text: progress.bar ? [progress.bar.status, progress.bar.label].filter(s => s && s.length > 0 && s !== card.popup.text).join(" · ") : ""
                visible: text.length > 0
            }
        }

        RoundedImage {
            objectName: "popupPicture"
            readonly property string image: card.popup.image || ""
            readonly property real shape: status === Image.Ready
                ? implicitImageHeight / Math.max(1, implicitImageWidth)
                : status === Image.Loading ? NotificationList.pictureShape(image) : 0
            anchors.left: parent.left
            width: Math.min(parent.width, 280)
            height: Math.min(150, width * shape)
            visible: image.length > 0 && shape > 0
            source: image.length > 0 ? NotificationList.picture(image) : ""
            sourceSize.width: 560
            fillMode: Image.PreserveAspectCrop
        }

        Flow {
            objectName: "popupButtons"
            readonly property var actions: card.popup.actions || []
            width: parent.width
            spacing: 6
            topPadding: 4
            visible: !card.writing && (actions.length > 0 || Boolean(card.popup.canReply))
            Button {
                objectName: "popupReply"
                visible: Boolean(card.popup.canReply)
                variant: "tonal"
                size: "sm"
                text: card.popup.replyLabel && card.popup.replyLabel.length > 0
                    ? card.popup.replyLabel : qsTranslate("NotificationItem", "Reply")
                onClicked: card.startReply()
            }
            Repeater {
                model: parent.actions
                delegate: Button {
                    required property var modelData
                    readonly property bool code: modelData.id === "copy_otp"
                    objectName: "popupAction:" + modelData.id
                    variant: code ? "tonal" : "text"
                    size: "sm"
                    iconPath: code ? Icons.copy : ""
                    text: modelData.title
                    onClicked: OwnPopups.act(card.popup.id, modelData.id)
                }
            }
        }

        Item {
            width: parent.width
            height: 44
            visible: card.writing
            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width
                height: 40
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                border.width: input.activeFocus ? 2 : 1
                border.color: input.activeFocus ? Theme.primary : Theme.outlineVariant

                Field {
                    id: input
                    objectName: "popupReplyInput"
                    anchors.left: parent.left
                    anchors.leftMargin: 16
                    anchors.right: sendButton.left
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    Keys.onReturnPressed: card.send()
                    Keys.onEnterPressed: card.send()
                    Keys.onEscapePressed: card.endReply()
                    hint: qsTranslate("NotificationItem", "Reply to %1").arg(card.who)
                }
                // Clicked again after the keyboard went to another window: the
                // press goes on to the field.
                MouseArea {
                    anchors.fill: parent
                    onPressed: (mouse) => {
                        card.keysWanted()
                        input.forceActiveFocus()
                        mouse.accepted = false
                    }
                }
                IconButton {
                    id: sendButton
                    objectName: "popupSend"
                    anchors.right: parent.right
                    anchors.rightMargin: 4
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: card.gone ? Icons.copy : Icons.send
                    label: card.gone ? qsTranslate("NotificationItem", "Copy text") : qsTranslate("NotificationItem", "Send")
                    enabled: input.text.trim().length > 0
                    onClicked: {
                        if (!card.gone) {
                            card.send()
                            return
                        }
                        input.selectAll()
                        input.copy()
                    }
                }
            }
        }
        Txt {
            id: goneNote
            objectName: "popupGone"
            width: parent.width
            visible: card.writing && card.gone
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
            text: qsTr("The notification is gone, so this can't be sent. You can copy it.")
        }
    }
}
