// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Now playing's buttons for this PC's players, to pick one or drag them into order.
Item {
    required property Item card

    width: parent.width
    height: chipFlow.height
    visible: card.isLocalPc && card.pcPlayers.length > 1 && !card.listView

    Flow {
        id: chipFlow
        width: parent.width
        spacing: 6

        // Where a dragged button would land: its place among the others,
        // counted in reading order from the pointer at (px, py).
        function dropIndex(dragged, px, py) {
            let before = 0
            for (let i = 0; i < chipRepeater.count; i++) {
                const other = chipRepeater.itemAt(i)
                if (!other || other === dragged)
                    continue
                const rowAbove = other.y + other.height <= py
                const sameRow = py >= other.y && py < other.y + other.height
                // Reading order runs right to left when mirrored.
                const centre = other.x + other.width / 2
                if (rowAbove || (sameRow && (LayoutMirroring.enabled ? centre > px : centre < px)))
                    before++
            }
            return before
        }

        Repeater {
            id: chipRepeater
            model: card.isLocalPc && card.pcPlayers.length > 1 && !card.listView ? card.pcPlayers : []
            delegate: Rectangle {
                id: playerChip
                required property var modelData
                required property int index
                readonly property bool current: modelData.id === card.playerId
                readonly property string name: modelData.app && modelData.app.length > 0 ? modelData.app : qsTranslate("NowPlaying", "Now playing")
                height: 24
                width: Math.min(card.width, chipRow.implicitWidth + 20)
                radius: 12
                color: current ? Theme.primary
                    : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, chipHover.hovered ? 0.14 : 0.08)
                border.width: Theme.focusVisible(playerChip) ? 2 : 0
                border.color: Theme.primary
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: name
                Accessible.checkable: true
                Accessible.checked: current
                Accessible.description: card.arrangePlayers ? qsTranslate("NowPlaying", "Drag it, or press Ctrl and an arrow key, to move it.") : ""
                Accessible.onPressAction: card.playerSelected(modelData.id)
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        card.playerSelected(modelData.id)
                        event.accepted = true
                    } else if (card.arrangePlayers && (event.modifiers & Qt.ControlModifier)
                               && (event.key === Qt.Key_Left || event.key === Qt.Key_Right)) {
                        // Towards the arrow: the chips run right to left when mirrored.
                        const back = (event.key === Qt.Key_Left) !== LayoutMirroring.enabled
                        const to = playerChip.index + (back ? -1 : 1)
                        if (to >= 0 && to < chipRepeater.count) {
                            card.chipFocusAfterMove = modelData.id
                            card.playerMoved(modelData.id, to)
                        }
                        event.accepted = true
                    }
                }
                Component.onCompleted: {
                    if (card.chipFocusAfterMove === modelData.id) {
                        card.chipFocusAfterMove = ""
                        forceActiveFocus(Qt.TabFocusReason)
                    }
                }

                // Dragged in a custom order: it follows the pointer above the
                // others, which stay put until it's dropped.
                z: chipDrag.active ? 2 : 0
                opacity: chipDrag.active ? 0.85 : 1
                transform: Translate {
                    x: chipDrag.active ? chipDrag.activeTranslation.x : 0
                    y: chipDrag.active ? chipDrag.activeTranslation.y : 0
                }
                readonly property real pointerX: x + width / 2 + (chipDrag.active ? chipDrag.activeTranslation.x : 0)
                readonly property real pointerY: y + height / 2 + (chipDrag.active ? chipDrag.activeTranslation.y : 0)
                DragHandler {
                    id: chipDrag
                    objectName: "chipDrag"
                    enabled: card.arrangePlayers
                    target: null
                    onActiveChanged: {
                        card.chipDragging = active
                        if (active) {
                            dropMarker.at = chipFlow.dropIndex(playerChip, playerChip.pointerX, playerChip.pointerY)
                            dropMarker.dragged = playerChip
                            return
                        }
                        // The translation is gone once the drag ends: use where it last pointed.
                        const to = dropMarker.at
                        dropMarker.dragged = null
                        dropMarker.at = -1
                        if (to >= 0 && to !== playerChip.index)
                            card.playerMoved(playerChip.modelData.id, to)
                    }
                    onActiveTranslationChanged: {
                        if (active)
                            dropMarker.at = chipFlow.dropIndex(playerChip, playerChip.pointerX, playerChip.pointerY)
                    }
                }
                Row {
                    id: chipRow
                    anchors.centerIn: parent
                    spacing: 5
                    Rectangle {
                        visible: playerChip.modelData.playing
                        anchors.verticalCenter: parent.verticalCenter
                        width: 6; height: 6; radius: 3
                        color: playerChip.current ? Theme.primaryContent : Theme.primary
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.min(implicitWidth, card.width - 40)
                        role: "caption"
                        size: 11
                        weight: 600
                        elide: Text.ElideRight
                        color: playerChip.current ? Theme.primaryContent : Theme.surfaceContent
                        text: playerChip.name
                    }
                }
                HoverHandler { id: chipHover; cursorShape: Theme.controlCursor }
                TapHandler { onTapped: card.playerSelected(playerChip.modelData.id) }
            }
        }
    }

    // Where the dragged button will land.
    Rectangle {
        id: dropMarker
        property Item dragged: null
        property int at: -1
        readonly property var others: {
            const list = []
            for (let i = 0; i < chipRepeater.count; i++) {
                const it = chipRepeater.itemAt(i)
                if (it && it !== dragged)
                    list.push(it)
            }
            return list
        }
        readonly property Item next: dragged && at >= 0 && at < others.length ? others[at] : null
        readonly property Item last: others.length > 0 ? others[others.length - 1] : null
        visible: dragged !== null && (next !== null || last !== null)
        width: 2
        height: 20
        radius: 1
        color: Theme.primary
        // Before the chip it lands in front of: on its right when mirrored.
        x: LayoutMirroring.enabled
            ? (next ? next.x + next.width + 2 : (last ? last.x - 4 : 0))
            : (next ? next.x - 4 : (last ? last.x + last.width + 2 : 0))
        y: (next ? next.y : (last ? last.y : 0)) + 2
    }
}
