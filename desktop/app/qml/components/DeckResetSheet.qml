// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before the Deck goes back to its default pages and tiles.
Sheet {
    id: resetConfirmSheet
    required property Item page

    cardWidth: 400
    Column {
        width: parent.width
        spacing: 14
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            text: qsTranslate("DeckPage", "Reset Deck to defaults?")
            role: "headline"
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            text: qsTranslate("DeckPage", "This replaces your custom pages and tiles with the default 11-tile Deck.")
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button { variant: "text"; text: qsTranslate("DeckPage", "Cancel"); onClicked: resetConfirmSheet.close() }
            Button {
                variant: "danger"
                text: qsTranslate("DeckPage", "Reset")
                onClicked: {
                    DeckController.resetDefault()
                    page.currentPageIndex = 0
                    resetConfirmSheet.close()
                }
            }
        }
    }
}
