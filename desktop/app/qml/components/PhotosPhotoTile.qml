// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A cell of the Photos grid (PhotosPage's PhotoTile).
Item {
    required property Item page
    required property GridView grid

    id: tile
    required property int index
    // "photo", or "gap": the empty end of a day's last row.
    required property string kind
    required property string itemId
    required property string name
    required property real date
    required property real prevDate
    required property real size
    required property int itemWidth
    required property int itemHeight
    required property int duration
    required property bool isVideo
    required property string album
    required property string thumb
    required property string fullUrl

    property string requestedThumbId: ""
    readonly property bool isPhoto: kind === "photo"
    // What the viewer opens out of.
    readonly property alias card: cellCard
    readonly property bool selected: isPhoto && page.selectedCount >= 0 && page.isSelected(itemId)
    readonly property bool firstOfDay: index === 0 || !page.sameDay(date, prevDate)

    function activateTile() {
        if (page.selectMode || page.selectedCount > 0)
            page.toggleSelect(tile.itemId, tile.index, false)
        else
            page.openViewer(tile.index)
    }

    activeFocusOnTab: isPhoto
    Accessible.ignored: !isPhoto
    Accessible.role: Accessible.Button
    Accessible.name: tile.name
    Accessible.onPressAction: tile.activateTile()
    Keys.onReturnPressed: tile.activateTile()
    Keys.onEnterPressed: tile.activateTile()
    Keys.onSpacePressed: page.toggleSelect(tile.itemId, tile.index, false)

    function checkThumb() {
        if (thumb.length === 0 && itemId.length > 0) {
            if (requestedThumbId !== itemId) {
                if (requestedThumbId.length > 0)
                    Photos.dropThumb(requestedThumbId)
                requestedThumbId = itemId
                Photos.needThumb(itemId)
            }
        } else if (thumb.length > 0) {
            requestedThumbId = ""
        }
    }

    Component.onCompleted: checkThumb()
    onItemIdChanged: checkThumb()
    onThumbChanged: if (thumb.length > 0) requestedThumbId = ""
    // On its way out of the grid (RowLeaves): as Glide, it takes no more clicks
    // and keys.
    property bool goes: false
    onGoesChanged: if (goes) focus = false
    Loader {
        anchors.fill: parent
        z: 9
        active: tile.goes
        sourceComponent: Shield { takesWheel: false }
    }
    GridView.onPooled: {
        // As Glide.aside: Qt may leave one that went on the screen, and as a picture.
        if (index < 0) {
            visible = false
            layer.enabled = false
        }
        if (requestedThumbId.length > 0 && thumb.length === 0) {
            Photos.dropThumb(requestedThumbId)
            requestedThumbId = ""
        }
    }
    GridView.onReused: {
        // It may have gone out of the grid as another photo's (RowLeaves).
        opacity = 1
        visible = true
        goes = false
        checkThumb()
    }
    Component.onDestruction: {
        if (requestedThumbId.length > 0 && thumb.length === 0)
            Photos.dropThumb(requestedThumbId)
    }

    Rectangle {
        id: cellCard
        visible: tile.isPhoto
        anchors.fill: parent
        anchors.margins: 4
        radius: Theme.radiusSm
        color: Theme.surfaceContainerHigh
        border.width: tile.selected ? 3 : 0
        border.color: Theme.primary
        clip: true

        Icon {
            anchors.centerIn: parent
            size: 24
            name: tile.isVideo ? Icons.video : Icons.photo
            color: Theme.surfaceContentVariant
            visible: thumbImg.status !== Image.Ready
        }

        Image {
            id: thumbImg
            autoTransform: true
            anchors.fill: parent
            anchors.margins: tile.selected ? 3 : 0
            asynchronous: true
            fillMode: Image.PreserveAspectCrop
            sourceSize: Qt.size(256, 256)
            source: tile.thumb
            opacity: status === Image.Ready ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
        }

        // Subtle dark scrim when hovered or selected.
        Rectangle {
            anchors.fill: parent
            color: tile.selected
                ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.18)
                : (tileHover.hovered ? Qt.rgba(0, 0, 0, 0.14) : "transparent")
        }

        // The keyboard's focus and Graphite's outline, over the picture:
        // the card's own border is behind it.
        Rectangle {
            objectName: "tileOutline"
            anchors.fill: parent
            visible: Theme.focusVisible(tile) || (Theme.graphite && !tile.selected)
            radius: cellCard.radius
            color: "transparent"
            border.width: Theme.focusVisible(tile) ? 3 : 1
            border.color: Theme.focusVisible(tile) ? Theme.primary : Theme.outlineVariant
        }

        // Day group pill on the first tile of each subsequent day.
        Rectangle {
            anchors.top: parent.top
            anchors.topMargin: 6
            anchors.left: parent.left
            anchors.leftMargin: 6
            visible: tile.firstOfDay && tile.index > 0 && tile.date > 0
            height: 22
            width: Math.min(parent.width - 40, dayBadgeTxt.implicitWidth + 14)
            radius: 11
            color: Qt.rgba(0, 0, 0, 0.68)
            Txt {
                id: dayBadgeTxt
                anchors.centerIn: parent
                width: parent.width - 12
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                role: "caption"
                size: 11
                color: "#ffffff"
                text: (tile.firstOfDay && tile.index > 0 && tile.date > 0)
                    ? Format.shortDay(tile.date) : ""
            }
        }

        // Play badge in center for video items.
        Rectangle {
            anchors.centerIn: parent
            visible: tile.isVideo
            width: 36; height: 36
            radius: 18
            color: Qt.rgba(0, 0, 0, 0.62)
            border.width: 1.5
            border.color: "#ffffff"
            Icon {
                anchors.centerIn: parent
                size: 18
                name: Icons.play
                filled: true
                opticalX: 1
                color: "#ffffff"
            }
        }

        // It's coming over to be dragged out.
        Rectangle {
            objectName: "dragWaiting"
            anchors.centerIn: parent
            visible: page.dragWaiting && page.dragId === tile.itemId
            width: 36; height: 36
            radius: 18
            color: Theme.surfaceContainerHigh
            Accessible.role: Accessible.StaticText
            Accessible.name: qsTranslate("PhotosPage", "Bringing the photo over to drag it")
            Spinner { anchors.centerIn: parent }
        }

        // Video duration badge in bottom-right.
        Rectangle {
            anchors.right: parent.right
            anchors.rightMargin: 6
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 6
            visible: tile.isVideo
            height: 20
            width: durTxt.implicitWidth + 12
            radius: 10
            color: Qt.rgba(0, 0, 0, 0.72)
            Txt {
                id: durTxt
                anchors.centerIn: parent
                role: "caption"
                size: 11
                color: "#ffffff"
                text: tile.isVideo ? page.formatVideoDuration(tile.duration) : ""
            }
        }

        // Selection checkbox circle in top-right.
        Rectangle {
            id: checkCircle
            z: 2
            anchors.top: parent.top
            anchors.topMargin: 6
            anchors.right: parent.right
            anchors.rightMargin: 6
            width: 24; height: 24
            radius: 12
            visible: tile.selected || tileHover.hovered || page.selectMode || page.selectedCount > 0
            color: tile.selected ? Theme.primary : Qt.rgba(0, 0, 0, 0.48)
            border.width: tile.selected ? 0 : 1.5
            border.color: "#ffffff"
            Accessible.role: Accessible.CheckBox
            Accessible.name: qsTranslate("PhotosPage", "Select photo")
            Accessible.checkable: true
            Accessible.checked: tile.selected
            Accessible.onPressAction: page.toggleSelect(tile.itemId, tile.index, false)
            Accessible.onToggleAction: page.toggleSelect(tile.itemId, tile.index, false)
            Icon {
                anchors.centerIn: parent
                visible: tile.selected
                size: 16
                name: Icons.check
                color: Theme.primaryContent
            }
            MouseArea {
                anchors.fill: parent
                anchors.margins: -6
                onClicked: (mouse) => page.toggleSelect(tile.itemId, tile.index,
                                                        (mouse.modifiers & Qt.ShiftModifier) !== 0)
            }
        }

        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: (point) => {
                if (!tile.selected) {
                    page.clearSelection()
                    page.toggleSelect(tile.itemId, tile.index, false)
                }
                page.showPhotoMenu(page.selectedIds, null, tile,
                                   point.position.x, point.position.y)
            }
        }

        HoverHandler { id: tileHover; cursorShape: Theme.controlCursor }
        // Under the selection circle (its z is higher). A MouseArea, as
        // a TapHandler's event point doesn't carry the keyboard modifiers.
        MouseArea {
            id: mouse
            anchors.fill: parent
            property point pressPos: Qt.point(0, 0)
            property bool dragStarted: false
            // A drag from here paints a box (#587) rather than dragging the photo out:
            // while selecting, from a photo not selected yet, or with Ctrl or Shift held.
            property bool boxes: false
            onPressed: (ev) => {
                pressPos = Qt.point(ev.x, ev.y)
                dragStarted = false
                const held = (ev.modifiers & (Qt.ShiftModifier | Qt.ControlModifier)) !== 0
                boxes = held || (!tile.selected && (page.selectMode || page.selectedCount > 0))
                // A mouse drags; a finger still scrolls the grid.
                preventStealing = ev.source === Qt.MouseEventNotSynthesized
                // Ready for dragging it out: not for a press that only selects.
                if (!boxes && !tile.isVideo && tile.fullUrl.length === 0)
                    Photos.ensureFull(tile.itemId)
            }
            onPositionChanged: (ev) => {
                if (page.banding) {
                    page.moveBand(mapToItem(grid, ev.x, ev.y))
                } else if (pressed && !dragStarted
                    && Math.hypot(ev.x - pressPos.x, ev.y - pressPos.y) > Qt.styleHints.startDragDistance) {
                    dragStarted = true
                    if (boxes) {
                        page.startBand(mapToItem(grid.contentItem, pressPos.x, pressPos.y))
                        page.moveBand(mapToItem(grid, ev.x, ev.y))
                    } else {
                        page.dragPhoto(tile.itemId)
                    }
                }
            }
            onReleased: letGo()
            onCanceled: letGo()
            function letGo() {
                if (page.banding) page.endBand()
                page.releaseDrag()
            }
            // Scrolled far enough to be dropped while painting a box or waiting
            // for a photo to drag: stop there.
            Component.onDestruction: if (pressed) letGo()
            onClicked: (ev) => {
                if (dragStarted)
                    return
                const mods = ev.modifiers
                const shift = (mods & Qt.ShiftModifier) !== 0
                const ctrl = (mods & Qt.ControlModifier) !== 0
                if (page.selectMode || page.selectedCount > 0 || shift || ctrl) {
                    page.toggleSelect(tile.itemId, tile.index, shift)
                } else {
                    page.openViewer(tile.index)
                }
            }
        }
    }
}
