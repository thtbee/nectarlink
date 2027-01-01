// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Dragging files out of a mirror window onto the PC (D845). Android shows no
// other device a drag inside the phone's apps, so the window offers the
// phone's files itself: what the phone just shared with this PC, its latest
// photos and videos, and the newest files in its Download folder (each as
// the phone allows). A tile comes over when the pointer rests on it (small
// files) or presses it, its progress on the tile, and the system drag starts
// once it's here: nothing waits on the phone. Closing the tray cancels what's
// on its way (MirrorDrag, in Rust).
//
// Closed, it shows a chip for a file the phone shares while this window is
// open, to drag straight onto the desktop or into an app.
Item {
    id: tray
    required property string mirrorKey
    property string deviceId
    property string deviceName
    // Open (the toolbar's button), in this window.
    property bool opened: false
    // A drag from here is under way: the window takes no drop meanwhile,
    // so a file dragged across it isn't sent back to the phone.
    property bool dragging: false
    // Where the tray sits: the picture's area in the window.
    property rect area: Qt.rect(0, 0, width, height)

    function parse(text, fallback) {
        try {
            return JSON.parse(text)
        } catch (e) {
            return fallback
        }
    }
    readonly property var shared: parse(MirrorDrag.shared, [])
    readonly property var photos: parse(MirrorDrag.photos, [])
    readonly property var files: parse(MirrorDrag.files, [])
    readonly property var thumbs: parse(MirrorDrag.thumbs, ({}))
    readonly property var itemStates: parse(MirrorDrag.states, ({}))
    readonly property var arrival: parse(MirrorDrag.arrivals, ({}))[deviceId] || null

    // "shared", "photos" or "files". Shared files are always offered: they
    // work with every app and every phone.
    property string section: "photos"
    readonly property var sections: {
        const out = [{ value: "shared", label: qsTr("Just shared") }]
        if (MirrorDrag.photosStatus !== "unsupported")
            out.push({ value: "photos", label: qsTr("Photos") })
        if (MirrorDrag.filesStatus !== "unsupported")
            out.push({ value: "files", label: qsTr("Downloads") })
        return out
    }
    readonly property var items: section === "shared" ? shared : section === "photos" ? photos : files
    readonly property string status: section === "shared" ? "ready"
        : section === "photos" ? MirrorDrag.photosStatus : MirrorDrag.filesStatus

    function open() {
        MirrorDrag.open(mirrorKey)
        section = shared.length > 0 || MirrorDrag.photosStatus === "unsupported" ? "shared" : "photos"
        opened = true
        card.forceActiveFocus()
    }
    function close() {
        if (!opened)
            return
        opened = false
        MirrorDrag.close(mirrorKey)
    }
    function toggle() {
        if (opened)
            close()
        else
            open()
    }
    // The system drag of an item that's here. `fromChip`: the file just
    // shared, whose chip goes once it's dropped.
    function dragOut(key, fromChip) {
        if (dragging)
            return
        dragging = true
        const dropped = MirrorDrag.startDrag(key)
        dragging = false
        if (dropped && fromChip)
            MirrorDrag.dismissArrival(deviceId)
    }
    function phaseOf(key) {
        if (key.startsWith("shared:"))
            return "ready"
        const s = itemStates[key]
        return s ? s.state : "idle"
    }

    // The tray went to another window: it closes here.
    Connections {
        target: MirrorDrag
        function onWindowKeyChanged() {
            if (tray.opened && MirrorDrag.windowKey.length > 0 && MirrorDrag.windowKey !== tray.mirrorKey)
                tray.opened = false
        }
    }
    // The window closed: what's on its way is cancelled.
    Component.onDestruction: if (opened) MirrorDrag.close(mirrorKey)

    // ---- The file just shared ----

    // The last arrival seen, by its number, and whether its chip still
    // shows: for 45 seconds, until it's dragged, closed or the tray opens.
    property int seenSerial: -1
    property bool chipOn: false
    readonly property bool chipShown: !opened && chipOn && arrival !== null && arrival.serial === seenSerial
    onArrivalChanged: {
        if (arrival && arrival.serial !== seenSerial) {
            seenSerial = arrival.serial
            chipOn = true
            chipTimer.restart()
        }
    }
    onOpenedChanged: if (opened) chipOn = false
    Timer {
        id: chipTimer
        interval: 45000
        onTriggered: tray.chipOn = false
    }

    PopOut {
        id: chipPop
        open: tray.chipShown
        origin: Qt.point(width / 2, height)
        x: tray.area.x + (tray.area.width - width) / 2
        y: tray.area.y + tray.area.height - height - 64
        width: Math.min(chip.room, chipRow.implicitWidth + 16)
        height: 52
        visible: shown
    }
    Rectangle {
        id: chip
        objectName: "dragTrayChip"
        parent: chipPop.place
        anchors.fill: parent
        readonly property real room: tray.area.width - 24
        // The name's room beside the thumbnail and the close button.
        readonly property real textRoom: Math.max(60, room - 36 - 28 - 16 - 20)
        radius: 26
        color: Qt.rgba(0.08, 0.08, 0.08, 0.92)
        border.width: Theme.focusVisible(chip) ? 2 : 1
        border.color: Theme.focusVisible(chip) ? Theme.primary : Qt.rgba(1, 1, 1, 0.14)
        activeFocusOnTab: tray.chipShown
        Accessible.role: Accessible.Button
        Accessible.name: tray.arrival ? qsTr("%1, just shared. Drag it onto your PC.").arg(tray.arrival.name) : ""
        Accessible.onPressAction: tray.open()
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                tray.open()
                event.accepted = true
            }
        }

        MouseArea {
            id: chipMouse
            anchors.fill: parent
            enabled: tray.chipShown
            hoverEnabled: true
            preventStealing: true
            cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
            property point pressPos: Qt.point(0, 0)
            property bool dragStarted: false
            onPressed: (ev) => {
                pressPos = Qt.point(ev.x, ev.y)
                dragStarted = false
            }
            onPositionChanged: (ev) => {
                if (pressed && !dragStarted && tray.arrival
                    && Math.hypot(ev.x - pressPos.x, ev.y - pressPos.y) > Qt.styleHints.startDragDistance) {
                    dragStarted = true
                    Qt.callLater(tray.dragOut, tray.arrival.key, true)
                }
            }
            onClicked: if (!dragStarted) tray.open()
        }

        Row {
            id: chipRow
            anchors.left: parent.left
            anchors.leftMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10
            Rectangle {
                width: 36
                height: 36
                radius: 10
                color: Qt.rgba(1, 1, 1, 0.1)
                RoundedImage {
                    id: chipThumb
                    anchors.fill: parent
                    radius: 10
                    sourceSize: Qt.size(72, 72)
                    source: tray.arrival ? tray.arrival.thumb : ""
                }
                Icon {
                    anchors.centerIn: parent
                    size: 18
                    visible: chipThumb.status !== Image.Ready
                    name: Icons.file
                    color: Qt.rgba(1, 1, 1, 0.8)
                }
            }
            Column {
                anchors.verticalCenter: parent.verticalCenter
                Txt {
                    width: Math.min(implicitWidth, chip.textRoom)
                    elide: Text.ElideMiddle
                    role: "label"
                    verbatim: true
                    color: "white"
                    text: tray.arrival ? tray.arrival.name : ""
                }
                Txt {
                    width: Math.min(implicitWidth, chip.textRoom)
                    elide: Text.ElideRight
                    role: "caption"
                    color: Qt.rgba(1, 1, 1, 0.66)
                    text: qsTr("Drag it onto your PC")
                }
            }
            IconButton {
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.close
                iconColor: "white"
                iconSize: 14
                width: 28
                height: 28
                label: qsTr("Dismiss")
                onClicked: MirrorDrag.dismissArrival(tray.deviceId)
            }
        }
    }

    // ---- The tray ----

    PopOut {
        id: pop
        open: tray.opened
        // Up from the picture's lower edge.
        origin: Qt.point(width / 2, height)
        x: tray.area.x + (tray.area.width - width) / 2
        y: tray.area.y + tray.area.height - height - 12
        width: Math.min(560, tray.area.width - 24)
        height: 196
        visible: shown
    }
    FocusScope {
        id: card
        objectName: "dragTrayCard"
        parent: pop.place
        anchors.fill: parent
        Accessible.role: Accessible.Pane
        Accessible.name: qsTr("Drag files to your PC")
        Keys.onEscapePressed: tray.close()

        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusLg
            color: Qt.rgba(0.08, 0.08, 0.08, 0.94)
            border.width: 1
            border.color: Qt.rgba(1, 1, 1, 0.12)
        }
        // Clicks and the wheel on the tray are its own, not the phone's.
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onWheel: (wheel) => wheel.accepted = true
        }

        Marker {
            readonly property Item tab: {
                const at = tray.sections.findIndex(s => s.value === tray.section)
                return at >= 0 && tabRepeater.count > at ? tabRepeater.itemAt(at) : null
            }
            at: tab ? { key: tab.modelData.value, x: tabs.x + tab.x, y: tabs.y + tab.y, width: tab.width, height: tab.height } : null
            radius: 14
            color: Qt.rgba(1, 1, 1, 0.16)
        }
        Row {
            id: tabs
            anchors.left: parent.left
            anchors.leftMargin: 10
            y: 8
            spacing: 4
            Repeater {
                id: tabRepeater
                model: tray.sections
                delegate: Rectangle {
                    id: tab
                    required property var modelData
                    objectName: "tab:" + modelData.value
                    readonly property bool current: tray.section === modelData.value
                    width: tabText.implicitWidth + 20
                    height: 28
                    radius: 14
                    color: Qt.rgba(1, 1, 1, !current && tabHover.hovered ? 0.08 : 0)
                    border.width: Theme.focusVisible(tab) ? 2 : 0
                    border.color: Theme.primary
                    activeFocusOnTab: true
                    Accessible.role: Accessible.PageTab
                    Accessible.name: modelData.label
                    Accessible.selected: current
                    Accessible.onPressAction: tray.section = modelData.value
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            tray.section = tab.modelData.value
                            event.accepted = true
                        }
                    }
                    Txt {
                        id: tabText
                        anchors.centerIn: parent
                        role: "label"
                        color: tab.current ? "white" : Qt.rgba(1, 1, 1, 0.7)
                        text: tab.modelData.label
                    }
                    HoverHandler { id: tabHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: tray.section = tab.modelData.value }
                }
            }
        }
        IconButton {
            anchors.right: parent.right
            anchors.rightMargin: 6
            y: 5
            iconPath: Icons.close
            iconColor: "white"
            label: qsTr("Close")
            onClicked: tray.close()
        }

        ListView {
            id: list
            anchors.left: parent.left
            anchors.leftMargin: 10
            y: 44
            width: parent.width - 20
            height: 108
            orientation: ListView.Horizontal
            spacing: 8
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            visible: tray.status === "ready" && tray.items.length > 0
            model: visible ? tray.items : []
            delegate: Item {
                id: tile
                required property var modelData
                objectName: "tile:" + modelData.key
                readonly property string key: modelData.key
                readonly property string phase: tray.phaseOf(key)
                readonly property var info: tray.itemStates[key] || ({})
                readonly property real progress: info.progress === undefined ? 0 : info.progress
                readonly property string thumb: tray.thumbs[key] || ""
                width: 88
                height: 108
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: modelData.size.length > 0 ? qsTr("%1, %2").arg(modelData.name).arg(modelData.size) : modelData.name
                Accessible.description: phase === "ready" ? qsTr("Ready to drag onto your PC")
                    : phase === "getting" ? qsTr("Coming from the phone")
                    : phase === "failed" ? (info.why || "") : ""
                Accessible.onPressAction: MirrorDrag.prepare(key)
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        MirrorDrag.prepare(tile.key)
                        event.accepted = true
                    }
                }

                // Here while the mouse still holds it past the drag distance:
                // the drag starts now.
                onPhaseChanged: {
                    if (phase === "ready" && tileMouse.pressed && tileMouse.dragWanted && !tileMouse.dragStarted) {
                        tileMouse.dragStarted = true
                        Qt.callLater(tray.dragOut, key, false)
                    }
                }

                Rectangle {
                    id: face
                    objectName: "face"
                    width: 88
                    height: 80
                    radius: 10
                    color: Qt.rgba(1, 1, 1, tileMouse.containsMouse ? 0.14 : 0.08)
                    border.width: Theme.focusVisible(tile) ? 2 : tile.phase === "failed" ? 1 : 0
                    border.color: Theme.focusVisible(tile) ? Theme.primary : Theme.error

                    RoundedImage {
                        id: thumbImage
                        anchors.fill: parent
                        radius: 10
                        sourceSize: Qt.size(176, 160)
                        source: tile.thumb
                    }
                    Icon {
                        anchors.centerIn: parent
                        size: 24
                        visible: thumbImage.status !== Image.Ready
                        name: tile.modelData.video ? Icons.video : tile.key.startsWith("photo:") ? Icons.photo : Icons.file
                        color: Qt.rgba(1, 1, 1, 0.75)
                    }
                    // A video, over its thumbnail.
                    Rectangle {
                        visible: tile.modelData.video && thumbImage.status === Image.Ready
                        anchors.left: parent.left
                        anchors.leftMargin: 6
                        y: parent.height - height - 6
                        width: 20
                        height: 20
                        radius: 10
                        color: Qt.rgba(0, 0, 0, 0.6)
                        Icon {
                            anchors.centerIn: parent
                            size: 12
                            name: Icons.play
                            color: "white"
                        }
                    }
                    // Coming from the phone: dimmed, how far along at the bottom.
                    Rectangle {
                        anchors.fill: parent
                        radius: 10
                        color: Qt.rgba(0, 0, 0, 0.45)
                        visible: opacity > 0
                        opacity: tile.phase === "getting" ? 1 : 0
                        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
                        Spinner {
                            anchors.centerIn: parent
                            width: 22
                            height: 22
                            color: "white"
                            visible: tile.phase === "getting" && tile.progress < 0
                        }
                        Rectangle {
                            anchors.left: parent.left
                            anchors.leftMargin: 8
                            y: parent.height - 10
                            width: parent.width - 16
                            height: 4
                            radius: 2
                            color: Qt.rgba(1, 1, 1, 0.25)
                            visible: tile.progress >= 0
                            Rectangle {
                                objectName: "progressFill"
                                width: parent.width * Math.max(0, Math.min(1, tile.progress))
                                height: parent.height
                                radius: 2
                                color: Theme.primary
                                Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 120 } }
                            }
                        }
                    }
                    Icon {
                        anchors.centerIn: parent
                        size: 20
                        visible: tile.phase === "failed"
                        name: Icons.warning
                        color: Theme.error
                    }
                }
                Txt {
                    y: face.height + 6
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    elide: Text.ElideMiddle
                    role: "caption"
                    color: Qt.rgba(1, 1, 1, 0.87)
                    text: tile.modelData.name
                }

                MouseArea {
                    id: tileMouse
                    anchors.fill: face
                    hoverEnabled: true
                    preventStealing: true
                    cursorShape: tile.phase === "ready" ? (pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor) : Qt.PointingHandCursor
                    property point pressPos: Qt.point(0, 0)
                    // Pressed and moved past the drag distance.
                    property bool dragWanted: false
                    property bool dragStarted: false
                    onPressed: (ev) => {
                        pressPos = Qt.point(ev.x, ev.y)
                        dragWanted = false
                        dragStarted = false
                        if (tile.phase !== "ready")
                            MirrorDrag.prepare(tile.key)
                    }
                    onPositionChanged: (ev) => {
                        if (pressed && !dragWanted
                            && Math.hypot(ev.x - pressPos.x, ev.y - pressPos.y) > Qt.styleHints.startDragDistance) {
                            dragWanted = true
                            if (tile.phase === "ready") {
                                dragStarted = true
                                Qt.callLater(tray.dragOut, tile.key, false)
                            }
                        }
                    }
                    onReleased: dragWanted = false
                    onCanceled: dragWanted = false
                    onContainsMouseChanged: {
                        if (containsMouse && tile.phase === "idle")
                            prefetchTimer.restart()
                        else
                            prefetchTimer.stop()
                    }
                }
                // Resting on it: a small one comes over before it's pressed.
                Timer {
                    id: prefetchTimer
                    interval: 350
                    onTriggered: MirrorDrag.prefetch(tile.key)
                }
                IconButton {
                    x: LayoutMirroring.enabled ? 2 : face.width - width - 2
                    y: 2
                    width: 26
                    height: 26
                    iconSize: 16
                    iconPath: Icons.close
                    iconColor: "white"
                    label: qsTr("Stop")
                    visible: tile.phase === "getting" && (tileMouse.containsMouse || stopHover.hovered)
                    onClicked: MirrorDrag.cancel(tile.key)
                    HoverHandler { id: stopHover }
                }
            }
        }
        // The wheel scrolls the tiles sideways; presses and hovering go
        // through to them.
        MouseArea {
            anchors.fill: list
            visible: list.visible
            acceptedButtons: Qt.NoButton
            onWheel: (wheel) => {
                const pixels = wheel.pixelDelta.x !== 0 || wheel.pixelDelta.y !== 0
                const delta = pixels
                    ? (wheel.pixelDelta.x !== 0 ? wheel.pixelDelta.x : wheel.pixelDelta.y)
                    : (wheel.angleDelta.x !== 0 ? wheel.angleDelta.x : wheel.angleDelta.y) / 120 * 96
                const first = list.originX
                const last = Math.max(first, list.originX + list.contentWidth - list.width)
                list.contentX = Math.max(first, Math.min(last, list.contentX - delta))
                wheel.accepted = true
            }
        }

        // Nothing to show yet, or why.
        Item {
            anchors.left: parent.left
            anchors.leftMargin: 16
            y: 44
            width: parent.width - 32
            height: 108
            visible: !list.visible
            Column {
                anchors.centerIn: parent
                width: parent.width
                spacing: 10
                Spinner {
                    anchors.horizontalCenter: parent.horizontalCenter
                    visible: tray.status === "loading" || tray.status === "idle"
                    width: 22
                    height: 22
                    color: "white"
                }
                Txt {
                    objectName: "dragTrayMessage"
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    maximumLineCount: 3
                    elide: Text.ElideRight
                    role: "bodySmall"
                    color: Qt.rgba(1, 1, 1, 0.8)
                    visible: text.length > 0
                    text: tray.section === "shared"
                        ? qsTr("Share a file with NectarLink on the phone, and it shows up here.")
                        : tray.status === "offline" ? qsTr("%1 isn't connected").arg(tray.deviceName.length > 0 ? tray.deviceName : qsTr("The phone"))
                        : tray.status === "off" && tray.section === "photos" ? qsTr("Photos are off. Turn them on for this phone in Settings, and in NectarLink on the phone.")
                        : tray.status === "off" ? qsTr("Allow this PC to browse files in the NectarLink app on the phone, then try again.")
                        : tray.status === "failed" ? qsTr("Couldn't list them.")
                        : tray.status === "ready" && tray.section === "photos" ? qsTr("No photos or videos on the phone yet.")
                        : tray.status === "ready" ? qsTr("Nothing in the phone's Download folder.")
                        : ""
                }
                Button {
                    anchors.horizontalCenter: parent.horizontalCenter
                    visible: tray.status === "failed"
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Try again")
                    onClicked: MirrorDrag.reload()
                }
            }
        }

        Txt {
            objectName: "dragTrayFooter"
            anchors.left: parent.left
            anchors.leftMargin: 16
            y: 160
            width: parent.width - 32
            elide: Text.ElideRight
            role: "caption"
            color: MirrorDrag.problem.length > 0 ? Theme.error : Qt.rgba(1, 1, 1, 0.6)
            text: MirrorDrag.problem.length > 0 ? MirrorDrag.problem
                : list.visible ? qsTr("Drag a file onto your desktop, a folder or an app.") : ""
        }
    }
}
