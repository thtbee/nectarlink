// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtQuick.Dialogs
import app.nectarlink

// Chat: notes between this PC and the device shown on Home (#698), oldest
// at the top. The device's on the left, this PC's on the right, and a box
// to write one below. Opened from Home, or by clicking a note's notification.
// What's written or sent while the device is away shows as waiting, and goes
// once it connects.
// Pictures sent between the two open in a viewer over the page (#766).
Item {
    id: page
    property bool active: true
    property string deviceId
    property string deviceName
    visible: active

    readonly property string name: ChatModel.deviceName.length > 0 ? ChatModel.deviceName : deviceName
    readonly property bool canWrite: ChatModel.supported
    // Why nothing can be written now ("" when it can).
    readonly property string reason: ChatModel.supported ? "" : qsTr("Update NectarLink on %1 to chat").arg(page.name)
    // Notes can be written, and wait.
    readonly property bool notesWait: canWrite && !ChatModel.online && deviceId.length > 0
    // The note of this PC's being changed in the box ("" for none).
    property string editingId: ""
    // Its unsent state ("waiting" or "failed") while being edited ("" once sent or
    // gone out). Unsent notes can still be saved while the device is away; one the
    // device has can't, because only this PC's copy would change.
    property string editingState: ""
    readonly property bool canSave: canWrite && (editingId.length === 0 || ChatModel.online || editingState.length > 0)
    // The new note that was in the box when the change began: back after it.
    property string keptNote: ""
    // The device the box's text is for. What's typed to one stays when you
    // look at another, or at another page (the app keeps it, as Messages' does).
    property string draftDevice: ""
    function draftKey(device) { return "chat|" + device }
    function saveDraft() {
        stopEditing()
        if (draftDevice.length > 0)
            Messages.saveDraft(draftKey(draftDevice), input.text)
    }
    function showDraft() {
        draftDevice = deviceId
        input.text = deviceId.length > 0 ? Messages.draft(draftKey(deviceId)) : ""
    }
    // A note that didn't go out, before whatever was typed since.
    function putBack(note, typed) { return typed.trim().length > 0 ? note + "\n" + typed : note }
    // A note's text is at most this long.
    readonly property int maxChars: 8192
    readonly property int typedChars: Array.from(input.text).length
    readonly property bool tooLong: typedChars > maxChars
    // The title bar's Clear chat (#1195): only with notes to clear.
    readonly property bool canClearChat: ChatModel.hasNotes
    function askClearChat() {
        clearChatSheet.open()
        cancelClearChat.forceActiveFocus()
    }

    // In front: a note that comes in needs no notification.
    readonly property bool inFront: active && Window.window !== null && Window.window.visible && Window.window.active
    onInFrontChanged: ChatModel.setInFront(inFront)
    onDeviceIdChanged: {
        clearChatSheet.close()
        deleteSheet.close()
        pasteSheet.close()
        itemMenu.close()
        itemMenu.target = null
        pictureViewer.close()
        saveDraft()
        showDraft()
        ChatModel.device = deviceId
        noteList.followLatest = true
    }
    Component.onCompleted: {
        showDraft()
        ChatModel.device = deviceId
        ChatModel.setInFront(inFront)
        input.forceActiveFocus()
    }
    Component.onDestruction: {
        saveDraft()
        ChatModel.setInFront(false)
        ChatModel.device = ""
    }

    Connections {
        target: ChatModel
        // What waited goes out now; a failed note stays failed until retried or saved.
        function onOnlineChanged() {
            if (ChatModel.online && page.editingState === "waiting")
                page.editingState = ""
        }
        // Not sent: back in the box of the device it was for.
        function onSendFailed(device, text) {
            if (device !== page.deviceId)
                Messages.saveDraft(page.draftKey(device), page.putBack(text, Messages.draft(page.draftKey(device))))
            else if (page.editingId.length > 0)
                page.keptNote = page.putBack(text, page.keptNote)
            else
                input.text = page.putBack(text, input.text)
        }
    }

    // The chat's pictures, for the viewer.
    function readPictures() {
        try { return JSON.parse(ChatModel.pictures()) } catch (e) { return [] }
    }
    function viewPicture(entryId) {
        const list = readPictures()
        const at = list.findIndex(p => p.entryId === entryId)
        if (at < 0)
            return ChatModel.openAttachment(entryId)
        pictureViewer.pictures = list
        pictureViewer.openAt(at)
    }
    // Pictures came or went while one is shown: the viewer keeps up.
    Connections {
        target: ChatModel
        enabled: pictureViewer.opened
        function onRowsInserted() { pictureViewer.replacePictures(page.readPictures()) }
        function onRowsRemoved() { pictureViewer.replacePictures(page.readPictures()) }
        function onModelReset() { pictureViewer.replacePictures(page.readPictures()) }
    }

    // Another chat, or older notes above: they're just there. A note that's
    // written or comes in is seen coming.
    Connections {
        target: ChatModel
        function onRowsInserted(parent, first) {
            if (ChatModel.loading || (first === 0 && ChatModel.count > 0))
                noteGlides.refill()
        }
    }

    function dayKey(unixSecs) {
        return unixSecs > 0 ? new Date(unixSecs * 1000).toDateString() : ""
    }

    function startEditing(noteId, text, noteState) {
        if (editingId.length === 0)
            keptNote = input.text
        editingId = noteId
        editingState = noteState === "failed" ? "failed" : (noteState && !ChatModel.online ? noteState : "")
        input.text = text
        input.cursorPosition = input.length
        input.forceActiveFocus()
    }
    function stopEditing() {
        if (editingId.length === 0)
            return
        editingId = ""
        editingState = ""
        input.text = keptNote
        keptNote = ""
    }
    function retryNote(noteId) {
        if (editingId === noteId && editingState === "failed")
            editingState = ChatModel.online ? "" : "waiting"
        ChatModel.retryNote(noteId)
    }

    // Context menu for a note or attachment (#1302).
    function openNoteMenu(source, x, y, noteId, text, canEdit, noteState) {
        const entries = [
            { key: "copy", label: qsTr("Copy text"), icon: Icons.copy }
        ]
        if (noteState === "failed")
            entries.push({ key: "retry", label: qsTr("Try again"), icon: Icons.refresh })
        if (canEdit)
            entries.push({ key: "edit", label: qsTr("Edit"), icon: Icons.edit })
        entries.push({ separator: true })
        entries.push({ key: "delete", label: qsTr("Delete"), icon: Icons.trash, danger: true })
        itemMenu.target = { kind: "note", noteId: noteId, text: text, noteState: noteState }
        itemMenu.openAt(source, x, y, entries)
    }
    function openAttachmentMenu(source, x, y, entryId, canOpen, canShowInFolder) {
        const entries = []
        if (canOpen)
            entries.push({ key: "open", label: qsTr("Open"), icon: Icons.openExternal })
        if (canShowInFolder)
            entries.push({ key: "folder", label: qsTr("Show in folder"), icon: Icons.folder })
        if (entries.length > 0)
            entries.push({ separator: true })
        entries.push({ key: "removeAttachment", label: qsTr("Remove from chat"), icon: Icons.close, danger: true })
        itemMenu.target = { kind: "attachment", entryId: entryId }
        itemMenu.openAt(source, x, y, entries)
    }
    // The same for files that still have to go.
    function openQueuedMenu(source, x, y, queueId, queueState, fileCount) {
        const entries = []
        if (queueState === "failed")
            entries.push({ key: "retry", label: qsTr("Try again"), icon: Icons.refresh })
        else if (queueState === "paused")
            entries.push({ key: "resume", label: qsTr("Resume"), icon: Icons.play })
        if (entries.length > 0)
            entries.push({ separator: true })
        entries.push({ key: "cancel", icon: Icons.close, danger: true,
                       label: queueState === "failed" ? qsTr("Remove from chat")
                           : fileCount > 1 ? qsTr("Cancel all") : qsTr("Cancel") })
        itemMenu.target = { kind: "queued", queueId: queueId }
        itemMenu.openAt(source, x, y, entries)
    }
    function menuChosen(key) {
        const t = itemMenu.target
        itemMenu.target = null
        if (!t)
            return
        if (t.kind === "note") {
            if (key === "copy")
                Messages.copy(t.text)
            else if (key === "edit")
                page.startEditing(t.noteId, t.text, t.noteState)
            else if (key === "retry")
                page.retryNote(t.noteId)
            else if (key === "delete")
                deleteSheet.openFor(t.noteId, t.noteState)
        } else if (t.kind === "queued") {
            if (key === "retry")
                TransferList.retryQueueItem(t.queueId)
            else if (key === "resume")
                TransferList.resume(t.queueId)
            else if (key === "cancel")
                TransferList.cancelQueueItem(t.queueId)
        } else if (t.kind === "attachment") {
            if (key === "open")
                ChatModel.openAttachment(t.entryId)
            else if (key === "folder")
                ChatModel.showAttachmentInFolder(t.entryId)
            else if (key === "removeAttachment")
                ChatModel.removeAttachment(t.entryId)
        }
    }

    // Enter: sends the note, or saves the one being changed.
    function submit() {
        const text = input.text
        if (text.trim().length === 0 || tooLong || !canSave)
            return
        if (editingId.length > 0) {
            ChatModel.edit(editingId, text)
            stopEditing()
            return
        }
        if (ChatModel.sending)
            return
        ChatModel.send(text)
        input.text = ""
        // Your own note is where you look next.
        noteList.followLatest = true
    }

    Item {
        id: column
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(parent.width - Theme.contentPadding * 2 + 32, 860)
        height: parent.height

        // ---- No notes yet ----
        EmptyState {
            objectName: "chatEmpty"
            anchors.fill: noteList
            visible: ChatModel.count === 0 && !ChatModel.loading
            iconPath: Icons.messages
            title: qsTr("No notes yet")
            body: qsTr("Write something, and it shows on %1.").arg(page.name)
        }

        ScrollRail { flick: noteList; wheel: false }
        WheelScroll {
            id: wheelScroll
            flick: noteList
            onMoved: noteList.followLatest = false
            onSettled: noteList.noteEnd()
        }
        ListGlides { id: noteGlides; objectName: "noteGlides"; view: noteList }
        ListView {
            id: noteList
            objectName: "chatNoteList"
            anchors.top: parent.top
            anchors.bottom: transfersCard.visible ? transfersCard.top : waitLine.top
            anchors.bottomMargin: 8
            width: parent.width
            clip: true
            spacing: 6
            cacheBuffer: 960
            // A short chat sits at the bottom, by the box.
            topMargin: 16
            function sitAtBottom() {
                topMargin = Math.max(16, height - contentHeight - bottomMargin)
            }
            bottomMargin: 8
            boundsBehavior: Flickable.StopAtBounds
            model: ChatModel
            remove: RowLeaves { on: !noteGlides.fresh }
            // Stays at the latest note until the reader scrolls away from it.
            property bool followLatest: true
            // Where it was scrolled to when it was last at the end: scrolled on
            // to stay there, its notes go along from where they were.
            property real endY: NaN
            onFollowLatestChanged: endY = NaN
            function noteEnd() {
                followLatest = originY + contentHeight + bottomMargin - contentY - height <= 8
                endY = followLatest ? contentY : NaN
            }
            function keepAtEnd() {
                if (!followLatest)
                    return
                positionViewAtEnd()
                noteGlides.shift(contentY - endY)
                endY = contentY
            }
            onCountChanged: Qt.callLater(keepAtEnd)
            onContentHeightChanged: {
                sitAtBottom()
                if (followLatest)
                    Qt.callLater(keepAtEnd)
            }
            onHeightChanged: {
                sitAtBottom()
                if (followLatest)
                    Qt.callLater(keepAtEnd)
            }
            onMovementStarted: followLatest = false
            onMovementEnded: noteEnd()
            onFlickEnded: noteEnd()
            // Near the top, by the reader's own scrolling: older notes.
            onContentYChanged: {
                const readerMoving = moving || dragging || flicking || wheelScroll.active
                if (readerMoving && ChatModel.hasMore && count > 0 && !followLatest
                    && contentY - (originY - topMargin) < 160)
                    ChatModel.loadMore()
            }
            // A note, or a file, photo or recording sent between the two.
            delegate: Item {
                id: entry
                readonly property Glide glide: Glide { item: entry; moves: !noteGlides.fresh }
                ListView.onAdd: if (!noteGlides.fresh) glide.come(0, Theme.rowTravel)
                required property int index
                required property string entryId
                required property string kind
                required property string noteId
                required property string text
                required property bool incoming
                required property real timestamp
                required property real prevTimestamp
                required property string title
                required property string size
                required property string thumbUrl
                required property bool canOpen
                required property bool canShowInFolder
                required property string media
                required property string mediaUrl
                required property string noteState
                required property string queueId
                required property string queueState
                required property real progress
                required property string reason
                required property string files
                required property int fileCount
                readonly property string dayLabel: index === 0 || page.dayKey(timestamp) !== page.dayKey(prevTimestamp)
                    ? Format.day(timestamp * 1000) : ""
                width: noteList.width
                height: shown.item ? shown.item.height : 0

                Loader {
                    id: shown
                    width: parent.width
                    sourceComponent: entry.kind === "note" ? noteComponent : attachmentComponent
                }
                Component {
                    id: noteComponent
                    ChatNote {
                        id: chatNote
                        width: entry.width
                        text: entry.text
                        timestamp: entry.timestamp
                        mine: !entry.incoming
                        noteState: entry.noteState
                        online: ChatModel.online
                        // Changing a note is for the device that wrote it, while the change can
                        // reach the other, or before the note itself did.
                        canEdit: !entry.incoming && page.canWrite && (ChatModel.online || entry.noteState.length > 0)
                        editing: page.editingId === entry.noteId
                        dayLabel: entry.dayLabel
                        onCopyRequested: Messages.copy(entry.text)
                        onEditRequested: page.startEditing(entry.noteId, entry.text, entry.noteState)
                        onRetryRequested: page.retryNote(entry.noteId)
                        onDeleteRequested: deleteSheet.openFor(entry.noteId, entry.noteState)
                        onMenuRequested: (source, x, y) => page.openNoteMenu(source, x, y, entry.noteId, entry.text,
                                                                             chatNote.canEdit, entry.noteState)
                    }
                }
                Component {
                    id: attachmentComponent
                    ChatAttachment {
                        width: entry.width
                        kind: entry.kind
                        title: entry.title
                        size: entry.size
                        thumbUrl: entry.thumbUrl
                        timestamp: entry.timestamp
                        mine: !entry.incoming
                        canOpen: entry.canOpen
                        canShowInFolder: entry.canShowInFolder
                        media: entry.media
                        mediaUrl: entry.mediaUrl
                        dayLabel: entry.dayLabel
                        queueState: entry.queueState
                        progress: entry.progress
                        reason: entry.reason
                        files: entry.files
                        fileCount: entry.fileCount
                        onCancelRequested: TransferList.cancelQueueItem(entry.queueId)
                        onCancelFileRequested: (index, name) => ChatModel.cancelQueuedFile(entry.queueId, index, name)
                        onRetryRequested: TransferList.retryQueueItem(entry.queueId)
                        onResumeRequested: TransferList.resume(entry.queueId)
                        onViewRequested: page.viewPicture(entry.entryId)
                        onOpenRequested: ChatModel.openAttachment(entry.entryId)
                        onShowInFolderRequested: ChatModel.showAttachmentInFolder(entry.entryId)
                        onRemoveRequested: ChatModel.removeAttachment(entry.entryId)
                        onMenuRequested: (source, x, y) => entry.queueId.length > 0
                            ? page.openQueuedMenu(source, x, y, entry.queueId, entry.queueState, entry.fileCount)
                            : page.openAttachmentMenu(source, x, y, entry.entryId, entry.canOpen, entry.canShowInFolder)
                    }
                }
            }
        }

        // Files on their way from the device, or that didn't make it; each joins
        // the chat once it's through. This PC's own show in the chat already.
        Rectangle {
            id: transfersCard
            objectName: "transfersCard"
            visible: transfersColumn.height > 0
            Glide { comes: true }
            anchors.left: composer.left
            anchors.right: composer.right
            anchors.bottom: waitLine.top
            anchors.bottomMargin: 8
            height: transfersColumn.height
            radius: Theme.radiusMd
            color: Theme.cardColor
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.cardBorder
            Column {
                id: transfersColumn
                anchors.left: parent.left
                anchors.leftMargin: 12
                width: parent.width - 24
                Glides {}
                Repeater {
                    model: TransferList
                    delegate: TransferItem {
                        required property string deviceId
                        width: transfersColumn.width
                        visible: incoming && deviceId === page.deviceId && (active || status === "failed")
                    }
                }
            }
        }

        // While the device is away: what happens to a note written now.
        Item {
            id: waitLine
            objectName: "waitLine"
            anchors.left: composer.left
            anchors.right: composer.right
            anchors.bottom: editBar.visible ? editBar.top : composer.top
            height: page.notesWait ? waitText.implicitHeight + 8 : 0
            visible: page.notesWait
            Glide { comes: true }
            Txt {
                id: waitText
                objectName: "waitText"
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: 16
                anchors.rightMargin: 16
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: page.canSave ? qsTr("Notes go out when %1 connects.").arg(page.name)
                    : qsTr("%1 isn't connected").arg(page.name)
            }
        }

        // Changing a note: says so, and how to stop.
        Item {
            id: editBar
            visible: page.editingId.length > 0
            Glide { comes: true }
            anchors.left: composer.left
            anchors.right: composer.right
            anchors.bottom: composer.top
            anchors.bottomMargin: 4
            height: 34
            Icon {
                id: editIcon
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                size: 16
                name: Icons.edit
                color: Theme.primary
            }
            Txt {
                anchors.left: editIcon.right
                anchors.leftMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                role: "bodySmall"
                muted: true
                text: qsTr("Editing note")
            }
            IconButton {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                width: 30; height: 30
                iconPath: Icons.close
                label: qsTr("Cancel editing")
                onClicked: {
                    page.stopEditing()
                    input.forceActiveFocus()
                }
            }
        }

        // Writing a note.
        Rectangle {
            id: composer
            readonly property bool canSend: page.canSave && !page.tooLong && input.text.trim().length > 0
                && (page.editingId.length > 0 || !ChatModel.sending)
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: 16
            height: Math.min(Math.max(input.contentHeight + 22, 48), 160)
            radius: Theme.graphite ? Theme.radiusSm : 24
            color: Theme.graphite ? "transparent" : Theme.pageFill(Theme.surfaceContainerHighest)
            border.width: input.activeFocus ? 2 : 1
            border.color: input.activeFocus ? Theme.primary : Theme.outlineVariant

            // Files go whether or not notes can: they wait for the device.
            IconButton {
                id: attachButton
                objectName: "attachButton"
                anchors.left: parent.left
                anchors.leftMargin: 6
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 6
                iconPath: Icons.attach
                label: qsTr("Send files")
                enabled: page.deviceId.length > 0
                onClicked: { filePicker.to = page.deviceId; filePicker.open() }
            }
            Flickable {
                id: inputScroll
                // Room for what reaches below the last line.
                readonly property real below: Theme.belowLine(input.font.pixelSize, input.text)
                opacity: page.canWrite ? 1 : 0.7
                anchors.left: attachButton.right
                anchors.leftMargin: 6
                anchors.right: sendButton.left
                anchors.rightMargin: 8
                anchors.top: parent.top
                // A single line sits in the middle of the box.
                anchors.topMargin: Math.max(11, (composer.height - input.contentHeight) / 2)
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Math.max(11, (composer.height - input.contentHeight) / 2) - below
                contentHeight: input.contentHeight + below
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                FieldArea {
                    id: input
                    objectName: "chatInput"
                    width: inputScroll.width
                    readOnly: !page.canWrite
                    Accessible.name: page.editingId.length > 0 ? qsTr("Editing note") : qsTr("Note to %1").arg(page.name)
                    Accessible.description: page.reason.length > 0 ? page.reason : page.notesWait ? waitText.text : ""
                    // Enter sends; Shift+Enter starts a new line; Esc stops changing a note.
                    // Pasting text is the box's own.
                    Keys.onPressed: (event) => {
                        if (event.matches(StandardKey.Paste)) {
                            event.accepted = page.offerPaste()
                        } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && !(event.modifiers & Qt.ShiftModifier)) {
                            page.submit()
                            event.accepted = true
                        } else if (event.key === Qt.Key_Escape && page.editingId.length > 0) {
                            page.stopEditing()
                            event.accepted = true
                        }
                    }
                    onCursorRectangleChanged: {
                        if (cursorRectangle.y < inputScroll.contentY)
                            inputScroll.contentY = cursorRectangle.y
                        else if (cursorRectangle.y + cursorRectangle.height + inputScroll.below > inputScroll.contentY + inputScroll.height)
                            inputScroll.contentY = cursorRectangle.y + cursorRectangle.height + inputScroll.below - inputScroll.height
                    }
                    hint: page.reason.length > 0 ? page.reason : qsTr("Note to %1").arg(page.name)
                }
            }
            IconButton {
                id: sendButton
                anchors.right: parent.right
                anchors.rightMargin: 6
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 6
                iconPath: page.editingId.length > 0 ? Icons.check : Icons.send
                label: page.editingId.length > 0 ? qsTr("Save") : qsTr("Send")
                tonal: composer.canSend
                enabled: composer.canSend
                onClicked: page.submit()
            }
            Spinner {
                anchors.centerIn: sendButton
                visible: ChatModel.sending && page.editingId.length === 0
            }
            // Close to the limit: how close.
            Txt {
                anchors.right: parent.right
                anchors.rightMargin: 16
                anchors.bottom: parent.top
                anchors.bottomMargin: 4
                visible: page.typedChars > page.maxChars - 200
                role: "bodySmall"
                color: page.tooLong ? Theme.error : Theme.surfaceContentVariant
                text: Qt.locale().toString(page.typedChars) + " / " + Qt.locale().toString(page.maxChars)
            }
        }
    }

    // Files picked or dropped go to the device, as Send files on Home does;
    // each shows in the chat once it's through.
    function sendFiles(urls, to) {
        if (urls.length === 0 || to.length === 0)
            return
        TransferList.send(to, urls)
        noteList.followLatest = true
    }

    // Copied files or a copied picture: asks whether to send them. False when it's text.
    function offerPaste() {
        return deviceId.length > 0 && ChatModel.offerPaste()
    }
    // The same while something else on the page has the focus.
    Shortcut {
        sequences: [StandardKey.Paste]
        enabled: page.active && !input.activeFocus && !pictureViewer.opened && !itemMenu.opened
            && ModalStack.top(page.Window.window) === null
        onActivated: page.offerPaste()
    }
    ChatPasteSheet {
        id: pasteSheet
        deviceName: page.name
        waits: !ChatModel.online
        pasted: ChatModel.pasted
        onSendRequested: {
            ChatModel.sendPasted()
            noteList.followLatest = true
        }
        onDropped: {
            ChatModel.dropPasted()
            input.forceActiveFocus()
        }
    }

    PictureViewer {
        id: pictureViewer
        objectName: "pictureViewer"
        anchors.fill: parent
        deviceName: page.name
        onCopyRequested: (entryId) => ChatModel.copyAttachment(entryId)
        onOpenRequested: (entryId) => ChatModel.openAttachment(entryId)
        onSaveAsRequested: (entryId, url) => {
            saveAsDialog.entryId = entryId
            // Starts where the picture is, with its name.
            saveAsDialog.selectedFile = url
            saveAsDialog.open()
        }
        onClosed: input.forceActiveFocus()
    }

    FilePicker {
        id: saveAsDialog
        what: "save_picture"
        property string entryId: ""
        title: qsTr("Save picture as")
        fileMode: FileDialog.SaveFile
        onAccepted: ChatModel.saveAttachmentAs(entryId, selectedFile.toString())
        onRejected: pictureViewer.forceActiveFocus()
    }

    FilePicker {
        id: filePicker
        what: "chat_files"
        // The device it was opened for: the page can turn to another one meanwhile.
        property string to: ""
        title: qsTr("Send files to %1").arg(page.name)
        fileMode: FileDialog.OpenFiles
        onAccepted: page.sendFiles(selectedFiles.map(url => url.toString()), to)
    }

    DropArea {
        id: drop
        anchors.fill: parent
        enabled: page.deviceId.length > 0
        onEntered: (drag) => drag.accepted = drag.hasUrls
        onDropped: (drag) => {
            if (drag.hasUrls) {
                page.sendFiles(drag.urls.map(url => url.toString()), page.deviceId)
                drag.accept(Qt.CopyAction)
            }
        }
    }
    Rectangle {
        anchors.fill: parent
        anchors.margins: Theme.contentPadding / 2
        radius: Theme.radiusXl
        visible: opacity > 0
        opacity: drop.containsDrag ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
        color: Qt.rgba(Theme.primaryContainer.r, Theme.primaryContainer.g, Theme.primaryContainer.b, 0.92)
        border.width: 2
        border.color: Theme.primary
        Column {
            anchors.centerIn: parent
            spacing: 8
            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                size: 40
                name: Icons.attach
                stroke: 1.6
                color: Theme.primaryContainerContent
            }
            Txt {
                anchors.horizontalCenter: parent.horizontalCenter
                role: "headline"
                color: Theme.primaryContainerContent
                text: qsTr("Drop to send to %1").arg(page.name)
            }
        }
    }

    // Clearing the chat: its notes go from this PC only.
    Sheet {
        id: clearChatSheet
        cardWidth: 400
        onOpenedChanged: if (!opened) input.forceActiveFocus()
        Column {
            width: parent.width
            spacing: 18
            Txt {
                width: parent.width
                role: "headline"
                wrapMode: Text.WordWrap
                text: qsTr("Clear chat with %1?").arg(page.name)
            }
            Txt {
                width: parent.width
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: {
                    const text = qsTr("Deletes the notes on this PC. Files stay, and %1 keeps its copy.").arg(page.name)
                    return ChatModel.hasWaitingNotes ? text + " " + qsTr("Notes still waiting won't be sent.") : text
                }
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button {
                    id: cancelClearChat
                    variant: "text"
                    text: qsTr("Cancel")
                    KeyNavigation.tab: confirmClearChat
                    KeyNavigation.backtab: confirmClearChat
                    onClicked: clearChatSheet.close()
                }
                Button {
                    id: confirmClearChat
                    variant: "danger"
                    iconPath: Icons.trash
                    text: qsTr("Clear chat")
                    onClicked: {
                        if (ChatModel.clearNotes()) {
                            page.stopEditing()
                            clearChatSheet.close()
                        }
                    }
                }
            }
        }
    }

    // Deleting a note: it goes from both devices.
    Sheet {
        id: deleteSheet
        objectName: "deleteNoteSheet"
        property string noteId: ""
        property string noteState: ""
        cardWidth: 400
        onOpenedChanged: if (!opened) input.forceActiveFocus()
        function openFor(id, state) {
            noteId = id
            noteState = state
            open()
            cancelDelete.forceActiveFocus()
        }
        Column {
            width: parent.width
            spacing: 18
            Txt {
                width: parent.width
                role: "headline"
                wrapMode: Text.WordWrap
                text: qsTr("Delete note?")
            }
            Txt {
                width: parent.width
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: deleteSheet.noteState.length > 0
                    ? qsTr("%1 doesn't have it yet, and won't get it.").arg(page.name)
                    : ChatModel.online
                    ? qsTr("It's deleted on this PC and on %1.").arg(page.name)
                    : qsTr("It's deleted on this PC. %1 isn't connected, so it keeps its copy.").arg(page.name)
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button {
                    id: cancelDelete
                    objectName: "cancelDeleteNote"
                    variant: "text"
                    text: qsTr("Cancel")
                    KeyNavigation.tab: confirmDelete
                    KeyNavigation.backtab: confirmDelete
                    onClicked: deleteSheet.close()
                }
                Button {
                    id: confirmDelete
                    objectName: "confirmDeleteNote"
                    variant: "danger"
                    iconPath: Icons.trash
                    text: qsTr("Delete")
                    onClicked: {
                        if (page.editingId === deleteSheet.noteId)
                            page.stopEditing()
                        ChatModel.remove(deleteSheet.noteId)
                        deleteSheet.close()
                    }
                }
            }
        }
    }

    // Right-click menu for a note or attachment (#1302).
    ContextMenu {
        id: itemMenu
        objectName: "chatContextMenu"
        property var target: null
        onChosen: (key) => page.menuChosen(key)
    }
}
