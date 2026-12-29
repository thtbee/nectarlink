// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › Control › Around your monitors (#1807): the monitors as the system
// arranges them, and the devices this PC's mouse goes over to, each at a free
// edge. Dragged there, or picked and placed with a click or the keyboard.
Sheet {
    id: sheet
    // The paired devices, as in SettingsLogic.
    property var devices: []
    property bool onMac: false
    // Whether macOS lets NectarLink take the mouse.
    property bool allowed: true
    readonly property int tileWidth: 84
    readonly property int tileHeight: 68
    readonly property int gap: 9
    cardWidth: 720

    // What Preferences.besideLayout() said last.
    property string layoutJson: "{}"
    readonly property var layout: {
        const none = { monitors: [], edges: [], places: [] }
        try { return Object.assign(none, JSON.parse(layoutJson)) } catch (e) { return none }
    }
    property string selected: ""
    // A monitor picked instead of a device.
    property string selectedMonitor: ""
    onSelectedChanged: {
        if (selected.length > 0)
            selectedMonitor = ""
    }
    // An edge is being picked for the selected device.
    property bool picking: false

    function refresh() {
        allowed = !onMac || AppController.accessibilityGranted()
        layoutJson = Preferences.besideLayout()
    }
    // Opens with `deviceId` picked, if it's given.
    function show(deviceId) {
        refresh()
        selectedMonitor = ""
        dragging = null
        selected = deviceId || (devices.length === 1 ? devices[0].id : "")
        picking = selected.length > 0 && placeOf(selected) === null
        open()
    }

    // The user is in System Settings meanwhile, and macOS doesn't say.
    Timer {
        interval: 1000
        repeat: true
        running: sheet.opened && sheet.onMac && !sheet.allowed
        onTriggered: sheet.allowed = AppController.accessibilityGranted()
    }
    Connections {
        target: Preferences
        function onBesidePlacesChanged() { sheet.refresh() }
        // A monitor was plugged in, removed or moved meanwhile.
        function onBesideLayoutRead(layout) {
            if (sheet.opened)
                sheet.layoutJson = layout
        }
    }

    function deviceOf(id) {
        return devices.find((d) => d.id === id) || null
    }
    function placeOf(id) {
        return layout.places.find((p) => p.device === id) || null
    }
    function monitorOf(id) {
        return layout.monitors.find((m) => m.id === id) || null
    }
    // Where a device is now; one at several monitors is shown at the main one.
    function spotOf(place) {
        if (!place || place.at.length === 0)
            return null
        const at = place.at.find((a) => (monitorOf(a.monitor) || {}).main) || place.at[0]
        return spots.find((s) => s.monitor === at.monitor && s.side === place.side) || null
    }
    function isLevel(side) {
        return side === "top" || side === "bottom"
    }
    function whereText(monitor, side) {
        const m = monitorOf(monitor)
        const n = m ? m.number : ""
        if (layout.monitors.length < 2)
            return side === "left" ? qsTranslate("SettingsPage", "Left of the monitor")
                : side === "right" ? qsTranslate("SettingsPage", "Right of the monitor")
                : side === "top" ? qsTranslate("SettingsPage", "Above the monitor")
                : qsTranslate("SettingsPage", "Below the monitor")
        return side === "left" ? qsTranslate("SettingsPage", "Left of monitor %1").arg(n)
            : side === "right" ? qsTranslate("SettingsPage", "Right of monitor %1").arg(n)
            : side === "top" ? qsTranslate("SettingsPage", "Above monitor %1").arg(n)
            : qsTranslate("SettingsPage", "Below monitor %1").arg(n)
    }

    // The monitors on the stage, as large as fits with a device at each side.
    readonly property var fit: {
        const all = layout.monitors
        if (all.length === 0)
            return { scale: 0, x: 0, y: 0 }
        const left = Math.min(...all.map((m) => m.x))
        const top = Math.min(...all.map((m) => m.y))
        const width = Math.max(...all.map((m) => m.x + m.width)) - left
        const height = Math.max(...all.map((m) => m.y + m.height)) - top
        const roomX = Math.max(80, stage.width - 2 * (tileWidth + gap))
        const roomY = Math.max(60, stage.height - 2 * (tileHeight + gap))
        const scale = Math.min(roomX / width, roomY / height)
        return {
            scale: scale,
            x: (stage.width - width * scale) / 2 - left * scale,
            y: (stage.height - height * scale) / 2 - top * scale
        }
    }
    function onStage(m) {
        return Qt.rect(fit.x + m.x * fit.scale, fit.y + m.y * fit.scale, m.width * fit.scale, m.height * fit.scale)
    }
    // A tile's place at each free edge: in its middle, or where it covers no
    // monitor and no other tile. They make room for each other in a few rounds.
    readonly property var spots: {
        const boxes = layout.monitors.map((m) => onStage(m))
        const covered = (a, b) => Math.max(0, Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x))
            * Math.max(0, Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y))
        const at = (edge, part) => {
            const m = boxes[layout.monitors.findIndex((one) => one.id === edge.monitor)]
            const level = isLevel(edge.side)
            const along = ((level ? m.width : m.height) - (level ? tileWidth : tileHeight)) * part
            const x = level ? m.x + along : edge.side === "left" ? m.x - tileWidth - gap : m.x + m.width + gap
            const y = level ? (edge.side === "top" ? m.y - tileHeight - gap : m.y + m.height + gap) : m.y + along
            return Qt.rect(Math.max(0, Math.min(stage.width - tileWidth, x)),
                           Math.max(0, Math.min(stage.height - tileHeight, y)), tileWidth, tileHeight)
        }
        const tiles = layout.edges.map((edge) => at(edge, 0.5))
        for (let round = 0; round < 3; round++) {
            layout.edges.forEach((edge, i) => {
                let least = Infinity
                for (const part of [0.5, 0.25, 0.75, 0, 1]) {
                    const box = at(edge, part)
                    const over = boxes.concat(tiles.filter((_, other) => other !== i))
                        .reduce((sum, other) => sum + covered(box, other), 0)
                    if (over < least - 1) {
                        least = over
                        tiles[i] = box
                    }
                }
            })
        }
        return layout.edges.map((edge, i) => ({ monitor: edge.monitor, side: edge.side, x: tiles[i].x, y: tiles[i].y }))
    }

    readonly property var options: {
        try { return JSON.parse(Preferences.besideOptions || "{}") } catch (e) { return {} }
    }
    readonly property string zone: {
        const pos = String((options[selected] || {}).zonePosition || "whole")
        return pos === "top" || pos === "middle" || pos === "bottom" || pos === "own" ? pos : "whole"
    }
    // The picked device's own options, with an end of its zone where it's being dragged.
    property var dragging: null
    function optionsOf(deviceId) {
        const own = options[deviceId] || {}
        return dragging !== null && deviceId === selected ? Object.assign({}, own, dragging) : own
    }
    function pickZone(position) {
        Preferences.saveBesideOption(selected, JSON.stringify(Object.assign({}, options[selected], { zonePosition: position })))
        Preferences.previewBesideZone(selected)
    }
    // The ends of the picked device's zone, in percent of the edge.
    readonly property var ends: {
        const zone = zones.along(optionsOf(selected), 0, 1000)
        return { from: Math.round(zone.from / 10), to: Math.round((zone.from + zone.length) / 10) }
    }
    // Moves its start or its end to `percent`, never past the other one.
    function moveEnd(start, percent) {
        const now = ends
        const to = Math.round(percent)
        dragging = {
            zonePosition: "own",
            zoneFrom: start ? Math.max(0, Math.min(now.to - zones.least, to)) : now.from,
            zoneTo: start ? now.to : Math.min(100, Math.max(now.from + zones.least, to))
        }
    }
    function keepEnds() {
        if (dragging === null)
            return
        // From end to end it's the whole edge.
        const whole = dragging.zoneFrom === 0 && dragging.zoneTo === 100
        const next = Object.assign({}, options[selected], dragging, whole ? { zonePosition: "whole" } : {})
        dragging = null
        Preferences.saveBesideOption(selected, JSON.stringify(next))
        Preferences.previewBesideZone(selected)
    }
    // The part of the edge the mouse crosses at, on the stage.
    function crossing(place, at) {
        const m = monitorOf(at.monitor)
        if (!m)
            return Qt.rect(0, 0, 0, 0)
        const box = onStage(m)
        const level = isLevel(place.side)
        const length = level ? box.width : box.height
        const zone = zones.along(optionsOf(place.device), length * at.from, length * (at.to - at.from))
        if (level)
            return Qt.rect(box.x + zone.from, place.side === "top" ? box.y - 2 : box.y + box.height - 3, zone.length, 5)
        return Qt.rect(place.side === "left" ? box.x - 2 : box.x + box.width - 3, box.y + zone.from, 5, zone.length)
    }
    BesideZoneParts { id: zones }

    function pick(deviceId) {
        selected = deviceId
        picking = placeOf(deviceId) === null
    }
    function put(deviceId, spot) {
        picking = false
        selected = deviceId
        Preferences.putBeside(deviceId, spot.monitor, spot.side)
        refresh()
        Preferences.previewBesideZone(deviceId)
    }

    // What's being dragged, over everything else on the sheet.
    property var dragged: null
    property var nearSpot: null
    function dragTo(point) {
        const at = stage.mapFromItem(body, point.x, point.y)
        ghost.x = point.x - tileWidth / 2
        ghost.y = point.y - tileHeight / 2
        let best = 80
        let near = null
        for (const spot of spots) {
            const away = Math.hypot(spot.x + tileWidth / 2 - at.x, spot.y + tileHeight / 2 - at.y)
            if (away < best) {
                best = away
                near = spot
            }
        }
        nearSpot = near
    }
    function drop() {
        const device = dragged
        const spot = nearSpot
        dragged = null
        nearSpot = null
        if (device && spot)
            put(device.id, spot)
        else
            picking = selected.length > 0 && placeOf(selected) === null
    }

    // A device: at an edge, or under the monitors while it has none.
    component Tile: Rectangle {
        id: tile
        required property var device
        readonly property bool current: sheet.selected === device.id
        readonly property var place: sheet.placeOf(device.id)
        // Not there now, or turned off with a shortcut.
        readonly property bool away: !device.online || (place !== null && place.off)
        width: sheet.tileWidth
        height: sheet.tileHeight
        radius: Theme.radiusMd
        color: away ? "transparent" : current ? Theme.primaryContainer : Theme.secondaryContainer
        border.width: current ? 2 : away ? 1 : 0
        border.color: current ? Theme.primary : Theme.outlineVariant
        readonly property color ink: away ? Theme.surfaceContentVariant
            : current ? Theme.primaryContainerContent : Theme.secondaryContainerContent
        opacity: sheet.dragged !== null && sheet.dragged.id === device.id && !ghostly ? 0.35 : 1
        property bool ghostly: false
        activeFocusOnTab: !ghostly
        Accessible.role: Accessible.Button
        Accessible.name: device.name
        Accessible.description: {
            const spot = sheet.spotOf(place)
            return spot ? sheet.whereText(spot.monitor, spot.side) : ""
        }
        Accessible.onPressAction: sheet.pick(device.id)
        Keys.onPressed: (event) => {
            if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                return
            event.accepted = true
            if (!event.isAutoRepeat)
                sheet.pick(device.id)
        }
        Column {
            anchors.centerIn: parent
            width: parent.width - 10
            spacing: 3
            StrokeIcon {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 22
                height: 22
                path: tile.device.kind === "laptop" ? StrokeIcons.laptop
                    : tile.device.role === "pc" ? StrokeIcons.desktop : StrokeIcons.phone
                color: tile.ink
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                verbatim: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                elide: Text.ElideRight
                maximumLineCount: 2
                color: tile.ink
                text: tile.device.name
            }
        }
        FocusRing {}
        MouseArea {
            anchors.fill: parent
            enabled: !tile.ghostly
            cursorShape: Qt.OpenHandCursor
            // The sheet doesn't scroll away under a drag.
            preventStealing: true
            property point from
            onPressed: (mouse) => from = Qt.point(mouse.x, mouse.y)
            onPositionChanged: (mouse) => {
                if (sheet.dragged === null) {
                    if (Math.hypot(mouse.x - from.x, mouse.y - from.y) < 6)
                        return
                    sheet.selected = tile.device.id
                    sheet.picking = true
                    sheet.dragged = tile.device
                }
                sheet.dragTo(mapToItem(body, mouse.x, mouse.y))
            }
            onReleased: {
                if (sheet.dragged !== null)
                    sheet.drop()
                else
                    sheet.pick(tile.device.id)
            }
            onCanceled: {
                sheet.dragged = null
                sheet.nearSpot = null
                sheet.picking = false
            }
        }
    }

    Item {
        id: body
        width: parent.width
        height: column.height

        Column {
            id: column
            width: parent.width
            spacing: 14
            Txt { width: parent.width; text: qsTranslate("SettingsPage", "Around your monitors"); role: "headline"; wrapMode: Text.WordWrap }
            Txt {
                width: parent.width
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTranslate("SettingsPage", "Drag a device to the edge it sits at. Your mouse goes over there.")
            }

            // Sending from a Mac is new (#1807): off until a device is put here.
            Txt {
                objectName: "macIsNew"
                width: parent.width
                visible: sheet.onMac
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTranslate("SettingsPage", "This is new on the Mac. If the mouse gets stuck on the other device, press Control+Option+Esc.")
            }
            ListRow {
                objectName: "macMouseNotAllowed"
                width: parent.width
                visible: sheet.onMac && !sheet.allowed
                title: qsTranslate("SettingsPage", "Mouse and keyboard permission")
                description: qsTranslate("SettingsPage", "macOS has to let NectarLink use the mouse and keyboard first.")
                Button {
                    objectName: "macMouseAllow"
                    size: "sm"
                    variant: "tonal"
                    text: qsTranslate("SettingsPage", "Allow…")
                    onClicked: AppController.openAccessibilitySettings()
                }
            }

            Item {
                id: stage
                objectName: "monitorStage"
                width: parent.width
                height: 370
                // The monitors are where they are, in every language.
                LayoutMirroring.enabled: false
                LayoutMirroring.childrenInherit: true
                function focusTile(deviceId) {
                    for (let i = 0; i < placedTiles.count; i++) {
                        const tile = placedTiles.itemAt(i)
                        if (tile && tile.device.id === deviceId)
                            tile.forceActiveFocus(Qt.TabFocusReason)
                    }
                }

                Repeater {
                    model: sheet.layout.monitors
                    Rectangle {
                        id: monitor
                        required property var modelData
                        objectName: "monitor:" + modelData.id
                        readonly property rect box: sheet.onStage(modelData)
                        readonly property bool current: sheet.selectedMonitor === modelData.id
                        readonly property bool leftOut: Boolean(modelData.leftOut)
                        function pick() {
                            sheet.selected = ""
                            sheet.picking = false
                            sheet.selectedMonitor = modelData.id
                        }
                        x: box.x
                        y: box.y
                        width: box.width
                        height: box.height
                        radius: 6
                        color: leftOut ? "transparent" : Theme.surfaceContainerHighest
                        border.width: current ? 2 : 1
                        border.color: current ? Theme.primary : Theme.outlineVariant
                        activeFocusOnTab: true
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTranslate("SettingsPage", "Monitor %1").arg(modelData.number)
                        Accessible.description: leftOut ? qsTranslate("SettingsPage", "Left out") : ""
                        Accessible.onPressAction: pick()
                        Keys.onPressed: (event) => {
                            if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                                return
                            event.accepted = true
                            if (!event.isAutoRepeat)
                                pick()
                        }
                        TapHandler { onTapped: monitor.pick() }
                        FocusRing {}
                        Column {
                            anchors.centerIn: parent
                            width: parent.width - 12
                            Txt {
                                width: parent.width
                                horizontalAlignment: Text.AlignHCenter
                                role: "title"
                                muted: monitor.leftOut
                                text: monitor.modelData.number
                            }
                            Txt {
                                width: parent.width
                                visible: text.length > 0 && monitor.height > 52
                                horizontalAlignment: Text.AlignHCenter
                                role: "bodySmall"
                                muted: true
                                verbatim: true
                                elide: Text.ElideRight
                                maximumLineCount: 1
                                text: monitor.modelData.name || (monitor.modelData.main ? qsTranslate("SettingsPage", "Main") : "")
                            }
                        }
                    }
                }

                // Where the mouse crosses.
                Repeater {
                    model: {
                        const bars = []
                        for (const place of sheet.layout.places) {
                            for (const at of place.at)
                                bars.push({ box: sheet.crossing(place, at), off: place.off || !(sheet.deviceOf(place.device) || {}).online })
                        }
                        return bars
                    }
                    Rectangle {
                        required property var modelData
                        x: modelData.box.x
                        y: modelData.box.y
                        width: modelData.box.width
                        height: modelData.box.height
                        radius: 2.5
                        color: modelData.off ? Theme.outlineVariant : Theme.primary
                    }
                }

                // The ends of the picked device's zone, to drag along its edge.
                Repeater {
                    model: sheet.selected.length > 0 && !sheet.picking && info.spot !== null ? [true, false] : []
                    Rectangle {
                        id: end
                        required property bool modelData
                        objectName: modelData ? "zoneStart" : "zoneEnd"
                        // Both can be gone for a moment, as its monitor is.
                        readonly property var spot: info.spot || { monitor: "", side: "left" }
                        readonly property var on: sheet.monitorOf(spot.monitor) || { x: 0, y: 0, width: 0, height: 0 }
                        readonly property bool level: sheet.isLevel(spot.side)
                        readonly property var at: (info.place ? info.place.at : []).find((a) => a.monitor === spot.monitor) || { from: 0, to: 1 }
                        readonly property rect box: sheet.onStage(on)
                        readonly property real first: (level ? box.x : box.y) + (level ? box.width : box.height) * at.from
                        readonly property real length: (level ? box.width : box.height) * (at.to - at.from)
                        readonly property real along: first + length * (modelData ? sheet.ends.from : sheet.ends.to) / 100
                        readonly property real line: spot.side === "left" ? box.x : spot.side === "right" ? box.x + box.width
                            : spot.side === "top" ? box.y : box.y + box.height
                        x: (level ? along : line) - width / 2
                        y: (level ? line : along) - height / 2
                        z: 2
                        width: 14
                        height: 14
                        radius: 7
                        color: Theme.primary
                        border.width: 2
                        border.color: Theme.primaryContent
                        activeFocusOnTab: true
                        Accessible.role: Accessible.Slider
                        Accessible.name: modelData ? qsTranslate("SettingsPage", "Start of where the mouse crosses")
                            : qsTranslate("SettingsPage", "End of where the mouse crosses")
                        Accessible.description: (modelData ? sheet.ends.from : sheet.ends.to) + "%"
                        function step(by) {
                            sheet.moveEnd(modelData, (modelData ? sheet.ends.from : sheet.ends.to) + by)
                            sheet.keepEnds()
                        }
                        Keys.onPressed: (event) => {
                            const back = event.key === Qt.Key_Up || event.key === Qt.Key_Left
                            if (!back && event.key !== Qt.Key_Down && event.key !== Qt.Key_Right)
                                return
                            event.accepted = true
                            step(back ? -5 : 5)
                        }
                        FocusRing {}
                        MouseArea {
                            anchors.fill: parent
                            anchors.margins: -6
                            cursorShape: end.level ? Qt.SizeHorCursor : Qt.SizeVerCursor
                            preventStealing: true
                            onPositionChanged: (mouse) => {
                                const at = mapToItem(stage, mouse.x, mouse.y)
                                sheet.moveEnd(end.modelData, ((end.level ? at.x : at.y) - end.first) / end.length * 100)
                            }
                            onReleased: sheet.keepEnds()
                            onCanceled: sheet.dragging = null
                        }
                    }
                }

                // The free edges, while one is picked.
                Repeater {
                    model: sheet.spots
                    Rectangle {
                        id: slot
                        required property var modelData
                        objectName: "slot:" + modelData.monitor + ":" + modelData.side
                        readonly property bool near: sheet.nearSpot !== null
                            && sheet.nearSpot.monitor === modelData.monitor && sheet.nearSpot.side === modelData.side
                        x: modelData.x
                        y: modelData.y
                        width: sheet.tileWidth
                        height: sheet.tileHeight
                        radius: Theme.radiusMd
                        visible: sheet.picking
                        color: near || hover.hovered ? Theme.primaryContainer : "transparent"
                        border.width: near || hover.hovered || activeFocus ? 2 : 1.5
                        border.color: near || hover.hovered || activeFocus ? Theme.primary : Theme.surfaceContentVariant
                        // Only while it's visible: that's when one is picked.
                        activeFocusOnTab: true
                        Accessible.role: Accessible.Button
                        Accessible.name: sheet.whereText(modelData.monitor, modelData.side)
                        Accessible.onPressAction: sheet.put(sheet.selected, modelData)
                        Keys.onPressed: (event) => {
                            if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                                return
                            event.accepted = true
                            if (event.isAutoRepeat)
                                return
                            const device = sheet.selected
                            sheet.put(device, slot.modelData)
                            // The keyboard goes on from the device.
                            Qt.callLater(stage.focusTile, device)
                        }
                        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: sheet.put(sheet.selected, slot.modelData) }
                    }
                }

                Repeater {
                    id: placedTiles
                    model: sheet.devices.filter((d) => sheet.spotOf(sheet.placeOf(d.id)) !== null)
                    Tile {
                        required property var modelData
                        readonly property var spot: sheet.spotOf(sheet.placeOf(modelData.id)) || { x: 0, y: 0 }
                        objectName: "placed:" + modelData.id
                        device: modelData
                        x: spot.x
                        y: spot.y
                        // A free edge under it takes the click while one is picked.
                        z: sheet.picking && !current ? -1 : 1
                        Behavior on x { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic } }
                        Behavior on y { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic } }
                    }
                }
            }

            Flow {
                id: tray
                objectName: "monitorTray"
                width: parent.width
                spacing: 10
                visible: trayTiles.count > 0
                Repeater {
                    id: trayTiles
                    model: sheet.devices.filter((d) => sheet.spotOf(sheet.placeOf(d.id)) === null)
                    Tile {
                        required property var modelData
                        objectName: "tray:" + modelData.id
                        device: modelData
                    }
                }
            }

            // A monitor to keep out of it, like a small one in the PC's case.
            ListRow {
                objectName: "monitorUsed"
                width: parent.width
                readonly property var monitor: sheet.monitorOf(sheet.selectedMonitor)
                visible: monitor !== null
                title: monitor ? qsTranslate("SettingsPage", "Monitor %1").arg(monitor.number) : ""
                description: qsTranslate("SettingsPage", "Left out, no device can be at its edges. The mouse still moves onto it as always.")
                Toggle {
                    objectName: "monitorLeaveOut"
                    label: qsTranslate("SettingsPage", "Leave out")
                    checked: Boolean(sheet.monitorOf(sheet.selectedMonitor) && sheet.monitorOf(sheet.selectedMonitor).leftOut)
                    onToggled: (on) => {
                        Preferences.leaveOutMonitor(sheet.selectedMonitor, on)
                        sheet.refresh()
                    }
                }
            }

            Column {
                id: info
                width: parent.width
                visible: device !== null
                readonly property var device: sheet.deviceOf(sheet.selected)
                readonly property var place: sheet.placeOf(sheet.selected)
                readonly property var spot: sheet.spotOf(place)
                readonly property bool choosing: place === null || sheet.picking
                ListRow {
                    objectName: "monitorInfo"
                    width: parent.width
                    title: info.device ? info.device.name : ""
                    description: info.choosing ? qsTranslate("SettingsPage", "Pick an edge.")
                        : info.spot === null ? qsTranslate("SettingsPage", "Waits until its monitor is there, and not left out.")
                        : sheet.whereText(info.spot.monitor, info.spot.side)
                    reasonMuted: true
                    reason: info.choosing || !info.device ? ""
                        : info.place.off ? qsTranslate("SettingsPage", "Turned off with a shortcut.")
                        : sheet.isLevel(info.place.side) && AppController.peerTooOldForTop(info.device.id)
                        ? qsTranslate("SettingsPage", "Update NectarLink on it to use this edge.")
                        : !info.device.online ? qsTranslate("SettingsPage", "Not connected.") : ""
                    Row {
                        spacing: 4
                        Button {
                            objectName: "besideTurnOn"
                            size: "sm"
                            variant: "tonal"
                            visible: !info.choosing && info.place.off
                            text: qsTranslate("SettingsPage", "Turn on")
                            onClicked: Preferences.turnOnBeside(sheet.selected)
                        }
                        Button {
                            objectName: "besideMove"
                            size: "sm"
                            variant: "text"
                            visible: info.place !== null
                            text: info.choosing ? qsTranslate("SettingsPage", "Cancel") : qsTranslate("SettingsPage", "Move")
                            onClicked: sheet.picking = !sheet.picking
                        }
                        Button {
                            objectName: "besideTakeAway"
                            size: "sm"
                            variant: "text"
                            visible: !info.choosing
                            text: qsTranslate("SettingsPage", "Take away")
                            onClicked: {
                                const device = sheet.selected
                                sheet.selected = ""
                                Preferences.takeAwayBeside(device)
                            }
                        }
                    }
                }
                Divider { width: parent.width; visible: zoneRow.visible }
                ListRow {
                    id: zoneRow
                    width: parent.width
                    visible: !info.choosing
                    title: qsTranslate("SettingsPage", "Where the mouse crosses")
                    Segmented {
                        objectName: "besideZonePosition"
                        readonly property bool level: info.place !== null && sheet.isLevel(info.place.side)
                        options: [
                            { value: "whole", label: qsTranslate("SettingsPage", "Whole edge") },
                            { value: "top", label: level ? qsTranslate("SettingsPage", "Left") : qsTranslate("SettingsPage", "Top") },
                            { value: "middle", label: qsTranslate("SettingsPage", "Middle") },
                            { value: "bottom", label: level ? qsTranslate("SettingsPage", "Right") : qsTranslate("SettingsPage", "Bottom") }
                        ]
                        value: sheet.zone
                        onPicked: (position) => sheet.pickZone(position)
                    }
                }
            }
        }

        Tile {
            id: ghost
            ghostly: true
            device: sheet.dragged || ({ id: "", name: "", online: true, kind: "", role: "" })
            visible: sheet.dragged !== null
            z: 10
        }
    }
    footer: Button {
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        variant: "text"
        text: qsTranslate("SettingsPage", "Close")
        onClicked: sheet.close()
    }
}
