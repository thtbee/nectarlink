// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before Messages deletes conversations or messages: on this PC only,
// or on the phone too.
Sheet {
    id: deleteSheet
    required property Item page

    objectName: "deleteSheet"
    cardWidth: 420
    readonly property int count: page.pendingDelete.ids.length
    readonly property bool threads: page.pendingDelete.kind === "threads"
    // Chats read from notifications aren't on the phone's messages.
    readonly property bool phoneToo: Messages.phoneCanDelete
        && (threads ? page.pendingDelete.ids.some(id => id.indexOf("chat:") !== 0) : !Messages.currentIsChat)
    Column {
        width: parent.width
        spacing: 14
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            role: "headline"
            text: deleteSheet.threads
                ? (deleteSheet.count === 1 ? qsTranslate("MessagesPage", "Delete this conversation?")
                                           : qsTranslate("MessagesPage", "Delete %n conversations?", "", deleteSheet.count))
                : deleteSheet.count === 1 ? qsTranslate("MessagesPage", "Delete this message?")
                : qsTranslate("MessagesPage", "Delete %n messages?", "", deleteSheet.count)
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            // With two choices, each says it under its button.
            visible: !deleteSheet.phoneToo
            text: deleteSheet.count > 1 ? qsTranslate("MessagesPage", "Removes them from this PC. They stay on your phone.")
                : qsTranslate("MessagesPage", "Removes it from this PC. It stays on your phone.")
        }
        // The phone can delete too: two clear choices.
        Column {
            visible: deleteSheet.phoneToo
            width: parent.width
            spacing: 6
            Button {
                objectName: "confirmDeleteOnPhone"
                width: parent.width
                variant: "danger"
                text: qsTranslate("MessagesPage", "Delete here and on the phone")
                iconPath: Icons.trash
                onClicked: page.confirmDelete(true)
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: qsTranslate("MessagesPage", "Also deletes it from your phone's messages. This can't be undone.")
            }
            Item { width: 1; height: 6 }
            Button {
                objectName: "confirmDeleteHere"
                width: parent.width
                variant: "tonal"
                text: qsTranslate("MessagesPage", "Remove from this PC only")
                onClicked: page.confirmDelete(false)
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: qsTranslate("MessagesPage", "It stays on your phone.")
            }
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                objectName: "cancelDelete"
                variant: "text"
                text: qsTranslate("MessagesPage", "Cancel")
                onClicked: deleteSheet.close()
            }
            Button {
                objectName: "confirmDelete"
                visible: !deleteSheet.phoneToo
                text: qsTranslate("MessagesPage", "Delete")
                iconPath: Icons.trash
                onClicked: page.confirmDelete(false)
            }
        }
    }
}
