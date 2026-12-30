// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Add cards (#476): the cards not on Home, each with what it does, its sizes
// and Add; and the cards on Home with Hide, so Home can be arranged here
// without moving a single card. An added card goes last, in the columns
// where Home is lowest for it (and `added` lets the page bring it into view).
Sheet {
    id: gallery
    property HomeLayoutController controller: null
    // The grid it adds to, for where Home is lowest.
    property Item grid: null
    signal added(string cardId)

    cardWidth: 560

    function openFor(ctl, homeGrid) {
        controller = ctl
        grid = homeGrid
        open()
    }

    // Not the ones shown inside another card (Now playing in the phone card).
    readonly property var cards: controller ? (controller.layout.cards || []).filter(c => !controller.folded(c.id)) : []
    readonly property var offHome: cards.filter(c => c.hidden === true)
    readonly property var onHome: cards.filter(c => c.hidden !== true)
    // The rows, which stay while another comes or goes.
    SyncModel { id: offRows }
    SyncModel { id: onRows }
    function syncRows() {
        if (!opened)
            return
        offRows.sync(offHome)
        onRows.sync(onHome)
    }
    onOffHomeChanged: syncRows()
    onOnHomeChanged: syncRows()
    onOpenedChanged: syncRows()

    function iconOf(id) {
        switch (id) {
        case "device": return Icons.phone
        case "nowPlaying": return Icons.music
        case "quickActions": return Icons.apps
        case "phoneControls": return Icons.moon
        case "typeOnPhone": return Icons.keyboard
        case "notifications": return Icons.bell
        case "chat": return Icons.messages
        case "timeline": return Icons.history
        case "localSend": return Icons.send
        case "call": return Icons.call
        case "webcam": return Icons.video
        case "transfers": return Icons.download
        }
        return Icons.deck
    }
    function sizesText(id) {
        const sizes = controller ? controller.spec(id).sizes : []
        return sizes.map(s => controller.sizeName(s)).join(", ")
    }
    // What a card needs on the phone before it shows anything, if anything.
    function needs(id) {
        const feature = id === "notifications" ? "notifications.mirror"
            : id === "typeOnPhone" ? "mirroring.control" : ""
        if (!controller || feature.length === 0 || AppController.capsRevision < 0)
            return ({})
        return AppController.featureState(controller.deviceId, feature)
    }

    Column {
        width: parent.width
        spacing: 14
        Glides { moves: gallery.opened && !gallery.moving }

        Txt {
            width: parent.width
            role: "headline"
            text: qsTr("Add cards")
        }

        Txt {
            width: parent.width
            visible: gallery.offHome.length > 0
            role: "label"
            muted: true
            text: qsTr("Not on Home")
        }
        Txt {
            width: parent.width
            visible: gallery.offHome.length === 0
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("Every card is on Home.")
        }
        Repeater {
            model: offRows
            delegate: Rectangle {
                id: offRow
                required property string json
                readonly property var modelData: JSON.parse(json)
                width: parent.width
                height: offColumn.implicitHeight + 24
                radius: Theme.radiusLg
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerLow
                border.width: 1
                border.color: Theme.outlineVariant
                Accessible.role: Accessible.Grouping
                Accessible.name: gallery.controller ? gallery.controller.title(offRow.modelData.id) : ""

                Rectangle {
                    id: offIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 12
                    y: 12
                    width: 40; height: 40
                    radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
                    color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.outlineVariant
                    Icon {
                        anchors.centerIn: parent
                        size: 24
                        name: gallery.iconOf(offRow.modelData.id)
                        color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                    }
                }
                Column {
                    id: offColumn
                    anchors.left: offIcon.right
                    anchors.leftMargin: 12
                    anchors.right: addButton.left
                    anchors.rightMargin: 12
                    y: 12
                    spacing: 3
                    Row {
                        spacing: 8
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "title"
                            size: 14
                            text: gallery.controller ? gallery.controller.title(offRow.modelData.id) : ""
                        }
                        NewPill {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: offRow.modelData["new"] === true
                        }
                    }
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: gallery.controller ? gallery.controller.description(offRow.modelData.id) : ""
                    }
                    Txt {
                        width: parent.width
                        role: "caption"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: qsTr("Sizes: %1").arg(gallery.sizesText(offRow.modelData.id))
                    }
                    LockChip {
                        visible: label.length > 0
                        feature: gallery.needs(offRow.modelData.id)
                        maxWidth: parent.width
                    }
                }
                Button {
                    id: addButton
                    objectName: "galleryAdd_" + offRow.modelData.id
                    anchors.right: parent.right
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.plus
                    text: qsTr("Add")
                    Accessible.name: qsTr("Add %1").arg(gallery.controller ? gallery.controller.title(offRow.modelData.id) : "")
                    onClicked: {
                        // Showing the card takes this row away, and its
                        // names with it: hold on to what's needed first.
                        const sheet = gallery
                        const ctl = sheet.controller
                        const id = offRow.modelData.id
                        const x = sheet.grid && sheet.grid.addSpot ? sheet.grid.addSpot(id) : 0
                        if (ctl && ctl.show(id, x))
                            sheet.added(id)
                    }
                }
            }
        }

        Txt {
            width: parent.width
            topPadding: 6
            role: "label"
            muted: true
            text: qsTr("On Home")
        }
        Repeater {
            model: onRows
            delegate: Item {
                id: onRow
                required property string json
                readonly property var modelData: JSON.parse(json)
                required property int index
                readonly property bool hideable: gallery.controller !== null && gallery.controller.spec(onRow.modelData.id).hideable === true
                width: parent.width
                height: 44
                Accessible.role: Accessible.Grouping
                Accessible.name: gallery.controller ? gallery.controller.title(onRow.modelData.id) : ""

                Divider {
                    width: parent.width
                    visible: onRow.index > 0
                }
                Icon {
                    id: onIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 4
                    anchors.verticalCenter: parent.verticalCenter
                    size: 20
                    name: gallery.iconOf(onRow.modelData.id)
                    color: Theme.surfaceContentVariant
                }
                Column {
                    anchors.left: onIcon.right
                    anchors.leftMargin: 12
                    anchors.right: onAction.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 1
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        weight: 600
                        elide: Text.ElideRight
                        text: gallery.controller ? gallery.controller.title(onRow.modelData.id) : ""
                    }
                    Txt {
                        width: parent.width
                        role: "caption"
                        muted: true
                        elide: Text.ElideRight
                        // Its size, and its columns when Home shows them.
                        text: !gallery.controller ? ""
                            : gallery.controller.stacked ? gallery.controller.sizeName(onRow.modelData.size)
                            : gallery.controller.resizeText(gallery.controller.spanOf(onRow.modelData).w, onRow.modelData.size)
                    }
                }
                Item {
                    id: onAction
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    width: onRow.hideable ? hideOnRow.width : alwaysTxt.implicitWidth
                    height: Math.max(hideOnRow.height, alwaysTxt.implicitHeight)
                    Button {
                        id: hideOnRow
                        objectName: "galleryHide_" + onRow.modelData.id
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        visible: onRow.hideable
                        variant: "text"
                        size: "sm"
                        iconPath: Icons.eyeOff
                        text: qsTr("Hide")
                        Accessible.name: qsTr("Hide %1").arg(gallery.controller ? gallery.controller.title(onRow.modelData.id) : "")
                        onClicked: gallery.controller.hide(onRow.modelData.id)
                    }
                    Txt {
                        id: alwaysTxt
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        visible: !onRow.hideable
                        role: "caption"
                        muted: true
                        text: qsTr("Always on Home")
                    }
                }
            }
        }

        Row {
            anchors.right: parent.right
            Button {
                text: qsTr("Done")
                onClicked: gallery.close()
            }
        }
    }
}
