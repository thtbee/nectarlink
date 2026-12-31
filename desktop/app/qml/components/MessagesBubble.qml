// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A message in an open Messages conversation (MessagesPage's Bubble):
// right-aligned when sent from the phone.
Item {
    required property Item page
    required property Selection msgSel
    required property Sheet msgImagePreviewSheet

    id: bubble
    property var message
    // The list is being filled anew (ListGlides).
    property bool quiet: false
    readonly property Glide glide: Glide { item: bubble; moves: !bubble.quiet }
    // The message before it (the page adds what is needed of it to each row).
    readonly property var previous: message.hasPrev ? ({ date: message.prevDate, sender: message.prevSender }) : null
    readonly property bool mine: message.outgoing
    // Chosen among others to copy, delete...
    readonly property bool picked: msgSel.has(message.id)
    readonly property real maxWidth: Math.min(width * 0.72, 520)
    readonly property bool hasUrl: message.body.indexOf("http://") >= 0 || message.body.indexOf("https://") >= 0
    readonly property bool newDay: {
        if (!previous)
            return true
        // By the calendar alone: 23:55 and 00:02 are two days.
        const d1 = new Date(previous.date)
        const d2 = new Date(message.date)
        return d1.getFullYear() !== d2.getFullYear() || d1.getMonth() !== d2.getMonth() || d1.getDate() !== d2.getDate()
    }
    readonly property bool showSender: !!message.sender && (!previous || previous.sender !== message.sender || newDay)
    readonly property string time: new Date(message.date).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
    // The time is under the last of a few that go together; one that isn't
    // sent yet, or wasn't, always says so.
    readonly property bool showMeta: message.joinsNext !== true
        || message.status === "failed" || message.status === "pending" || message.status === "unsure"
    height: day.height + sender.height + content.height + (showMeta ? meta.height + 6 : 0) + codeRow.height + 4

    HoverHandler { id: bubbleHover }

    // Chosen: tinted from edge to edge, with a check in the margin.
    Rectangle {
        anchors.fill: parent
        anchors.topMargin: day.height
        visible: bubble.picked
        color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.14)
    }

    // The day, above its first message.
    Txt {
        id: day
        width: parent.width
        height: bubble.newDay ? undefined : 0
        visible: bubble.newDay
        topPadding: 18
        bottomPadding: 10
        horizontalAlignment: Text.AlignHCenter
        role: "label"
        muted: true
        text: bubble.newDay ? Format.day(bubble.message.date) : ""
    }
    // Who wrote it, in a group.
    Txt {
        id: sender
        anchors.top: day.bottom
        anchors.left: parent.left
        anchors.leftMargin: 30
        height: bubble.showSender ? undefined : 0
        visible: bubble.showSender
        topPadding: 1
        bottomPadding: 1
        role: "bodySmall"
        muted: true
        text: bubble.message.sender || ""
    }

    Rectangle {
        id: content
        anchors.top: sender.bottom
        anchors.right: bubble.mine ? parent.right : undefined
        anchors.left: bubble.mine ? undefined : parent.left
        anchors.leftMargin: 24
        anchors.rightMargin: 24
        readonly property var audioList: bubble.message.audios || []
        width: Math.max(pictures.width, audiosCol.width, Math.min(text.implicitWidth, bubble.maxWidth - 28) + 28)
        height: pictures.height + audiosCol.height + (text.visible ? text.height + 18 : 0)
        radius: 18
        color: bubble.mine ? Theme.primaryContainer : Theme.pageFill(Theme.surfaceContainerHigh)
        border.width: Theme.graphite ? 1 : 0
        border.color: Theme.outlineVariant
        Column {
            id: pictures
            width: bubble.message.images.length > 0 ? Math.min(260, bubble.maxWidth) : 0
            // By count, so a picture arriving only changes its own source: a new list
            // of the same pictures would build every one of them again.
            Repeater {
                model: bubble.message.images.length
                delegate: Item {
                    id: picItem
                    required property int index
                    readonly property string modelData: bubble.message.images[index] || ""
                    width: pictures.width
                    // A frame of one size, loaded or not: a bubble that changes height as its
                    // picture arrives moves everything above it. The picture is cropped to it
                    // and shown whole when opened.
                    height: Math.round(width * 0.7)
                    activeFocusOnTab: modelData.length > 0
                    Accessible.role: Accessible.Button
                    Accessible.name: qsTranslate("MessagesPage", "Open image attachment")
                    Accessible.onPressAction: if (picItem.modelData.length > 0) msgImagePreviewSheet.openFor(picItem.modelData)
                    Keys.onPressed: (event) => {
                        if (picItem.modelData.length > 0 && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                            msgImagePreviewSheet.openFor(picItem.modelData)
                            event.accepted = true
                        }
                    }
                    RoundedImage {
                        id: picture
                        anchors.fill: parent
                        radius: 18
                        source: parent.modelData
                        fillMode: Image.PreserveAspectCrop
                        sourceSize.width: 520
                    }
                    Rectangle {
                        anchors.fill: parent
                        radius: 18
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.primary
                        visible: Theme.focusVisible(picItem)
                    }
                    Spinner { anchors.centerIn: parent; visible: parent.modelData.length === 0 }
                    // Not while selecting: a click then chooses the message.
                    TapHandler {
                        enabled: !msgSel.active
                        acceptedModifiers: Qt.NoModifier
                        onTapped: if (parent.modelData.length > 0) msgImagePreviewSheet.openFor(parent.modelData)
                    }
                    HoverHandler { cursorShape: parent.modelData.length > 0 ? Qt.PointingHandCursor : Qt.ArrowCursor }
                }
            }
        }
        Column {
            id: audiosCol
            anchors.top: pictures.bottom
            width: content.audioList.length > 0 ? Math.min(240, bubble.maxWidth) : 0
            spacing: 4
            Repeater {
                model: content.audioList.length
                delegate: Rectangle {
                    id: audioPill
                    required property int index
                    readonly property var modelData: content.audioList[index]
                    width: audiosCol.width
                    height: 44
                    radius: 14
                    color: "transparent"
                    readonly property bool playable: Boolean(modelData.url) && modelData.url.length > 0
                    function play() { if (playable) Qt.openUrlExternally(modelData.url) }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: qsTranslate("MessagesPage", "Voice note") + (modelData.size ? ", " + modelData.size : "")
                    Accessible.onPressAction: play()
                    Keys.onPressed: (event) => {
                        if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                            return
                        event.accepted = true
                        if (!event.isAutoRepeat)
                            play()
                    }
                    FocusRing {}
                    Row {
                        anchors.left: parent.left
                        anchors.leftMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 10
                        Rectangle {
                            width: 28; height: 28; radius: 14
                            anchors.verticalCenter: parent.verticalCenter
                            color: bubble.mine ? Theme.primary : Theme.secondaryContainer
                            Icon {
                                anchors.centerIn: parent
                                size: 16
                                name: Icons.speaker
                                color: bubble.mine ? Theme.primaryContent : Theme.secondaryContainerContent
                            }
                        }
                        Column {
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 1
                            Txt {
                                role: "bodySmall"
                                weight: 600
                                color: bubble.mine ? Theme.primaryContainerContent : Theme.surfaceContent
                                text: qsTranslate("MessagesPage", "Voice note")
                            }
                            Txt {
                                role: "caption"
                                color: bubble.mine ? Theme.primaryContainerContent : Theme.surfaceContentVariant
                                opacity: 0.8
                                text: (audioPill.modelData.size || "") + (audioPill.modelData.url && audioPill.modelData.url.length > 0 ? qsTranslate("MessagesPage", " · Click to play") : qsTranslate("MessagesPage", " · Loading…"))
                            }
                        }
                    }
                    HoverHandler { cursorShape: audioPill.modelData.url && audioPill.modelData.url.length > 0 ? Qt.PointingHandCursor : Qt.ArrowCursor }
                    TapHandler { onTapped: audioPill.play() }
                }
            }
        }
        TextEdit {
            id: text
            anchors.top: audiosCol.bottom
            anchors.topMargin: 9
            anchors.left: parent.left
            anchors.leftMargin: 14
            width: Math.min(implicitWidth, bubble.maxWidth - 28)
            visible: bubble.message.body.length > 0 || bubble.message.attachments > 0
            text: bubble.message.body.length > 0
                ? (bubble.hasUrl ? Format.linkified(bubble.message.body) : bubble.message.body)
                : qsTranslate("MessagesPage", "Attachment (open it on the phone)")
            readOnly: true
            selectByMouse: !msgSel.active
            wrapMode: TextEdit.Wrap
            textFormat: bubble.hasUrl ? TextEdit.RichText : TextEdit.PlainText
            onLinkActivated: (link) => page.openWebLink(link)
            HoverHandler { cursorShape: text.hoveredLink.length > 0 ? Qt.PointingHandCursor : Qt.IBeamCursor }
            font.family: Theme.fontUi
            // Upright unless the bubble is italic on purpose.
            font.variableAxes: font.italic ? ({}) : Theme.fieldAxes
            font.pixelSize: Theme.textPx(14)
            renderType: Theme.textRenderType
            font.italic: bubble.message.body.length === 0
            color: bubble.mine ? Theme.primaryContainerContent : Theme.surfaceContent
            selectionColor: Theme.primary
            selectedTextColor: Theme.primaryContent
        }
    }
    // A ring to choose it by while selecting, a check when chosen.
    Rectangle {
        anchors.left: parent.left
        anchors.leftMargin: 3
        anchors.verticalCenter: content.verticalCenter
        width: 18; height: 18
        radius: 9
        visible: scale > 0
        scale: msgSel.active ? 1 : 0
        Lively on scale {}
        color: bubble.picked ? Theme.primary : "transparent"
        border.width: 2
        border.color: bubble.picked ? Theme.primary : Theme.outline
        Icon {
            anchors.centerIn: parent
            size: 12
            visible: bubble.picked
            name: Icons.check
            color: Theme.primaryContent
        }
    }
    // Clicks that select, above the text so that it still takes the rest: Ctrl
    // (Cmd) toggles, Shift selects up to it, and any click does while selecting.
    // Right-click, or press and hold on a touch screen, opens the menu.
    Item {
        id: pointer
        anchors.fill: parent
        anchors.topMargin: day.height
        z: 5
        function pick(modifiers) {
            msgSel.click(bubble.message.id, page.messageOrder,
                (modifiers & Qt.ControlModifier) !== 0, (modifiers & Qt.ShiftModifier) !== 0)
        }
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: (point) => page.openMessageMenu(pointer, point.position.x, point.position.y, bubble.message)
        }
        TapHandler {
            acceptedDevices: PointerDevice.TouchScreen
            onLongPressed: page.openMessageMenu(pointer, point.position.x, point.position.y, bubble.message)
        }
        TapHandler {
            acceptedButtons: Qt.LeftButton
            acceptedModifiers: Qt.ControlModifier
            onTapped: pointer.pick(Qt.ControlModifier)
        }
        TapHandler {
            acceptedButtons: Qt.LeftButton
            acceptedModifiers: Qt.ShiftModifier
            onTapped: pointer.pick(Qt.ShiftModifier)
        }
        TapHandler {
            enabled: msgSel.active
            acceptedButtons: Qt.LeftButton
            acceptedModifiers: Qt.NoModifier
            onTapped: pointer.pick(Qt.NoModifier)
        }
    }
    // Ringed for a moment when a clicked notification brought it here.
    Rectangle {
        anchors.fill: content
        anchors.margins: -3
        radius: content.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        opacity: page.focusId === bubble.message.id ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    }
    Txt {
        id: meta
        objectName: "messageTime"
        anchors.top: content.bottom
        anchors.topMargin: bubble.showMeta ? 3 : 0
        height: bubble.showMeta ? lineHeight : 0
        visible: bubble.showMeta
        anchors.right: bubble.mine ? content.right : undefined
        anchors.left: bubble.mine ? undefined : content.left
        anchors.leftMargin: 6
        anchors.rightMargin: 6
        role: "bodySmall"
        size: 11
        color: bubble.message.status === "failed" ? Theme.error : Theme.surfaceContentVariant
        text: bubble.message.status === "failed" ? qsTranslate("MessagesPage", "Not sent")
            : bubble.message.status === "pending" ? qsTranslate("MessagesPage", "Sending…")
            : bubble.message.status === "unsure" ? qsTranslate("MessagesPage", "May not have gone out. Check on the phone.")
            // The day is in the separator above.
            : bubble.time
    }
    // One without its time underneath shows it here under the pointer.
    Txt {
        objectName: "messageHoverTime"
        anchors.verticalCenter: content.verticalCenter
        anchors.left: bubble.mine ? undefined : copyButton.right
        anchors.right: bubble.mine ? copyButton.left : undefined
        anchors.margins: 4
        visible: !bubble.showMeta && opacity > 0
        opacity: bubbleHover.hovered ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        role: "bodySmall"
        size: 11
        muted: true
        text: bubble.time
    }
    // Copy the text (shown while hovered).
    IconButton {
        id: copyButton
        // A finger's first tap here shows it (it can't hover).
        property bool tapped: false
        Timer { interval: 4000; running: copyButton.tapped; onTriggered: copyButton.tapped = false }
        MouseArea {
            anchors.fill: parent
            enabled: copyButton.opacity === 0
            onPressed: copyButton.tapped = true
        }
        anchors.verticalCenter: content.verticalCenter
        anchors.left: bubble.mine ? undefined : content.right
        anchors.right: bubble.mine ? content.left : undefined
        anchors.margins: 4
        width: 32; height: 32
        visible: bubble.message.body.length > 0
        opacity: bubbleHover.hovered || activeFocus || tapped ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
        iconPath: Icons.copy
        label: qsTranslate("MessagesPage", "Copy text")
        onClicked: Messages.copy(bubble.message.body)
    }
    // A one-time code, one click from the clipboard.
    Item {
        id: codeRow
        anchors.top: meta.bottom
        width: parent.width
        height: bubble.message.code ? codeButton.height + 6 : 0
        visible: !!bubble.message.code
        Button {
            id: codeButton
            anchors.left: parent.left
            anchors.leftMargin: 24
            y: 4
            variant: "tonal"
            size: "sm"
            iconPath: copied ? Icons.check : Icons.copy
            property bool copied: false
            text: copied ? qsTranslate("MessagesPage", "Copied") : qsTranslate("MessagesPage", "Copy code %1").arg(bubble.message.code || "")
            onClicked: {
                Messages.copy(bubble.message.code)
                copied = true
                copiedTimer.restart()
            }
            Timer { id: copiedTimer; interval: 2000; onTriggered: codeButton.copied = false }
        }
    }
}
