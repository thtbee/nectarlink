// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The sheet to name a new Deck page or rename one.
Sheet {
    id: pageNameSheet
    required property Item page

    property alias pageNameInput: pageNameInput
    property bool isNew: true
    cardWidth: 380

    function submitPageName() {
        const trimmed = pageNameInput.text.trim()
        if (trimmed.length === 0) return
        if (pageNameSheet.isNew) {
            DeckController.addPage(trimmed)
            page.currentPageIndex = page.pagesList.length - 1
        } else {
            DeckController.renamePage(page.currentPage.id, trimmed)
        }
        pageNameSheet.close()
    }

    Column {
        width: parent.width
        spacing: 14

        Txt {
            text: pageNameSheet.isNew ? qsTranslate("DeckPage", "New page") : qsTranslate("DeckPage", "Rename page")
            role: "headline"
        }

        Rectangle {
            width: parent.width
            height: 38
            radius: Theme.radiusSm
            color: Theme.surfaceContainerHigh
            border.width: pageNameInput.activeFocus ? 2 : 1
            border.color: pageNameInput.activeFocus ? Theme.primary : Theme.outlineVariant

            Field {
                id: pageNameInput
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                verticalAlignment: TextInput.AlignVCenter
                clip: true
                color: Theme.surfaceContent
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.primaryContainerContent
                font.family: Theme.fontUi
                font.variableAxes: Theme.fieldAxes
                font.pixelSize: Theme.textPx(14)
                renderType: Theme.textRenderType
                Accessible.name: qsTranslate("DeckPage", "Page name")
                Keys.onReturnPressed: pageNameSheet.submitPageName()
                Keys.onEnterPressed: pageNameSheet.submitPageName()
            }
        }

        Row {
            anchors.right: parent.right
            spacing: 8
            Button { variant: "text"; text: qsTranslate("DeckPage", "Cancel"); onClicked: pageNameSheet.close() }
            Button {
                variant: "fill"
                text: pageNameSheet.isNew ? qsTranslate("DeckPage", "Create") : qsTranslate("DeckPage", "Save")
                onClicked: pageNameSheet.submitPageName()
            }
        }
    }
}
