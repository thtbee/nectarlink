// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Messages box to write a text or an inline chat reply.
Rectangle {
    id: composer
    required property Item page
    required property Item chatHeader
    required property ListView messageList
    required property Item attachmentBar

    property alias input: input
    property alias attachButton: attachButton
    visible: !!page.openThread || page.composing
    readonly property bool isChat: Messages.currentIsChat && !page.composing
    readonly property bool groupSms: !isChat && !!page.openThread && page.openThread.group
    // An open group thread, or a new text to more than one person.
    readonly property bool groupText: groupSms || (page.composing && page.composeRecipients.length > 1)
    readonly property bool groupBlocked: groupSms && !Messages.canGroup
    readonly property bool chatReplyDisabled: isChat && !Messages.currentCanReply
    readonly property bool inputDisabled: groupBlocked || chatReplyDisabled
    readonly property bool validAttachment: !isChat && Messages.hasAttachment && Messages.attachmentError.length === 0 && Messages.attachmentSize.length > 0
    readonly property bool attachmentBlocked: !isChat && Messages.hasAttachment && !validAttachment
    readonly property bool canSend: !Messages.sending
        && !inputDisabled
        && !attachmentBlocked
        && (isChat ? Messages.currentCanReply : page.ready)
        && (input.text.trim().length > 0 || validAttachment)
        && (!page.composing || page.composeRecipients.length > 0 || chatHeader.toField.text.trim().length > 0)
        && (!page.composing || page.allComposeNumbers().length <= page.recipientLimit)
    function focusText() { input.forceActiveFocus() }
    function send() {
        if (!canSend)
            return
        // The box holds the text of the conversation shown, or of the new message: only there
        // does it go. If another one opened that isn't shown yet, it stays in the box.
        const thread = page.composing ? "" : Messages.thread
        if (page.draftKey !== page.deviceId + "|" + thread)
            return
        if (page.composing) {
            const recipients = page.allComposeNumbers()
            if (recipients.length === 0
                    || !Messages.sendTo(page.deviceId, recipients.join(", "), page.composeName(), input.text))
                return
        } else if (!Messages.send(page.deviceId, thread, input.text)) {
            return
        }
        // Your own message is where you look next, wherever you had scrolled to.
        messageList.positionViewAtBeginning()
        input.text = ""
        Messages.saveDraft(page.draftKey, "")
        page.composing = false
        page.composeRecipients = []
        chatHeader.toField.text = ""
    }
    // It only fades in: growing with the text, it's in its place at once.
    Glide { item: composer; comes: true; moves: false }
    anchors.bottom: parent.bottom
    anchors.margins: 16
    height: Math.min(Math.max(input.contentHeight + 22, 48), 160)
    radius: Theme.graphite ? Theme.radiusSm : 24
    color: Theme.graphite ? "transparent" : Theme.pageFill(Theme.surfaceContainerHighest)
    border.width: input.activeFocus ? 2 : 1
    border.color: input.activeFocus ? Theme.primary : Theme.outlineVariant

    IconButton {
        id: attachButton
        anchors.left: parent.left
        anchors.leftMargin: 6
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 6
        visible: !composer.isChat && !composer.groupBlocked && !page.noPictures
        enabled: page.ready && !Messages.sending
        iconPath: Icons.photo
        label: qsTranslate("MessagesPage", "Attach image (MMS)")
        onClicked: page.chooseAttachment()
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: {
                if (Messages.pasteClipboardImage())
                    composer.focusText()
            }
        }
    }

    // Which SIM it goes out on, when the phone has more than one (#474).
    // A click moves to the next; the phone's label says which is which.
    Chip {
        id: simChip
        readonly property var sims: { try { return JSON.parse(Messages.sims || "[]") } catch (e) { return [] } }
        readonly property int current: Math.max(0, sims.findIndex(s => s.id === Messages.sim))
        readonly property string fullLabel: sims.length > 0 ? sims[current].label : ""
        visible: sims.length > 1 && !composer.isChat && !composer.groupBlocked
        anchors.left: attachButton.visible ? attachButton.right : parent.left
        anchors.leftMargin: 4
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 9
        interactive: !Messages.sending
        // The whole "SIM 1 · Airtel", as Calls shows it (#1609), so two
        // lines are told apart; a long carrier name is cut short.
        text: fullLabel
        width: Math.min(implicitWidth, Math.max(96, composer.width * 0.3))
        Accessible.name: qsTranslate("MessagesPage", "Sending from %1. Switch SIM").arg(fullLabel)
        onClicked: Messages.chooseSim(sims[(current + 1) % sims.length].id)
    }

    Flickable {
        id: inputScroll
        // Room for what reaches below the last line.
        readonly property real below: Theme.belowLine(input.font.pixelSize, input.text)
        anchors.left: simChip.visible ? simChip.right : (attachButton.visible ? attachButton.right : parent.left)
        anchors.leftMargin: simChip.visible || attachButton.visible ? 4 : 18
        anchors.right: sendButton.left
        anchors.rightMargin: 8
        anchors.top: parent.top
        // A single line sits in the middle of the box.
        anchors.topMargin: Math.max(11, (composer.height - input.contentHeight) / 2)
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Math.max(11, (composer.height - input.contentHeight) / 2) - below
        contentHeight: input.contentHeight + below
        // Only text that scrolls is cut at the box: the hint's letters reach a little
        // below a line of an empty box.
        clip: contentHeight > height + 1
        boundsBehavior: Flickable.StopAtBounds
        FieldArea {
            id: input
            objectName: "composeBodyInput"
            width: inputScroll.width
            readOnly: composer.inputDisabled
            Accessible.name: composer.isChat
                ? qsTranslate("MessagesPage", "Reply in %1").arg(Messages.currentAppName)
                : qsTranslate("MessagesPage", "Text message")
            // Enter sends; Shift+Enter starts a new line; Ctrl+V pastes clipboard image when available.
            Keys.onPressed: (event) => {
                if (!composer.isChat && !composer.groupBlocked
                    && ((event.key === Qt.Key_V && (event.modifiers & Qt.ControlModifier))
                        || event.matches(StandardKey.Paste))) {
                    if (Messages.pasteClipboardImage()) {
                        event.accepted = true
                        return
                    }
                }
                if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && !(event.modifiers & Qt.ShiftModifier)) {
                    composer.send()
                    event.accepted = true
                }
            }
            onCursorRectangleChanged: {
                if (cursorRectangle.y < inputScroll.contentY)
                    inputScroll.contentY = cursorRectangle.y
                else if (cursorRectangle.y + cursorRectangle.height + inputScroll.below > inputScroll.contentY + inputScroll.height)
                    inputScroll.contentY = cursorRectangle.y + cursorRectangle.height + inputScroll.below - inputScroll.height
            }
            Txt {
                visible: Theme.hintShown(input)
                role: "body"
                muted: true
                elide: Text.ElideRight
                width: input.width
                text: composer.chatReplyDisabled
                    ? qsTranslate("MessagesPage", "Its notification is gone, so you can't reply")
                    : composer.isChat
                        ? qsTranslate("MessagesPage", "Reply in %1…").arg(Messages.currentAppName)
                        : composer.groupBlocked
                            ? qsTranslate("MessagesPage", "Update NectarLink on the phone to reply to a group")
                            : Messages.hasAttachment
                                ? qsTranslate("MessagesPage", "Add a caption (optional)…")
                                : composer.groupText
                                    ? qsTranslate("MessagesPage", "Group text (MMS)")
                                    : qsTranslate("MessagesPage", "Text message")
            }
        }
    }
    IconButton {
        id: sendButton
        objectName: "composeSendButton"
        anchors.right: parent.right
        anchors.rightMargin: 6
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 6
        iconPath: Icons.send
        label: qsTranslate("MessagesPage", "Send")
        tonal: composer.canSend
        enabled: composer.canSend
        onClicked: composer.send()
    }
    Spinner {
        anchors.centerIn: sendButton
        visible: Messages.sending
    }
    // Long texts: how many SMS they take.
    Txt {
        anchors.right: parent.right
        anchors.rightMargin: 16
        anchors.bottom: parent.top
        // Above the picture to send, which stands on the box.
        anchors.bottomMargin: 4 + (attachmentBar.visible ? attachmentBar.height + 8 : 0)
        visible: !composer.isChat && input.text.length > 120
        role: "bodySmall"
        muted: true
        readonly property int texts: Format.smsCount(input.text)
        text: (texts === 1 ? qsTranslate("MessagesPage", "%1 characters · 1 text")
                           : qsTranslate("MessagesPage", "%1 characters · %n texts", "", texts)).arg(input.text.length)
    }
}
