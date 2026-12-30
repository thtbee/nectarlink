// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home's chat card: the latest notes or files with this device, and the way in.
HomeCardFrame {
    id: chatHomeCard
    required property Item home
    required property Item page

    readonly property var latest: {
        const raw = ChatModel.revision >= 0 ? ChatModel.latest(home.deviceId) : ""
        try {
            return raw.length > 0 ? JSON.parse(raw) : null
        } catch (e) {
            return null
        }
    }
    // Large: the three latest, oldest first.
    readonly property var notes: {
        if (chatHomeCard.size !== "l")
            return chatHomeCard.latest ? [chatHomeCard.latest] : []
        try {
            return ChatModel.revision >= 0 ? JSON.parse(ChatModel.recent(home.deviceId, 3)) : []
        } catch (e) {
            return []
        }
    }
    // Nothing yet: one line that invites a note. Notes have no ID of their own here.
    SyncModel { id: listed }
    function syncNotes() {
        const seen = ({})
        listed.sync(notes.length > 0 ? notes.map(note => {
            const key = [note.timestamp, note.kind, note.incoming, note.text].join("|")
            seen[key] = (seen[key] || 0) + 1
            return { id: key + "|" + seen[key], note: note }
        }) : [{ id: "none", note: null }])
    }
    onNotesChanged: syncNotes()
    Component.onCompleted: syncNotes()
    headerActions: [
        Button {
            anchors.verticalCenter: parent.verticalCenter
            variant: "text"
            size: "sm"
            text: qsTranslate("HomePage", "Open")
            Accessible.name: qsTranslate("HomePage", "Chat with %1").arg(home.name)
            onClicked: AppController.currentPage = "chat"
        }
    ]

    Column {
        width: parent.width
        spacing: 8
        Glides {}
        Repeater {
            model: listed
            delegate: Item {
                id: chatPreview
                required property string json
                readonly property var modelData: JSON.parse(json).note
                readonly property bool oneRow: chatHomeCard.size === "s" || !chatPreview.modelData
                width: parent.width
                height: oneRow ? 24 : 36
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: chatPreviewTitle.text
                Accessible.description: chatPreviewCaption.text
                Accessible.onPressAction: AppController.currentPage = "chat"
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        AppController.currentPage = "chat"
                        event.accepted = true
                    }
                }
                Rectangle {
                    anchors.fill: parent
                    anchors.margins: -4
                    radius: Theme.radiusSm
                    color: chatPreviewHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                    border.width: Theme.focusVisible(chatPreview) ? 2 : 0
                    border.color: Theme.primary
                }
                Icon {
                    id: chatPreviewIcon
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    // A file, photo or recording: what was sent.
                    name: chatPreview.modelData && chatPreview.modelData.kind !== "note" ? Icons.attach : Icons.messages
                    color: Theme.primary
                }
                Column {
                    anchors.left: chatPreviewIcon.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 1
                    Txt {
                        id: chatPreviewTitle
                        width: parent.width
                        role: "bodySmall"
                        weight: 600
                        elide: Text.ElideRight
                        maximumLineCount: 1
                        text: chatPreview.modelData
                            ? (chatHomeCard.size === "s"
                                ? (chatPreview.modelData.incoming
                                    ? qsTranslate("HomePage", "%1 · %2").arg(home.name).arg(chatPreview.modelData.text.trim().split("\n")[0])
                                    : qsTranslate("HomePage", "You · %1").arg(chatPreview.modelData.text.trim().split("\n")[0]))
                                : chatPreview.modelData.text.trim().split("\n")[0])
                            : qsTranslate("HomePage", "Write a note to %1").arg(home.name)
                    }
                    Txt {
                        id: chatPreviewCaption
                        width: parent.width
                        visible: !chatPreview.oneRow
                        role: "caption"
                        muted: true
                        elide: Text.ElideRight
                        text: !chatPreview.modelData ? ""
                            : chatPreview.modelData.incoming
                                ? qsTranslate("HomePage", "From %1 · %2").arg(home.name).arg(page.relativeTime(chatPreview.modelData.timestamp))
                                : qsTranslate("HomePage", "You · %1").arg(page.relativeTime(chatPreview.modelData.timestamp))
                    }
                }
                HoverHandler { id: chatPreviewHover; cursorShape: Theme.controlCursor }
                TapHandler { onTapped: AppController.currentPage = "chat" }
            }
        }
    }
}
