// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home's "What's new" card for returning or upgraded users: the features guide.
Card {
    id: card
    required property Item page

    color: Theme.homeCardColor

    visible: Preferences.walkthroughCompleted && !Preferences.whatsNewDismissed && !page.editing
    padding: 16
    Item {
        width: parent.width
        height: Math.max(whatsNewTextCol.implicitHeight, whatsNewBtnRow.implicitHeight)
        Column {
            id: whatsNewTextCol
            anchors.left: parent.left
            anchors.right: whatsNewBtnRow.left
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
            Txt {
                width: parent.width
                role: "title"
                text: qsTranslate("HomePage", "New: Features guide")
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                text: qsTranslate("HomePage", "See what each feature needs and where to find it.")
                wrapMode: Text.WordWrap
            }
        }
        Row {
            id: whatsNewBtnRow
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Button {
                variant: "text"
                size: "sm"
                text: qsTranslate("HomePage", "Dismiss")
                onClicked: page.leaveCard(card, () => { Preferences.whatsNewDismissed = true })
            }
            Button {
                variant: "tonal"
                size: "sm"
                iconPath: Icons.book
                text: qsTranslate("HomePage", "Open features guide")
                onClicked: {
                    Preferences.whatsNewDismissed = true
                    AppController.currentPage = "guide"
                }
            }
        }
    }
}
