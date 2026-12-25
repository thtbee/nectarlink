// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before the Shelf clears the clipboard history.
Sheet {
    id: clearSheet

    // Pinned clips stay unless this is ticked (#1303).
    property bool removePinned: false
    Column {
        width: parent.width
        spacing: 12
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            text: qsTranslate("ShelfWindow", "Clear all clipboard history?")
            role: "headline"
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            text: clearSheet.removePinned
                ? qsTranslate("ShelfWindow", "Deletes all the clips kept on this PC, pinned ones too. What's on the clipboard now and received files stay.")
                : qsTranslate("ShelfWindow", "Deletes the clips kept on this PC. Pinned clips, what's on the clipboard now and received files stay.")
        }
        Chip {
            objectName: "shelfClearRemovePinned"
            interactive: true
            iconPath: clearSheet.removePinned ? Icons.check : ""
            text: qsTranslate("ShelfWindow", "Also remove pinned clips")
            selected: clearSheet.removePinned
            onClicked: clearSheet.removePinned = !clearSheet.removePinned
            Accessible.role: Accessible.CheckBox
            Accessible.checkable: true
            Accessible.checked: selected
        }
        Row {
            anchors.right: parent.right
            spacing: 6
            Button { text: qsTranslate("HomePage", "Cancel"); variant: "text"; onClicked: clearSheet.close() }
            // The title says what; a longer name doesn't fit beside Cancel in every language.
            Button {
                variant: "danger"
                iconPath: Icons.trash
                text: qsTranslate("SettingsPage", "Clear")
                onClicked: {
                    if (clearSheet.removePinned)
                        ClipboardOverlays.clearClipboardHistory()
                    else
                        ClipboardOverlays.clearUnpinnedClipboardHistory()
                    clearSheet.close()
                }
            }
        }
    }
}
