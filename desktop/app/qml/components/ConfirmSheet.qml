// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before something is deleted for good: `ask(title, detail, action)`
// opens it, and its red button runs `action`.
Sheet {
    id: sheet
    property string title
    property string detail
    property var action: null
    property string confirmText
    // `confirm` names the button ("Clear" when left out).
    function ask(title, detail, action, confirm) {
        sheet.title = title
        sheet.detail = detail
        sheet.action = action
        sheet.confirmText = confirm || ""
        open()
    }

    cardWidth: 420
    Column {
        width: parent.width
        spacing: 16
        Txt {
            width: parent.width
            text: sheet.title
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            width: parent.width
            visible: sheet.detail.length > 0
            text: sheet.detail
            muted: true
            wrapMode: Text.WordWrap
        }
        Row {
            anchors.right: parent.right
            spacing: 10
            Button { variant: "text"; text: qsTranslate("SettingsPage", "Cancel"); onClicked: sheet.close() }
            Button {
                objectName: "confirmAction"
                variant: "danger"
                iconPath: Icons.trash
                text: sheet.confirmText.length > 0 ? sheet.confirmText : qsTranslate("SettingsPage", "Clear")
                onClicked: {
                    if (sheet.action)
                        sheet.action()
                    sheet.close()
                }
            }
        }
    }
}
