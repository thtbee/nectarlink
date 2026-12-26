// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before Photos deletes the chosen photos.
Sheet {
    id: deleteSheet
    required property Item page

    property var ids: []
    property string phone: ""
    Column {
        width: parent.width
        spacing: 14
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            text: qsTranslate("PhotosPage", "Move to the phone's trash?")
            role: "headline"
        }
        Txt {
            width: parent.width
            wrapMode: Text.Wrap
            text: deleteSheet.ids.length === 1
                ? qsTranslate("PhotosPage", "Move the selected item to the phone's trash.")
                : qsTranslate("PhotosPage", "Move %n selected items to the phone's trash.", "", deleteSheet.ids.length)
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button { variant: "text"; text: qsTranslate("PhotosPage", "Cancel"); onClicked: deleteSheet.close() }
            Button {
                variant: "danger"
                text: qsTranslate("PhotosPage", "Delete")
                enabled: deleteSheet.phone === page.deviceId && page.canTransfer
                onClicked: {
                    Photos.deleteItems(deleteSheet.ids)
                    // From the viewer, it's the photo shown: the selection stays.
                    if (page.viewerIndex < 0)
                        page.clearSelection()
                    deleteSheet.close()
                }
            }
        }
    }
}
