// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The tiles of the Deck's open page, and the add tile. A click runs a tile, as
// on the phone; the pencil and the menu edit it, and dragging moves it.
Grid {
    id: tileGrid
    required property Item page

    // Another page comes from its side; on the same one, tiles make room.
    SyncModel { id: tileModel }
    property string shownPage: ""
    property int shownIndex: 0
    function follow() {
        const open = page.currentPage
        const other = shownPage !== open.id
        const at = page.pagesList.findIndex(p => p.id === open.id)
        const way = !other || shownPage.length === 0 ? 0 : at >= shownIndex ? 1 : -1
        if (other)
            glides.moves = false
        tileModel.sync(page.currentTiles)
        glides.moves = true
        shownPage = open.id
        shownIndex = at
        if (way !== 0)
            turn.come((Qt.application.layoutDirection === Qt.RightToLeft ? -way : way) * Theme.pageTravel, 0)
    }
    Connections {
        target: tileGrid.page
        function onCurrentTilesChanged() { tileGrid.follow() }
    }
    Component.onCompleted: follow()
    Glide { id: turn; objectName: "deckTurn" }
    Glides { id: glides; objectName: "deckGlides" }

    width: parent.width
    columns: width >= 760 ? 4 : 3
    spacing: 12

    readonly property real cellWidth: (width - spacing * (columns - 1)) / columns
    // The icon row, its name and its action with their margins: bigger text
    // needs more room than the design height.
    readonly property real cellHeight: Math.max(112, Math.ceil(70 + 38 * Theme.textScale))

    Repeater {
        model: tileModel
        delegate: Item {
            id: tileSlot
            required property string json
            readonly property var modelData: JSON.parse(json)
            required property int index

            width: tileGrid.cellWidth
            height: tileGrid.cellHeight
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            objectName: "deckTile_" + modelData.id
            readonly property string name: page.shownName(modelData.kind, modelData.label)
            readonly property bool runs: page.canTest(modelData)
            Accessible.name: runs ? qsTranslate("DeckPage", "Run %1").arg(name) : qsTranslate("DeckPage", "Edit %1").arg(name)
            Accessible.description: live.status || ""
            Accessible.onPressAction: page.runTile(modelData)
            Keys.onPressed: (event) => {
                if (event.isAutoRepeat)
                    return
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                    page.runTile(modelData)
                    event.accepted = true
                } else if (event.key === Qt.Key_F2) {
                    page.openEditTile(modelData)
                    event.accepted = true
                } else if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
                    page.openTileMenu(modelData, tileSlot, 12, 40, true)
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
                    : Theme.pageFill(Theme.tileColor)
                border.width: isBeingDragged || isDropTarget || Theme.focusVisible(tileSlot) ? 2 : (Theme.graphite ? 1 : 0)
                border.color: isBeingDragged || isDropTarget || Theme.focusVisible(tileSlot)
                    ? Theme.primary
                    : (tileSlot.highlighted ? Theme.surfaceContent : Theme.outlineVariant)
                scale: isBeingDragged || tilePress.pressed ? Theme.pressScale : 1.0
                Lively on scale {}
                Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

                // Under the pointer, and pressed.
                Rectangle {
                    anchors.fill: parent
                    radius: parent.radius
                    color: Theme.surfaceContent
                    opacity: tilePress.pressed ? 0.08 : (tileHover.hovered && !Theme.graphite ? 0.04 : 0)
                    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
                }

                // Top row: Icon badge + live status pill + the pencil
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
                        visible: statusLabel.text.length > 0 && (!page.onMac || tileSlot.runs)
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
                            role: "caption"
                            font.features: ({ "tnum": 1 })
                            size: 11
                            color: tileSlot.highlighted ? Theme.primaryContainerContent : Theme.surfaceContentVariant
                        }
                    }

                    // Above the tile's own press and drag.
                    IconButton {
                        id: editButton
                        objectName: "deckEdit"
                        z: 2
                        compact: true
                        anchors.right: parent.right
                        anchors.rightMargin: -4
                        anchors.verticalCenter: parent.verticalCenter
                        iconPath: Icons.edit
                        iconSize: Theme.iconXs
                        label: qsTranslate("DeckPage", "Edit %1").arg(tileSlot.name)
                        opacity: tileHover.hovered || editButton.activeFocus || tileSlot.activeFocus ? 1 : 0.45
                        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
                        onClicked: page.openEditTile(tileSlot.modelData)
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
                        text: tileSlot.name
                        role: "body"
                        weight: Font.DemiBold
                        elide: Text.ElideRight
                        color: Theme.surfaceContent
                    }
                    Txt {
                        visible: (tileSlot.modelData.subtitle || "").length > 0 && (!page.onMac || tileSlot.runs)
                        width: parent.width
                        text: tileSlot.modelData.subtitle || ""
                        role: "bodySmall"
                        size: 11
                        elide: Text.ElideRight
                        muted: true
                    }
                }

                HoverHandler { id: tileHover; cursorShape: Qt.PointingHandCursor }

                // Click to run, drag to reorder, right-click for the menu.
                // Under the top row, whose pencil takes its own clicks.
                MouseArea {
                    id: tilePress
                    anchors.fill: parent
                    z: -1
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    property point pressPos: Qt.point(0, 0)
                    property bool dragging: false

                    onPressed: (mouse) => {
                        pressPos = Qt.point(mouse.x, mouse.y)
                        dragging = false
                    }
                    onPositionChanged: (mouse) => {
                        if (!(pressedButtons & Qt.LeftButton)) return
                        const dx = mouse.x - pressPos.x
                        const dy = mouse.y - pressPos.y
                        if (!dragging && (dx * dx + dy * dy > 64)) {
                            dragging = true
                            page.draggedTileIndex = tileSlot.index
                        }
                        if (dragging) {
                            const inGrid = tileSlot.mapToItem(tileGrid, mouse.x, mouse.y)
                            // The first column is on the right in a right-to-left language.
                            const fromStart = tileGrid.LayoutMirroring.enabled ? tileGrid.width - inGrid.x : inGrid.x
                            const col = Math.floor(fromStart / (tileGrid.cellWidth + tileGrid.spacing))
                            const row = Math.floor(inGrid.y / (tileSlot.height + tileGrid.spacing))
                            const targetIdx = row * tileGrid.columns + col
                            const inside = col >= 0 && col < tileGrid.columns && row >= 0
                                && targetIdx < page.currentTiles.length
                            page.dropTargetIndex = inside && targetIdx !== tileSlot.index ? targetIdx : -1
                        }
                    }
                    onReleased: (mouse) => {
                        if (mouse.button === Qt.RightButton) {
                            page.openTileMenu(tileSlot.modelData, tileSlot, mouse.x, mouse.y, false)
                            return
                        }
                        const wasDragging = dragging
                        const from = tileSlot.index
                        const to = page.dropTargetIndex
                        const pageId = page.currentPage.id
                        // Cleared first: the move changes this tile's place.
                        dragging = false
                        page.draggedTileIndex = -1
                        page.dropTargetIndex = -1
                        if (!wasDragging) {
                            // Let go outside it: not a click.
                            if (tilePress.containsMouse)
                                page.runTile(tileSlot.modelData)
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
        height: tileGrid.cellHeight
        radius: Theme.radiusMd
        color: addHover.hovered ? Theme.pageFill(Theme.surfaceContainerHigh) : "transparent"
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
