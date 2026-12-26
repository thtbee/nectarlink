// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Choose what a card shows (#476): a check box for each of its items and
// Move up and Move down buttons, so the order needs no dragging. Each change
// is saved at once (one undo step each). At least one item stays on: the
// last one checked can't be unchecked.
Sheet {
    id: choose
    property HomeLayoutController controller: null
    property string cardId: ""
    // Every item the card offers, in the order shown: the chosen ones first.
    property var order: []
    property var chosen: []
    // Chosen ones this phone can't do (an iPhone): not listed, and kept.
    property var kept: []

    cardWidth: 460

    function openFor(ctl, id) {
        controller = ctl
        cardId = id
        const picked = ctl.itemsOf(id).filter(i => !ctl.itemAbsent(i))
        const all = (ctl.spec(id).items || []).filter(i => !ctl.itemAbsent(i))
        kept = ctl.itemsOf(id).filter(i => ctl.itemAbsent(i))
        order = picked.concat(all.filter(i => picked.indexOf(i) < 0))
        chosen = picked
        open()
    }
    function save() {
        controller.setItems(cardId, order.filter(i => chosen.indexOf(i) >= 0).concat(kept))
    }
    function toggle(item) {
        const on = chosen.indexOf(item) >= 0
        if (on && chosen.length <= 1)
            return
        chosen = on ? chosen.filter(i => i !== item) : chosen.concat([item])
        save()
    }
    function move(item, step) {
        const from = order.indexOf(item)
        const to = from + step
        if (from < 0 || to < 0 || to >= order.length)
            return
        const next = order.slice()
        next.splice(from, 1)
        next.splice(to, 0, item)
        order = next
        save()
        if (controller)
            controller.announce(qsTr("%1, position %2 of %3").arg(controller.itemName(cardId, item)).arg(to + 1).arg(order.length))
    }

    Column {
        width: parent.width
        spacing: 12

        Txt {
            width: parent.width
            role: "headline"
            wrapMode: Text.WordWrap
            text: choose.controller ? qsTr("What %1 shows").arg(choose.controller.title(choose.cardId)) : ""
        }
        Txt {
            width: parent.width
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("Check what the card shows and put it in the order you want. At least one stays on.")
        }

        Column {
            width: parent.width
            Repeater {
                model: choose.opened ? choose.order : []
                delegate: Item {
                    id: itemRow
                    required property string modelData
                    required property int index
                    readonly property bool checked: choose.chosen.indexOf(itemRow.modelData) >= 0
                    readonly property bool locked: checked && choose.chosen.length <= 1
                    readonly property string name: choose.controller ? choose.controller.itemName(choose.cardId, itemRow.modelData) : ""
                    width: parent.width
                    height: 44

                    Divider {
                        width: parent.width
                        visible: itemRow.index > 0
                    }

                    Item {
                        id: check
                        objectName: "chooseCheck_" + itemRow.modelData
                        anchors.left: parent.left
                        anchors.right: moves.left
                        anchors.rightMargin: 8
                        height: parent.height
                        activeFocusOnTab: true
                        Accessible.role: Accessible.CheckBox
                        Accessible.name: itemRow.name
                        Accessible.checkable: true
                        Accessible.checked: itemRow.checked
                        Accessible.description: itemRow.locked ? qsTr("At least one stays on") : ""
                        Accessible.onPressAction: choose.toggle(itemRow.modelData)
                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                                choose.toggle(itemRow.modelData)
                                event.accepted = true
                            }
                        }
                        Rectangle {
                            anchors.fill: parent
                            anchors.margins: 2
                            radius: Theme.radiusSm
                            color: "transparent"
                            border.width: Theme.focusVisible(check) ? 2 : 0
                            border.color: Theme.primary
                        }
                        Rectangle {
                            id: box
                            anchors.left: parent.left
                            anchors.leftMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            width: 20; height: 20
                            radius: Theme.graphite ? 2 : 6
                            color: itemRow.checked ? (Theme.graphite ? Theme.surfaceContent : Theme.primary) : "transparent"
                            border.width: itemRow.checked ? 0 : 2
                            border.color: Theme.outline
                            opacity: itemRow.locked ? 0.5 : 1
                            Icon {
                                anchors.centerIn: parent
                                size: 16
                                visible: itemRow.checked
                                name: Icons.check
                                color: Theme.graphite ? Theme.surface : Theme.primaryContent
                            }
                        }
                        Txt {
                            anchors.left: box.right
                            anchors.leftMargin: 12
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            role: "body"
                            elide: Text.ElideRight
                            text: itemRow.name
                        }
                        HoverHandler { cursorShape: itemRow.locked ? Qt.ArrowCursor : Theme.controlCursor }
                        TapHandler { onTapped: choose.toggle(itemRow.modelData) }
                    }

                    Row {
                        id: moves
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2
                        IconButton {
                            objectName: "chooseUp_" + itemRow.modelData
                            iconPath: Icons.arrowUp
                            iconSize: 16
                            enabled: itemRow.index > 0
                            label: qsTr("Move %1 up").arg(itemRow.name)
                            onClicked: choose.move(itemRow.modelData, -1)
                        }
                        IconButton {
                            objectName: "chooseDown_" + itemRow.modelData
                            iconPath: Icons.arrowDown
                            iconSize: 16
                            enabled: itemRow.index < choose.order.length - 1
                            label: qsTr("Move %1 down").arg(itemRow.name)
                            onClicked: choose.move(itemRow.modelData, 1)
                        }
                    }
                }
            }
        }

        Row {
            anchors.right: parent.right
            Button {
                text: qsTr("Done")
                onClicked: choose.close()
            }
        }
    }
}
