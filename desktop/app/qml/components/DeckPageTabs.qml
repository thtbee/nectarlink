// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Deck's page tabs, with new page, and rename and delete behind the dots.
// More tabs than fit scroll sideways, and the open page's stays in view.
Item {
    id: tabs
    required property Item page
    required property Sheet pageNameSheet

    width: parent.width
    height: 38

    function newPage() {
        pageNameSheet.isNew = true
        pageNameSheet.pageNameInput.text = qsTranslate("DeckPage", "Page %1").arg(page.pagesList.length + 1)
        pageNameSheet.open()
    }
    function openMenu(fromKeyboard) {
        const entries = [{ key: "rename", label: qsTranslate("DeckPage", "Rename page"), icon: Icons.edit }]
        if (page.pagesList.length > 1)
            entries.push({ key: "delete", label: qsTranslate("DeckPage", "Delete page"), icon: Icons.trash, danger: true })
        pageMenu.openAt(moreButton, 0, moreButton.height + 4, entries, fromKeyboard)
    }
    function run(key) {
        if (key === "rename") {
            pageNameSheet.isNew = false
            pageNameSheet.pageNameInput.text = page.currentPage.name
            pageNameSheet.open()
        } else if (page.currentTiles.length > 0) {
            const target = page.currentPage
            deleteSheet.ask(qsTranslate("DeckPage", "Delete “%1”?").arg(target.name),
                            target.tiles.length === 1
                                ? qsTranslate("DeckPage", "Its tile is deleted too, here and on your phones.")
                                : qsTranslate("DeckPage", "Its %n tiles are deleted too, here and on your phones.", "", target.tiles.length),
                            () => DeckController.removePage(target.id),
                            qsTranslate("DeckPage", "Delete page"))
        } else {
            DeckController.removePage(page.currentPage.id)
        }
    }

    Flickable {
        id: strip
        objectName: "deckTabs"
        anchors.left: parent.left
        anchors.right: moreButton.left
        anchors.rightMargin: 8
        height: parent.height
        contentWidth: Math.max(width, tabsRow.width)
        boundsBehavior: Flickable.StopAtBounds
        flickableDirection: Flickable.HorizontalFlick
        clip: true

        function reveal(index) {
            const tab = tabRepeater.itemAt(index)
            if (!tab)
                return
            const x = tab.mapToItem(contentItem, 0, 0).x
            contentX = Math.max(0, Math.min(contentWidth - width, Math.max(x + tab.width - width, Math.min(contentX, x))))
        }
        onContentWidthChanged: Qt.callLater(reveal, page.currentPageIndex)
        onWidthChanged: Qt.callLater(reveal, page.currentPageIndex)

        // A mouse wheel only turns up and down: here it goes along the tabs.
        WheelHandler {
            target: null
            enabled: strip.contentWidth > strip.width
            onWheel: (event) => {
                const turn = event.angleDelta.y !== 0 ? event.angleDelta.y : event.angleDelta.x
                strip.contentX = Math.max(0, Math.min(strip.contentWidth - strip.width, strip.contentX - turn / 2))
            }
        }

        Row {
            id: tabsRow
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8

            Repeater {
                id: tabRepeater
                model: page.pagesList
                delegate: Chip {
                    required property var modelData
                    required property int index
                    interactive: true
                    raised: true
                    verbatim: true
                    selected: index === page.currentPageIndex
                    width: Math.min(implicitWidth, 160)
                    text: "%1 (%2)".arg(modelData.name).arg((modelData.tiles || []).length)
                    onClicked: page.currentPageIndex = index
                    onActiveFocusChanged: if (activeFocus) strip.reveal(index)
                }
            }

            Button {
                visible: page.pagesList.length < 8
                variant: "tonal"
                size: "sm"
                iconPath: Icons.plus
                text: qsTranslate("DeckPage", "New page")
                onClicked: tabs.newPage()
            }
        }
    }
    Connections {
        target: tabs.page
        function onCurrentPageIndexChanged() { Qt.callLater(strip.reveal, tabs.page.currentPageIndex) }
    }

    IconButton {
        id: moreButton
        objectName: "deckPageMenu"
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        iconPath: Icons.more
        label: qsTranslate("DeckPage", "Rename or delete this page")
        onClicked: tabs.openMenu(Theme.focusVisible(moreButton))
    }

    ContextMenu {
        id: pageMenu
        parent: tabs.page
        onChosen: (key) => tabs.run(key)
    }

    ConfirmSheet {
        id: deleteSheet
        objectName: "deckDeletePage"
        parent: tabs.page
    }
}
