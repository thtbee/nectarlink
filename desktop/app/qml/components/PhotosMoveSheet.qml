// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before Photos moves the chosen photos to another folder.
Sheet {
    id: moveSheet
    required property Item page

    property var ids: []
    property string phone: ""
    property string folder: ""
    // Quarter turns the viewer shows it with: the copy keeps them, as Save's does.
    property int turns: 0

    function ask(items) {
        ids = items.slice()
        phone = page.deviceId
        turns = page.viewerRotationTurns(ids)
        folder = Photos.saveFolder
        open()
    }

    Column {
        width: parent.width
        spacing: 14
        Txt { text: qsTranslate("PhotosPage", "Move"); role: "headline" }
        Txt {
            width: parent.width
            wrapMode: Text.Wrap
            role: "body"
            muted: true
            text: moveSheet.ids.length === 1
                ? qsTranslate("PhotosPage", "Save the selected item to %1, then move the original to the phone's trash.")
                    .arg(moveSheet.folder)
                : qsTranslate("PhotosPage", "Save %n selected items to %1, then move the originals to the phone's trash.", "", moveSheet.ids.length)
                    .arg(moveSheet.folder)
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button { variant: "text"; text: qsTranslate("PhotosPage", "Cancel"); onClicked: moveSheet.close() }
            Button {
                text: qsTranslate("PhotosPage", "Move")
                enabled: page.canTransfer
                    && page.deviceId === moveSheet.phone && Photos.saveFolder === moveSheet.folder
                onClicked: {
                    if (Photos.moveItems(moveSheet.ids, moveSheet.phone, moveSheet.turns) && page.viewerIndex < 0)
                        page.clearSelection()
                    moveSheet.close()
                }
            }
        }
    }
}
