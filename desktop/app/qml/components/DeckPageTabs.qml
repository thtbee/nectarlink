// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The Deck's page tabs, with new, rename and delete page.
Item {
    required property Item page
    required property Sheet pageNameSheet

    width: parent.width
    height: 38

    Row {
        id: pageTabsRow
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        spacing: 8

        Repeater {
            model: page.pagesList
            delegate: Chip {
                required property var modelData
                required property int index
                interactive: true
                raised: true
                verbatim: true
                selected: index === page.currentPageIndex
                text: "%1 (%2)".arg(modelData.name).arg((modelData.tiles || []).length)
                onClicked: page.currentPageIndex = index
            }
        }

        Button {
            visible: page.pagesList.length < 8
            variant: "tonal"
            size: "sm"
            iconPath: Icons.plus
            text: qsTranslate("DeckPage", "New page")
            onClicked: {
                pageNameSheet.isNew = true
                pageNameSheet.pageNameInput.text = qsTranslate("DeckPage", "Page %1").arg(page.pagesList.length + 1)
                pageNameSheet.open()
            }
        }
    }

    Row {
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: 8

        Button {
            variant: "text"
            size: "sm"
            iconPath: Icons.edit
            text: qsTranslate("DeckPage", "Rename page")
            onClicked: {
                pageNameSheet.isNew = false
                pageNameSheet.pageNameInput.text = page.currentPage.name
                pageNameSheet.open()
            }
        }
        Button {
            visible: page.pagesList.length > 1
            variant: "text"
            size: "sm"
            iconPath: Icons.trash
            text: qsTranslate("DeckPage", "Delete page")
            onClicked: DeckController.removePage(page.currentPage.id)
        }
    }
}
