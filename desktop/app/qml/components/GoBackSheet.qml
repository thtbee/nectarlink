// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before NectarLink goes back to the version before, and says what that
// leaves out.
Sheet {
    id: sheet
    // "everything", "copy" or "nothing" (Updater.goBackAsked).
    property string keeps: "everything"
    readonly property bool can: keeps !== "nothing"

    cardWidth: 420
    Column {
        width: parent.width
        spacing: 16
        Txt {
            width: parent.width
            text: sheet.can ? qsTr("Go back to %1?").arg(Updater.goBackTo)
                            : qsTr("Can't go back to %1").arg(Updater.goBackTo)
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            objectName: "goBackDetail"
            width: parent.width
            muted: true
            wrapMode: Text.WordWrap
            text: sheet.keeps === "everything"
                  ? qsTr("Your data stays as it is. NectarLink reopens by itself.")
                  : sheet.keeps === "copy"
                  ? qsTr("The older version can't read your current data and uses its copy from before the update. Devices and history from since then will be missing, and so will chats from your phone's apps. Unsent items are paused.")
                  : qsTr("The older version can't read your current data, and has no copy from before the update.")
        }
        Row {
            anchors.right: parent.right
            spacing: 10
            Button {
                variant: "text"
                text: sheet.can ? qsTr("Cancel") : qsTr("OK")
                onClicked: sheet.close()
            }
            Button {
                objectName: "goBackConfirm"
                visible: sheet.can
                variant: "fill"
                text: qsTr("Go back")
                onClicked: {
                    sheet.close()
                    Updater.goBack()
                }
            }
        }
    }
}
