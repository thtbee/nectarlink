// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The header of the open Messages conversation, or the "To" row of a new text.
Item {
    id: chatHeader
    required property Item page
    required property Selection msgSel
    required property Item composer

    property alias toField: toField
    // Who it's with, along with the messages of the one just opened.
    function comeIn(way) {
        if (who.visible)
            whoTurn.come(0, way * Theme.rowTravel)
    }
    visible: !!page.openThread || page.composing
    width: parent.width
    height: page.composing ? Math.max(64, composeHeaderRow.implicitHeight + 24) : 64
    // The list is right beside an open conversation, so only a new message
    // has a way out here. (Esc closes either.)
    IconButton {
        id: backButton
        objectName: "composeClose"
        readonly property bool shown: page.composing && !msgSel.active
        anchors.left: parent.left
        anchors.leftMargin: shown ? 12 : 16
        anchors.verticalCenter: parent.verticalCenter
        width: shown ? implicitWidth : 0
        visible: shown
        iconPath: Icons.close
        label: qsTranslate("MessagesPage", "Discard message (Esc)")
        onClicked: page.closeChat()
    }
    Column {
        id: who
        Glide { id: whoTurn; item: who; comes: true }
        anchors.left: backButton.right
        anchors.leftMargin: 8
        anchors.right: headerActions.visible ? headerActions.left : parent.right
        anchors.rightMargin: headerActions.visible ? 8 : 24
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2
        visible: !page.composing && !msgSel.active
        Row {
            width: parent.width
            spacing: 8
            Txt {
                id: headerTitleTxt
                width: Math.min(implicitWidth, parent.width - (headerAppPill.visible ? headerAppPill.width + 8 : 0))
                text: page.openThread ? page.openThread.title : ""
                role: "title"
                elide: Text.ElideRight
            }
            Rectangle {
                id: headerAppPill
                anchors.verticalCenter: headerTitleTxt.verticalCenter
                visible: !!page.openThread && !!page.openThread.isChat
                height: 20
                width: headerAppPillLabel.implicitWidth + 14
                radius: 10
                color: Theme.secondaryContainer
                Txt {
                    id: headerAppPillLabel
                    anchors.centerIn: parent
                    role: "label"
                    verbatim: true
                    size: 11
                    color: Theme.secondaryContainerContent
                    text: page.openThread && page.openThread.appName ? page.openThread.appName : Messages.currentAppName
                }
            }
        }
        Txt {
            width: parent.width
            visible: page.openThread && !page.openThread.isChat && page.openThread.title !== page.openThread.addresses
            text: !page.openThread ? "" : page.openThread.addresses
            role: "bodySmall"
            muted: true
            elide: Text.ElideRight
        }
    }
    Row {
        id: headerActions
        Glide { item: headerActions; comes: true }
        anchors.right: parent.right
        anchors.rightMargin: 14
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2
        visible: !page.composing && !!page.openThread && !msgSel.active
        IconButton {
            iconPath: Icons.checkSquare
            label: qsTranslate("MessagesPage", "Select messages")
            onClicked: msgSel.start()
        }
        IconButton {
            id: callThreadButton
            visible: !!page.openThread && !page.openThread.isChat && !page.openThread.group
                && page.openThread.addresses.length > 0 && PhoneCall.canDial
            enabled: !PhoneCall.dialing
            iconPath: Icons.call
            label: page.openThread ? qsTranslate("MessagesPage", "Call %1").arg(page.openThread.title) : qsTranslate("MessagesPage", "Call")
            onClicked: if (page.openThread) PhoneCall.dial(page.openThread.addresses)
        }
        IconButton {
            id: moreButton
            objectName: "moreButton"
            iconPath: Icons.more
            label: qsTranslate("MessagesPage", "More")
            onClicked: page.openConversationMenu(moreButton)
        }
    }
    // Selecting messages: how many, and what to do with them.
    Row {
        id: selectionActions
        Glide { item: selectionActions; comes: true }
        anchors.left: parent.left
        anchors.leftMargin: 12
        anchors.right: parent.right
        anchors.rightMargin: 14
        anchors.verticalCenter: parent.verticalCenter
        visible: msgSel.active
        spacing: 2
        IconButton {
            objectName: "cancelMessageSelection"
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.close
            label: qsTranslate("MessagesPage", "Cancel selection (Esc)")
            onClicked: msgSel.clear()
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(60, parent.width - 4 * 36 - 8)
            leftPadding: 8
            elide: Text.ElideRight
            role: "title"
            text: qsTranslate("MessagesPage", "%n selected", "", msgSel.count)
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            objectName: "copySelectedMessages"
            enabled: msgSel.count > 0 && page.textOf(msgSel.inOrder(page.messageOrder)).length > 0
            iconPath: Icons.copy
            label: qsTranslate("MessagesPage", "Copy text")
            onClicked: {
                Messages.copy(page.textOf(msgSel.inOrder(page.messageOrder)))
                msgSel.clear()
            }
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            objectName: "unreadSelectedMessages"
            enabled: msgSel.count > 0
            iconPath: Icons.mail
            label: msgSel.count > 1 ? qsTranslate("MessagesPage", "Mark %n messages as unread", "", msgSel.count) : qsTranslate("MessagesPage", "Mark as unread")
            onClicked: page.markMessagesUnread(msgSel.inOrder(page.messageOrder))
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            objectName: "deleteSelectedMessages"
            enabled: msgSel.count > 0
            iconPath: Icons.trash
            label: qsTranslate("MessagesPage", "Delete")
            onClicked: page.askDelete("messages", msgSel.inOrder(page.messageOrder))
        }
    }
    // New message: who to (one or more recipients).
    Item {
        id: composeHeaderRow
        Glide { item: composeHeaderRow; comes: true }
        anchors.left: backButton.right
        anchors.leftMargin: 8
        anchors.right: parent.right
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        height: implicitHeight
        implicitHeight: Math.max(36, Math.max(composeToLabel.implicitHeight, composeHeaderFlow.implicitHeight, addRecipientButton.height))
        visible: page.composing
        Txt {
            id: composeToLabel
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            text: qsTranslate("MessagesPage", "To")
            role: "title"
        }
        Flow {
            id: composeHeaderFlow
            objectName: "composeRecipientsFlow"
            anchors.left: composeToLabel.right
            anchors.leftMargin: 12
            anchors.right: addRecipientButton.left
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 6

            Repeater {
                model: page.composeRecipients
                delegate: Rectangle {
                    id: rcChip
                    required property int index
                    required property var modelData
                    readonly property string labelText: modelData.name && modelData.name.length > 0
                        ? modelData.name : modelData.number
                    objectName: "recipientChip_" + index
                    height: Math.max(28, rcLabel.implicitHeight + 10)
                    width: composeHeaderFlow.width > 0
                        ? Math.min(composeHeaderFlow.width, rcLabel.implicitWidth + 38)
                        : rcLabel.implicitWidth + 38
                    radius: height / 2
                    color: Theme.secondaryContainer
                    border.width: Theme.graphite || Theme.glass ? 1 : 0
                    border.color: Theme.outlineVariant
                    Txt {
                        id: rcLabel
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.right: rcRemove.left
                        anchors.rightMargin: 4
                        anchors.verticalCenter: parent.verticalCenter
                        role: "label"
                        elide: Text.ElideRight
                        color: Theme.secondaryContainerContent
                        text: rcChip.labelText
                    }
                    Item {
                        id: rcRemove
                        objectName: "removeRecipientBtn_" + rcChip.index
                        anchors.right: parent.right
                        anchors.rightMargin: 4
                        anchors.verticalCenter: parent.verticalCenter
                        width: 18; height: 18
                        activeFocusOnTab: true
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTranslate("MessagesPage", "Remove %1").arg(rcChip.labelText)
                        Accessible.onPressAction: page.removeRecipient(rcChip.index)
                        Keys.onPressed: (event) => {
                            if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                                return
                            event.accepted = true
                            if (!event.isAutoRepeat)
                                page.removeRecipient(rcChip.index)
                        }
                        FocusRing { radius: 9 }
                        Icon {
                            anchors.centerIn: parent
                            size: 16
                            name: Icons.close
                            color: rcRemoveMouse.containsMouse
                                ? Theme.secondaryContainerContent
                                : Theme.surfaceContentVariant
                        }
                        MouseArea {
                            id: rcRemoveMouse
                            anchors.fill: parent
                            // The cross is small; what takes the click isn't.
                            anchors.margins: -6
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: page.removeRecipient(rcChip.index)
                        }
                    }
                }
            }

            Field {
                id: toField
                objectName: "toField"
                width: page.composeRecipients.length === 0
                    ? composeHeaderFlow.width
                    : Math.min(composeHeaderFlow.width, 220)
                height: Math.max(28, implicitHeight + 6)
                verticalAlignment: TextInput.AlignVCenter
                font.pixelSize: Theme.textPx(15)
                readOnly: !page.canAddRecipient && text.length === 0
                Accessible.name: toHint.text
                onTextChanged: {
                    if (text.indexOf(",") < 0 && text.indexOf(";") < 0)
                        return
                    const parts = text.split(/[,;]/)
                    const trailing = parts.pop()
                    for (let i = 0; i < parts.length; i++)
                        page.addRecipient(parts[i], "")
                    text = trailing.replace(/^\s+/, "")
                }
                Keys.onReturnPressed: {
                    if (toField.text.trim().length > 0)
                        page.commitRecipientInput()
                    else if (page.composeRecipients.length > 0)
                        composer.focusText()
                }
                Keys.onEnterPressed: {
                    if (toField.text.trim().length > 0)
                        page.commitRecipientInput()
                    else if (page.composeRecipients.length > 0)
                        composer.focusText()
                }
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Backspace && toField.text.length === 0
                        && page.composeRecipients.length > 0) {
                        page.removeRecipient(page.composeRecipients.length - 1)
                        event.accepted = true
                    }
                }
                Txt {
                    id: toHint
                    width: parent.width
                    anchors.verticalCenter: parent.verticalCenter
                    visible: Theme.hintShown(toField)
                    role: "body"
                    muted: true
                    text: page.composeRecipients.length === 0
                        ? qsTranslate("MessagesPage", "Name or phone number")
                        : page.canAddRecipient
                            ? qsTranslate("MessagesPage", "Add another recipient")
                            : Messages.canGroup
                                ? qsTranslate("MessagesPage", "Up to %1 people in a group text").arg(page.groupLimit)
                                : qsTranslate("MessagesPage", "Update NectarLink on the phone to text a group")
                }
            }
        }
        IconButton {
            id: addRecipientButton
            objectName: "addRecipientButton"
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.plus
            label: qsTranslate("MessagesPage", "Add recipient")
            enabled: toField.text.trim().length > 0
            onClicked: {
                page.commitRecipientInput()
                toField.forceActiveFocus()
            }
        }
    }
    Divider { anchors.bottom: parent.bottom; width: parent.width }
}
