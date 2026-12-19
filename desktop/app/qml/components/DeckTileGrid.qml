// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The tiles of the Deck's open page, to edit and drag into order, and the add tile.
Grid {
    id: tileGrid
    required property Item page

    width: parent.width
    columns: width >= 760 ? 4 : 3
    spacing: 12

    readonly property real cellWidth: (width - spacing * (columns - 1)) / columns

    Repeater {
        model: page.currentTiles
        delegate: Item {
            id: tileSlot
            required property var modelData
            required property int index

            width: tileGrid.cellWidth
            height: 112
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: modelData.label
            Accessible.onPressAction: page.openEditTile(modelData)
            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                    page.openEditTile(modelData)
                    event.accepted = true
                }
            }

            readonly property bool isBeingDragged: page.draggedTileIndex === index
            readonly property bool isDropTarget: page.draggedTileIndex >= 0 && page.dropTargetIndex === index
            readonly property var live: page.tileStates[modelData.id] || {}
            readonly property bool highlighted: page.isTileHighlighted(modelData.kind, !!live.on)

            Rectangle {
                id: tileCard
                anchors.fill: parent
                radius: Theme.radiusMd
                color: Theme.graphite
                    ? (tileHover.hovered ? Theme.surfaceContainer : "transparent")
                    : (tileHover.hovered ? Theme.surfaceContainerHigh : Theme.tileColor)
                border.width: isBeingDragged || isDropTarget || Theme.focusVisible(tileSlot) ? 2 : (Theme.graphite ? 1 : 0)
                border.color: isBeingDragged || isDropTarget || Theme.focusVisible(tileSlot)
                    ? Theme.primary
                    : (tileSlot.highlighted ? Theme.surfaceContent : Theme.outlineVariant)
                scale: isBeingDragged ? Theme.pressScale : 1.0
                Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
                Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

                // Top row: Icon badge + live status pill + quick test button
                Item {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 14
                    height: 34

                    DeckBadge {
                        id: iconBadge
                        anchors.left: parent.left
                        width: 34; height: 34
                        color: tileSlot.highlighted
                            ? Theme.primaryContainer
                            : (Theme.graphite ? Theme.surfaceContainerHigh : Theme.secondaryContainer)
                        imageUrl: tileSlot.modelData.imageUrl || ""
                        iconPath: page.iconPathFor(tileSlot.modelData.icon, tileSlot.modelData.kind, !!tileSlot.live.on)
                        iconColor: tileSlot.highlighted
                            ? Theme.primaryContainerContent
                            : (Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent)
                    }

                    // Live status pill (e.g. "74%", "Muted", "Playing", "Live")
                    Rectangle {
                        visible: statusLabel.text.length > 0 && (!page.onMac || testBtn.visible)
                        anchors.left: iconBadge.right
                        anchors.leftMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                        height: 22
                        width: statusLabel.implicitWidth + 12
                        radius: 11
                        color: tileSlot.highlighted ? Theme.primaryContainer : Theme.surfaceContainerHigh
                        Txt {
                            id: statusLabel
                            anchors.centerIn: parent
                            text: tileSlot.live.status || ""
                            role: "mono"
                            size: 11
                            color: tileSlot.highlighted ? Theme.primaryContainerContent : Theme.surfaceContentVariant
                        }
                    }

                    // Quick "Test" button in top-right corner
                    Rectangle {
                        id: testBtn
                        visible: page.canTest(tileSlot.modelData)
                        enabled: visible
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        width: 28; height: 28
                        radius: 14
                        activeFocusOnTab: true
                        color: testHover.hovered ? Theme.surfaceContainerHighest : "transparent"
                        border.width: Theme.focusVisible(testBtn) ? 2 : 0
                        border.color: Theme.primary
                        opacity: tileHover.hovered || testHover.hovered || testBtn.activeFocus ? 1 : 0.55
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTranslate("DeckPage", "Test %1").arg(tileSlot.modelData.label)
                        Accessible.onPressAction: DeckController.testTile(tileSlot.modelData.id)
                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                DeckController.testTile(tileSlot.modelData.id)
                                event.accepted = true
                            }
                        }

                        Icon {
                            anchors.centerIn: parent
                            size: 16
                            name: Icons.play
                            filled: true
                            color: Theme.surfaceContentVariant
                        }
                        HoverHandler { id: testHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: DeckController.testTile(tileSlot.modelData.id)
                        }
                    }
                }

                // Bottom labels: Tile label + action subtitle
                Column {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    anchors.margins: 14
                    spacing: 2

                    Txt {
                        width: parent.width
                        text: tileSlot.modelData.label
                        role: "body"
                        weight: Font.DemiBold
                        elide: Text.ElideRight
                        color: Theme.surfaceContent
                    }
                    Txt {
                        visible: (tileSlot.modelData.subtitle || "").length > 0 && (!page.onMac || testBtn.visible)
                        width: parent.width
                        text: tileSlot.modelData.subtitle || ""
                        role: "bodySmall"
                        size: 11
                        elide: Text.ElideRight
                        muted: true
                    }
                }

                HoverHandler { id: tileHover; cursorShape: Qt.PointingHandCursor }

                // Drag-to-reorder and click-to-edit
                MouseArea {
                    anchors.fill: parent
                    anchors.rightMargin: 36 // Leave top-right test button clickable
                    acceptedButtons: Qt.LeftButton
                    pressAndHoldInterval: 180
                    property point pressPos: Qt.point(0, 0)
                    property bool dragging: false

                    onPressed: (mouse) => {
                        pressPos = Qt.point(mouse.x, mouse.y)
                        dragging = false
                    }
                    onPositionChanged: (mouse) => {
                        if (!pressed) return
                        const dx = mouse.x - pressPos.x
                        const dy = mouse.y - pressPos.y
                        if (!dragging && (dx * dx + dy * dy > 64)) {
                            dragging = true
                            page.draggedTileIndex = tileSlot.index
                        }
                        if (dragging) {
                            const inGrid = tileSlot.mapToItem(tileGrid, mouse.x, mouse.y)
                            const col = Math.floor(inGrid.x / (tileGrid.cellWidth + tileGrid.spacing))
                            const row = Math.floor(inGrid.y / (tileSlot.height + tileGrid.spacing))
                            const targetIdx = row * tileGrid.columns + col
                            const inside = col >= 0 && col < tileGrid.columns && row >= 0
                                && targetIdx < page.currentTiles.length
                            page.dropTargetIndex = inside && targetIdx !== tileSlot.index ? targetIdx : -1
                        }
                    }
                    onReleased: {
                        const wasDragging = dragging
                        const from = tileSlot.index
                        const to = page.dropTargetIndex
                        const pageId = page.currentPage.id
                        // Cleared first: moving the tile rebuilds the tiles, and
                        // this one (and its view of the page) goes with them.
                        dragging = false
                        page.draggedTileIndex = -1
                        page.dropTargetIndex = -1
                        if (!wasDragging) {
                            page.openEditTile(tileSlot.modelData)
                        } else if (to >= 0) {
                            // Takes the tile out and puts it back in at the target,
                            // so the tiles in between shift over by one.
                            DeckController.moveTile(pageId, from, to)
                        }
                    }
                    onCanceled: {
                        dragging = false
                        page.draggedTileIndex = -1
                        page.dropTargetIndex = -1
                    }
                }
            }
        }
    }

    // Add-tile card at the end of the grid
    Rectangle {
        visible: page.currentTiles.length < 24
        width: tileGrid.cellWidth
        height: 112
        radius: Theme.radiusMd
        color: addHover.hovered ? Theme.surfaceContainerHigh : "transparent"
        border.width: Theme.focusVisible(addTileBtn) ? 2 : 1
        border.color: Theme.focusVisible(addTileBtn) ? Theme.primary : Theme.outlineVariant
        id: addTileBtn
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTranslate("DeckPage", "Add tile")
        Accessible.onPressAction: page.openAddTile()
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                page.openAddTile()
                event.accepted = true
            }
        }

        Column {
            anchors.centerIn: parent
            spacing: 6
            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                size: Theme.iconLg
                name: Icons.plus
                color: Theme.surfaceContentVariant
            }
            Txt {
                anchors.horizontalCenter: parent.horizontalCenter
                text: qsTranslate("DeckPage", "Add tile")
                role: "bodySmall"
                muted: true
            }
        }
        HoverHandler { id: addHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: page.openAddTile() }
    }
}
