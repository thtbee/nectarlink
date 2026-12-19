// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Deck editor: configure pages of one-tap control tiles for paired phones,
// preview live PC states (volume, mic mute, media), and test actions locally.
Item {
    id: page
    property bool active: false
    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized
    readonly property bool liveActive: active && windowShown
    onLiveActiveChanged: DeckController.setPageActive(liveActive)
    Component.onCompleted: if (liveActive) DeckController.setPageActive(true)
    Component.onDestruction: DeckController.setPageActive(false)

    visible: active

    readonly property var tileStates: JSON.parse(DeckController.tileStatesJson || "{}")
    readonly property var pagesList: {
        try {
            const parsed = JSON.parse(DeckController.pagesJson)
            return Array.isArray(parsed) && parsed.length > 0 ? parsed : [{ id: "main", name: qsTr("Main"), tiles: [] }]
        } catch (e) {
            return [{ id: "main", name: qsTr("Main"), tiles: [] }]
        }
    }
    property int currentPageIndex: 0
    readonly property var currentPage: pagesList[Math.min(currentPageIndex, Math.max(0, pagesList.length - 1))] || { id: "main", name: qsTr("Main"), tiles: [] }
    readonly property var currentTiles: currentPage.tiles || []
    property int draggedTileIndex: -1
    // Where the dragged tile lands on release. The move happens only then:
    // changing the tiles mid-drag rebuilds the Repeater and ends the drag.
    property int dropTargetIndex: -1

    onPagesListChanged: {
        if (currentPageIndex >= pagesList.length)
            currentPageIndex = Math.max(0, pagesList.length - 1)
    }

    function iconPathFor(name, kind, on) {
        if (kind === "toggle" && name === "toggle")
            return on ? Icons.toggleOn : Icons.toggleOff
        if (kind === "media_play_pause" && DeckController.playing)
            return Icons.pause
        if (kind === "mic_mute" && DeckController.micState === 1)
            return Icons.micOff
        if ((kind === "volume_mute" || kind === "volume_up" || kind === "volume_down") && DeckController.muted)
            return Icons.soundOff
        switch (name) {
        case "play": return Icons.play
        case "pause": return Icons.pause
        case "skip_next":
        case "next": return Icons.skipNext
        case "skip_previous":
        case "prev": return Icons.skipPrevious
        case "volume_up": return Icons.volumeUp
        case "volume_down": return Icons.volumeDown
        case "volume_off":
        case "volume_mute": return Icons.soundOff
        case "mic": return Icons.mic
        case "mic_off": return Icons.micOff
        case "lock": return Icons.lock
        case "desktop": return Icons.desktop
        case "switch_window":
        case "window": return Icons.window
        case "screenshot":
        case "camera": return Icons.camera
        case "shortcut":
        case "keyboard": return Icons.keyboard
        case "globe": return Icons.globe
        case "text": return Icons.text
        case "app": return Icons.apps
        case "terminal": return Icons.terminal
        case "sparkle":
        case "bolt": return Icons.bolt
        case "star": return Icons.star
        case "power": return Icons.power
        case "toggle": return Icons.toggleOff
        case "restart": return Icons.refresh
        case "music": return Icons.music
        case "folder": return Icons.folder
        case "video": return Icons.video
        case "bell": return Icons.bell
        case "zoom_in": return Icons.zoomIn
        case "zoom_out": return Icons.zoomOut
        case "magnifier_off": return Icons.magnifierOff
        default: return Icons.deck
        }
    }

    function isTileHighlighted(kind, on) {
        if (kind === "toggle") return !!on
        if (kind === "media_play_pause") return DeckController.playing
        if (kind === "volume_mute") return DeckController.muted
        if (kind === "mic_mute") return DeckController.micState === 1
        return false
    }

    readonly property var iconChoices: [
        "play", "pause", "skip_next", "skip_previous",
        "volume_up", "volume_down", "volume_off", "mic",
        "mic_off", "lock", "desktop", "switch_window",
        "screenshot", "shortcut", "globe", "text",
        "app", "terminal", "bolt", "star",
        "power", "restart", "toggle",
        "zoom_in", "zoom_out", "magnifier_off"
    ]

    property bool onMac: Qt.platform.os === "osx"
    readonly property string macNote: qsTr("On macOS, Deck works locally only. Keyboard and media keys are unavailable.")
    readonly property var actionChoices: [
        { id: "media_play_pause", hidden: page.onMac, group: qsTr("Media"), label: qsTr("Play / pause") },
        { id: "media_previous", hidden: page.onMac,   group: qsTr("Media"), label: qsTr("Previous track") },
        { id: "media_next", hidden: page.onMac,       group: qsTr("Media"), label: qsTr("Next track") },
        { id: "volume_down",      group: qsTr("Audio"), label: qsTr("Volume down") },
        { id: "volume_up",        group: qsTr("Audio"), label: qsTr("Volume up") },
        { id: "volume_mute",      group: qsTr("Audio"), label: qsTr("Mute speaker") },
        { id: "mic_mute",         group: qsTr("Audio"), label: qsTr("Mute microphone") },
        { id: "show_desktop", hidden: page.onMac,     group: qsTr("System"), label: Qt.platform.os === "linux" ? qsTr("Show desktop (Super+D)") : qsTr("Show desktop (Win+D)") },
        { id: "switch_window", hidden: page.onMac,    group: qsTr("System"), label: qsTr("Switch window (Alt+Tab)") },
        { id: "screenshot", hidden: page.onMac,       group: qsTr("System"), label: Qt.platform.os === "linux" ? qsTr("Screenshot") : qsTr("Screenshot (Win+Shift+S)") },
        { id: "lock_pc",          group: qsTr("System"), label: qsTr("Lock PC") },
        { id: "screen_off",       group: qsTr("System"), label: qsTr("Turn the screens off"), hidden: !DeckController.canScreenOff() },
        // The screen magnifier: not on macOS, which takes no input from the phone yet.
        { id: "zoom_in",          group: qsTr("System"), label: qsTr("Zoom in (magnifier)"), hidden: page.onMac },
        { id: "zoom_out",         group: qsTr("System"), label: qsTr("Zoom out (magnifier)"), hidden: page.onMac },
        { id: "magnifier_off",    group: qsTr("System"), label: qsTr("Magnifier off"), hidden: page.onMac },
        { id: "shortcut", hidden: page.onMac,         group: qsTr("Custom"), label: qsTr("Keyboard shortcut") },
        { id: "open_url",         group: qsTr("Custom"), label: qsTr("Open website") },
        { id: "type_text", hidden: page.onMac,        group: qsTr("Custom"), label: qsTr("Type text snippet") },
        { id: "launch_app",       group: qsTr("Apps"),   label: page.onMac ? qsTr("Launch app") : Qt.platform.os === "linux" ? qsTr("Launch application (.desktop / binary)") : qsTr("Launch application (.exe / .lnk)") },
        { id: "run_command",      group: qsTr("Apps"),   label: qsTr("Run shell command") },
        { id: "macro",            group: qsTr("Custom"), label: qsTr("Macro (several actions)") },
        { id: "toggle",           group: qsTr("Custom"), label: qsTr("On / off (two actions in turn)") },
        // Not on macOS yet: the Mac app doesn't restart or shut down the Mac.
        { id: "restart_pc",       group: qsTr("Power"),  label: qsTr("Restart PC"), hidden: page.onMac },
        { id: "shut_down_pc",     group: qsTr("Power"),  label: qsTr("Shut down PC"), hidden: page.onMac }
    ]
    readonly property var availableChoices: actionChoices.filter(c => !c.hidden)
    // What a macro step can be: the plain actions (#490).
    readonly property var stepChoices: availableChoices.filter(c => c.id !== "macro" && c.id !== "toggle" && c.id !== "restart_pc" && c.id !== "shut_down_pc")
    function choiceLabel(kind) {
        const c = actionChoices.find(x => x.id === kind)
        return c && !c.hidden ? c.label : kind
    }

    // Test runs the saved tile, not the changes in the open editor.
    function canTest(tile) {
        if (!tile || tile.kind === "restart_pc" || tile.kind === "shut_down_pc")
            return false
        if (!onMac)
            return true
        if (tile.kind !== "macro" && tile.kind !== "toggle")
            return stepChoices.some(c => c.id === tile.kind)
        try {
            const steps = JSON.parse(tile.param)
            return steps.every(s => s && stepChoices.some(c => c.id === s.kind))
        } catch (e) {
            return false
        }
    }

    function openAddTile() {
        editorSheet.tileId = ""
        const initial = onMac ? "volume_up" : "shortcut"
        editorSheet.actionKind = initial
        editorSheet.tileLabel = DeckController.defaultLabelFor(initial)
        editorSheet.labelCustomized = false
        editorSheet.tileIcon = DeckController.defaultIconFor(initial)
        editorSheet.tileColor = DeckController.defaultColorFor(initial)
        editorSheet.paramValue = onMac ? "" : "c"
        editorSheet.modCtrl = !onMac
        editorSheet.modAlt = false
        editorSheet.modShift = false
        editorSheet.modWin = false
        editorSheet.macroSteps = []
        editorSheet.tileImage = ""
        editorSheet.tileImageUrl = ""
        editorSheet.choosingImage = false
        editorSheet.errorText = ""
        editorSheet.open()
    }

    function openEditTile(tile) {
        editorSheet.tileId = tile.id
        editorSheet.actionKind = tile.kind
        editorSheet.tileLabel = tile.label
        editorSheet.labelCustomized = true
        editorSheet.tileIcon = tile.icon
        editorSheet.tileColor = tile.color
        editorSheet.paramValue = tile.param || ""
        editorSheet.modCtrl = !!tile.ctrl
        editorSheet.modAlt = !!tile.alt
        editorSheet.modShift = !!tile.shift
        editorSheet.modWin = !!tile.win
        let steps = []
        if (tile.kind === "macro" || tile.kind === "toggle") {
            try { steps = JSON.parse(tile.param || "[]") } catch (e) { steps = [] }
        }
        editorSheet.macroSteps = steps
        editorSheet.tileImage = tile.image || ""
        editorSheet.tileImageUrl = tile.imageUrl || ""
        editorSheet.choosingImage = false
        editorSheet.errorText = ""
        editorSheet.open()
    }

    // A picture for the tile instead of its icon (#490).
    FileDialog {
        id: imagePicker
        title: qsTr("Choose a picture")
        nameFilters: [qsTr("Pictures (*.png *.jpg *.jpeg *.bmp *.gif *.webp)")]
        onAccepted: {
            editorSheet.errorText = ""
            editorSheet.choosingImage = true
            DeckController.chooseImage(selectedFile.toString())
        }
    }

    Connections {
        target: DeckController
        function onImageChosen(id, url, error) {
            if (!editorSheet.choosingImage)
                return
            editorSheet.choosingImage = false
            if (error.length > 0) {
                editorSheet.errorText = error
            } else {
                editorSheet.tileImage = id
                editorSheet.tileImageUrl = url
            }
        }
    }

    FileDialog {
        id: appFilePicker
        title: qsTr("Choose an application or shortcut")
        nameFilters: page.onMac ? [qsTr("All files (*)")] : Qt.platform.os === "linux"
            ? [qsTr("Applications and launchers (*.desktop *.AppImage *)"), qsTr("All files (*)")]
            : [qsTr("Applications and shortcuts (*.exe *.lnk)")]
        onAccepted: {
            const localPath = DeckController.urlToLocalPath(selectedFile.toString())
            if (localPath.length > 0) {
                editorSheet.paramValue = localPath
                if (!editorSheet.labelCustomized || editorSheet.tileLabel.length === 0 || editorSheet.tileLabel === qsTr("Launch app")) {
                    const parts = localPath.split(/[\\/]/)
                    const file = parts[parts.length - 1] || ""
                    const stem = file.replace(/\.(exe|lnk|desktop|appimage)$/i, "")
                    if (stem.length > 0)
                        editorSheet.tileLabel = stem
                }
            }
        }
    }

    ScrollRail { flick: deckFlick }
    Flickable {
        id: deckFlick
        anchors.fill: parent
        contentHeight: mainCol.height + Theme.contentPadding * 2
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        Column {
            id: mainCol
            width: Math.min(960, parent.width - Theme.contentPadding * 2)
            x: Math.max(Theme.contentPadding, (parent.width - width) / 2)
            y: Theme.contentPadding
            spacing: Theme.gutter

            // ---- Header & Live PC Status ----
            DeckHeaderCard {
                page: page
                resetConfirmSheet: resetConfirmSheet
                width: parent.width
                Column {
                    width: parent.width
                    spacing: 14

                    Row {
                        width: parent.width
                        spacing: 12
                        Column {
                            width: parent.width - headerActions.width - 12
                            spacing: 4
                            Txt { text: qsTr("Control Deck"); role: "title" }
                            Txt {
                                width: parent.width
                                wrapMode: Text.WordWrap
                                role: "bodySmall"
                                muted: true
                                text: page.onMac ? page.macNote : qsTr("Drag to reorder · click to edit.")
                            }
                        }
                        Row {
                            id: headerActions
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 8
                            Button {
                                variant: "outline"
                                size: "sm"
                                iconPath: Icons.refresh
                                text: qsTr("Reset defaults")
                                onClicked: resetConfirmSheet.open()
                            }
                            Button {
                                variant: "fill"
                                size: "sm"
                                iconPath: Icons.plus
                                text: qsTr("Add tile")
                                onClicked: page.openAddTile()
                            }
                        }
                    }

                    Divider { width: parent.width }

                    // Live status summary showing what phones see right now
                    Flow {
                        width: parent.width
                        spacing: 16

                        Row {
                            spacing: 6
                            Icon {
                                anchors.verticalCenter: parent.verticalCenter
                                size: 18
                                name: DeckController.muted ? Icons.soundOff : Icons.speaker
                                color: Theme.surfaceContentVariant
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                role: "bodySmall"
                                muted: true
                                text: DeckController.muted
                                    ? qsTr("Speaker muted (%1%)").arg(DeckController.volume)
                                    : qsTr("Speaker %1%").arg(DeckController.volume)
                            }
                        }
                        Row {
                            spacing: 6
                            Icon {
                                anchors.verticalCenter: parent.verticalCenter
                                size: 18
                                name: DeckController.micState === 1 ? Icons.micOff : Icons.mic
                                color: Theme.surfaceContentVariant
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                role: "bodySmall"
                                muted: true
                                text: DeckController.micState === 1 ? qsTr("Mic muted")
                                    : DeckController.micState === 0 ? qsTr("Mic live")
                                    : qsTr("No mic")
                            }
                        }
                        Row {
                            visible: !page.onMac
                            spacing: 6
                            Icon {
                                anchors.verticalCenter: parent.verticalCenter
                                size: 18
                                name: DeckController.playing ? Icons.play : Icons.pause
                                filled: true
                                color: Theme.surfaceContentVariant
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                role: "bodySmall"
                                muted: true
                                text: DeckController.playing ? qsTr("Media playing") : qsTr("Media paused")
                            }
                        }
                    }
                }
            }

            // ---- Page Tabs & Page Management ----
            DeckPageTabs {
                page: page
                pageNameSheet: pageNameSheet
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
                        text: qsTr("New page")
                        onClicked: {
                            pageNameSheet.isNew = true
                            pageNameSheet.pageNameInput.text = qsTr("Page %1").arg(page.pagesList.length + 1)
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
                        text: qsTr("Rename page")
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
                        text: qsTr("Delete page")
                        onClicked: DeckController.removePage(page.currentPage.id)
                    }
                }
            }

            // ---- Tile Grid (Phone Preview & Interactive Editor) ----
            DeckTileGrid {
                id: tileGrid
                page: page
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
                                    Accessible.name: qsTr("Test %1").arg(tileSlot.modelData.label)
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
                    Accessible.name: qsTr("Add tile")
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
                            text: qsTr("Add tile")
                            role: "bodySmall"
                            muted: true
                        }
                    }
                    HoverHandler { id: addHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: page.openAddTile() }
                }
            }
        }
    }

    // ---- Add / Edit Tile Sheet ----
    DeckEditorSheet {
        id: editorSheet
        page: page
        imagePicker: imagePicker
        appFilePicker: appFilePicker
        cardWidth: 680

        property string tileId: ""
        property string actionKind: "shortcut"
        property string tileLabel: ""
        property bool labelCustomized: false
        property string tileIcon: "keyboard"
        property string tileColor: "amber"
        property string paramValue: ""
        property bool modCtrl: false
        property bool modAlt: false
        property bool modShift: false
        property bool modWin: false
        property string errorText: ""
        // The ID and file: URL of the tile's picture, shown instead of its
        // icon, or "" (#490); choosingImage while a chosen file is prepared.
        property string tileImage: ""
        property string tileImageUrl: ""
        property bool choosingImage: false
        // A macro's steps while it's edited; saved as JSON in paramValue (#490).
        // An on/off tile's two actions too (#640): always two places, on then
        // off, null until chosen.
        property var macroSteps: []
        readonly property bool isToggle: actionKind === "toggle"
        // The on/off place to fill next, or -1 when both are chosen.
        readonly property int toggleGap: !isToggle ? -1 : (!macroSteps[0] ? 0 : (!macroSteps[1] ? 1 : -1))

        function setSteps(steps) { macroSteps = steps; paramValue = JSON.stringify(steps) }
        function addStep(kind) {
            const step = { kind: kind, param: kind === "shortcut" ? "c" : kind === "open_url" ? "https://" : "",
                           ctrl: kind === "shortcut", alt: false, shift: false, win: false, delay: 0 }
            const steps = macroSteps.slice()
            if (isToggle) {
                while (steps.length < 2) steps.push(null)
                steps[toggleGap] = step
            } else {
                steps.push(step)
            }
            setSteps(steps)
        }
        function changeStep(i, field, value) {
            const steps = macroSteps.slice()
            const s = Object.assign({}, steps[i])
            s[field] = value
            steps[i] = s
            setSteps(steps)
        }
        function moveStep(i, by) {
            const j = i + by
            if (j < 0 || j >= macroSteps.length) return
            const steps = macroSteps.slice()
            const s = steps[i]
            steps[i] = steps[j]
            steps[j] = s
            setSteps(steps)
        }
        function removeStep(i) {
            const steps = macroSteps.slice()
            if (isToggle)
                steps[i] = null
            else
                steps.splice(i, 1)
            setSteps(steps)
        }

        function selectKind(kind) {
            // Another kind of action: the last one's value and keys don't carry over.
            if (kind !== actionKind) {
                paramValue = ""
                macroSteps = []
                modCtrl = false
                modAlt = false
                modShift = false
                modWin = false
            }
            actionKind = kind
            if (!labelCustomized || tileLabel.trim().length === 0) {
                tileLabel = DeckController.defaultLabelFor(kind)
            }
            tileIcon = DeckController.defaultIconFor(kind)
            tileColor = DeckController.defaultColorFor(kind)
            errorText = ""
            if (kind === "shortcut" && paramValue.length === 0) {
                paramValue = "c"
                modCtrl = true
            } else if (kind === "open_url" && paramValue.length === 0) {
                paramValue = "https://"
            }
            if (kind === "macro")
                setSteps(macroSteps)
            else if (kind === "toggle")
                setSteps(macroSteps.length === 2 ? macroSteps : [null, null])
        }

        Column {
            width: parent.width
            spacing: 10

            // Sheet Header + Live Tile Preview
            Row {
                width: parent.width
                spacing: 14

                Column {
                    width: parent.width - previewBox.width - 14
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 4
                    Txt {
                        text: editorSheet.tileId.length === 0 ? qsTr("Add tile") : qsTr("Edit tile")
                        role: "headline"
                    }
                    Txt {
                        width: parent.width
                        wrapMode: Text.WordWrap
                        role: "bodySmall"
                        muted: true
                        text: page.onMac ? page.macNote : qsTr("Phones see only each tile's label, icon and picture. Paths and commands stay on this PC.")
                    }
                }

                // Live miniature tile preview
                Rectangle {
                    id: previewBox
                    width: 148; height: 68
                    radius: Theme.radiusMd
                    color: Theme.graphite ? "transparent" : Theme.tileColor
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.outlineVariant

                    DeckBadge {
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        y: 10
                        width: 24; height: 24
                        color: Theme.graphite ? Theme.surfaceContainerHigh : Theme.secondaryContainer
                        imageUrl: editorSheet.tileImageUrl
                        iconSize: Theme.iconXs
                        iconPath: page.iconPathFor(editorSheet.tileIcon, editorSheet.actionKind)
                        iconColor: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                    }
                    Txt {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        anchors.margins: 10
                        text: editorSheet.tileLabel.length > 0 ? editorSheet.tileLabel : DeckController.defaultLabelFor(editorSheet.actionKind)
                        role: "bodySmall"
                        weight: Font.DemiBold
                        elide: Text.ElideRight
                        color: Theme.surfaceContent
                    }
                }
            }

            Divider { width: parent.width }

            // Action Picker
            Column {
                width: parent.width
                spacing: 6
                Txt { text: qsTr("Action"); role: "label"; muted: true }
                Flow {
                    id: actionFlow
                    width: parent.width
                    spacing: 6

                    Repeater {
                        model: page.availableChoices
                        delegate: Chip {
                            required property var modelData
                            interactive: true
                            selected: editorSheet.actionKind === modelData.id
                            text: modelData.label
                            onClicked: editorSheet.selectKind(modelData.id)
                        }
                    }
                }
            }

            // Parameter inputs for parameterized actions
            Column {
                width: parent.width
                spacing: 6
                visible: (!page.onMac && editorSheet.actionKind === "shortcut")
                      || editorSheet.actionKind === "open_url"
                      || (!page.onMac && editorSheet.actionKind === "type_text")
                      || editorSheet.actionKind === "launch_app"
                      || editorSheet.actionKind === "run_command"

                // Modifiers for Shortcut
                Row {
                    visible: editorSheet.actionKind === "shortcut"
                    spacing: 8
                    Chip {
                        interactive: true
                        selected: editorSheet.modCtrl
                        text: qsTr("Ctrl")
                        onClicked: editorSheet.modCtrl = !editorSheet.modCtrl
                    }
                    Chip {
                        interactive: true
                        selected: editorSheet.modAlt
                        text: qsTr("Alt")
                        onClicked: editorSheet.modAlt = !editorSheet.modAlt
                    }
                    Chip {
                        interactive: true
                        selected: editorSheet.modShift
                        text: qsTr("Shift")
                        onClicked: editorSheet.modShift = !editorSheet.modShift
                    }
                    Chip {
                        interactive: true
                        selected: editorSheet.modWin
                        text: Qt.platform.os === "linux" ? qsTr("Super") : qsTr("Win")
                        onClicked: editorSheet.modWin = !editorSheet.modWin
                    }
                }

                Txt {
                    role: "bodySmall"
                    muted: true
                    text: editorSheet.actionKind === "shortcut" ? qsTr("Key (e.g. c, v, z, f5, tab, enter, space, escape, up, down):")
                        : editorSheet.actionKind === "open_url" ? qsTr("Website address (https://…):")
                        : editorSheet.actionKind === "type_text" ? qsTr("Text snippet to type:")
                        : editorSheet.actionKind === "launch_app" ? (page.onMac ? qsTr("Launch app") : Qt.platform.os === "linux" ? qsTr("Application or launcher path (/usr/bin/…, .desktop, or .AppImage):") : qsTr("Application or shortcut path (.exe or .lnk):"))
                        : qsTr("Shell command to run on this PC:")
                }

                Row {
                    width: parent.width
                    spacing: 8

                    Rectangle {
                        width: editorSheet.actionKind === "launch_app" ? parent.width - browseBtn.width - 8 : parent.width
                        height: 36
                        radius: Theme.radiusSm
                        color: Theme.surfaceContainerHigh
                        border.width: paramInput.activeFocus ? 2 : 1
                        border.color: paramInput.activeFocus ? Theme.primary : Theme.outlineVariant

                        TextInput {
                            id: paramInput
                            anchors.fill: parent
                            anchors.leftMargin: 12
                            anchors.rightMargin: 12
                            verticalAlignment: TextInput.AlignVCenter
                            clip: true
                            color: Theme.surfaceContent
                            selectionColor: Theme.primaryContainer
                            selectedTextColor: Theme.primaryContainerContent
                            font.family: editorSheet.actionKind === "run_command" || editorSheet.actionKind === "shortcut"
                                ? Theme.fontMono : Theme.fontUi
                            font.pixelSize: Theme.textPx(13)
                            renderType: Theme.textRenderType
                            text: editorSheet.paramValue
                            onTextEdited: editorSheet.paramValue = text
                            Accessible.name: qsTr("Action parameter")
                        }
                    }

                    Button {
                        id: browseBtn
                        visible: editorSheet.actionKind === "launch_app"
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.folder
                        text: qsTr("Browse…")
                        onClicked: appFilePicker.open()
                    }
                }

                Txt {
                    visible: !page.onMac && editorSheet.actionKind === "run_command"
                    width: parent.width
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    color: Theme.warning
                    text: qsTr("Settings › Control › Run Deck shell commands")
                }
            }

            // A macro's steps (#490): each an action, then a wait before the next.
            // An on/off tile's two actions use the same rows (#640).
            Column {
                width: parent.width
                spacing: 6
                visible: editorSheet.actionKind === "macro" || editorSheet.isToggle

                Txt {
                    width: parent.width
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    muted: true
                    visible: !page.onMac || !editorSheet.isToggle
                    text: editorSheet.isToggle
                        ? qsTr("Each press runs one, then the other the next time. The tile on the phone shows whether it's on.")
                        : qsTr("The steps run in order. Up to 16, with up to 10 seconds of waiting after each and 30 in all.")
                }

                Repeater {
                    model: editorSheet.macroSteps
                    delegate: Rectangle {
                        id: stepRow
                        required property var modelData
                        required property int index
                        // An on/off place not chosen yet has no row.
                        readonly property bool chosen: !!modelData
                        readonly property string kind: chosen ? modelData.kind : ""
                        readonly property bool hasParam: kind === "shortcut" || kind === "open_url"
                            || kind === "type_text" || kind === "launch_app" || kind === "run_command"
                        visible: chosen
                        width: parent.width
                        height: chosen ? stepCol.implicitHeight + 16 : 0
                        radius: Theme.radiusSm
                        color: Theme.surfaceContainerHigh

                        Column {
                            id: stepCol
                            anchors.left: parent.left
                            anchors.leftMargin: 10
                            y: 8
                            width: parent.width - 20
                            spacing: 6

                            Row {
                                width: parent.width
                                spacing: 4
                                Txt {
                                    width: parent.width - stepButtons.width - 4
                                    anchors.verticalCenter: parent.verticalCenter
                                    elide: Text.ElideRight
                                    role: "label"
                                    text: !editorSheet.isToggle
                                        ? qsTr("%1. %2").arg(stepRow.index + 1).arg(page.choiceLabel(stepRow.kind))
                                        : stepRow.index === 0
                                            ? qsTr("Turning on: %1").arg(page.choiceLabel(stepRow.kind))
                                            : qsTr("Turning off: %1").arg(page.choiceLabel(stepRow.kind))
                                }
                                Row {
                                    id: stepButtons
                                    spacing: 0
                                    IconButton {
                                        visible: !editorSheet.isToggle
                                        iconPath: Icons.chevronUp
                                        label: qsTr("Move step up")
                                        enabled: stepRow.index > 0
                                        onClicked: editorSheet.moveStep(stepRow.index, -1)
                                    }
                                    IconButton {
                                        visible: !editorSheet.isToggle
                                        iconPath: Icons.chevronDown
                                        label: qsTr("Move step down")
                                        enabled: stepRow.index < editorSheet.macroSteps.length - 1
                                        onClicked: editorSheet.moveStep(stepRow.index, 1)
                                    }
                                    IconButton {
                                        iconPath: Icons.close
                                        label: editorSheet.isToggle ? qsTr("Choose another action") : qsTr("Remove step")
                                        onClicked: editorSheet.removeStep(stepRow.index)
                                    }
                                }
                            }

                            Row {
                                visible: !page.onMac && stepRow.kind === "shortcut"
                                spacing: 6
                                Chip {
                                    interactive: true
                                    selected: !!stepRow.modelData.ctrl
                                    text: qsTr("Ctrl")
                                    onClicked: editorSheet.changeStep(stepRow.index, "ctrl", !stepRow.modelData.ctrl)
                                }
                                Chip {
                                    interactive: true
                                    selected: !!stepRow.modelData.alt
                                    text: qsTr("Alt")
                                    onClicked: editorSheet.changeStep(stepRow.index, "alt", !stepRow.modelData.alt)
                                }
                                Chip {
                                    interactive: true
                                    selected: !!stepRow.modelData.shift
                                    text: qsTr("Shift")
                                    onClicked: editorSheet.changeStep(stepRow.index, "shift", !stepRow.modelData.shift)
                                }
                                Chip {
                                    interactive: true
                                    selected: !!stepRow.modelData.win
                                    text: Qt.platform.os === "linux" ? qsTr("Super") : qsTr("Win")
                                    onClicked: editorSheet.changeStep(stepRow.index, "win", !stepRow.modelData.win)
                                }
                            }

                            Row {
                                width: parent.width
                                spacing: 8
                                Rectangle {
                                    visible: stepRow.hasParam && (!page.onMac || page.canTest(stepRow.modelData))
                                    width: parent.width - (waitBox.visible ? waitBox.width + 8 : 0)
                                    height: 32
                                    radius: Theme.radiusSm
                                    color: Theme.surfaceContainer
                                    border.width: stepParam.activeFocus ? 2 : 1
                                    border.color: stepParam.activeFocus ? Theme.primary : Theme.outlineVariant
                                    TextInput {
                                        id: stepParam
                                        anchors.fill: parent
                                        anchors.leftMargin: 10
                                        anchors.rightMargin: 10
                                        verticalAlignment: TextInput.AlignVCenter
                                        clip: true
                                        color: Theme.surfaceContent
                                        selectionColor: Theme.primaryContainer
                                        selectedTextColor: Theme.primaryContainerContent
                                        font.family: stepRow.kind === "run_command" || stepRow.kind === "shortcut"
                                            ? Theme.fontMono : Theme.fontUi
                                        font.pixelSize: Theme.textPx(13)
                                        renderType: Theme.textRenderType
                                        text: stepRow.modelData.param || ""
                                        onEditingFinished: {
                                            if (text !== (stepRow.modelData.param || ""))
                                                editorSheet.changeStep(stepRow.index, "param", text)
                                        }
                                        Accessible.name: qsTr("Step %1 value").arg(stepRow.index + 1)
                                    }
                                }
                                Row {
                                    id: waitBox
                                    spacing: 6
                                    visible: !editorSheet.isToggle && stepRow.index < editorSheet.macroSteps.length - 1
                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "bodySmall"
                                        muted: true
                                        text: qsTr("then wait")
                                    }
                                    Rectangle {
                                        width: 56
                                        height: 32
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainer
                                        border.width: waitInput.activeFocus ? 2 : 1
                                        border.color: waitInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                        TextInput {
                                            id: waitInput
                                            anchors.fill: parent
                                            anchors.leftMargin: 8
                                            anchors.rightMargin: 8
                                            verticalAlignment: TextInput.AlignVCenter
                                            horizontalAlignment: TextInput.AlignRight
                                            color: Theme.surfaceContent
                                            font.family: Theme.fontUi
                                            font.variableAxes: Theme.fieldAxes
                                            font.pixelSize: Theme.textPx(13)
                                            renderType: Theme.textRenderType
                                            text: ((stepRow.modelData.delay || 0) / 1000).toString()
                                            onEditingFinished: {
                                                const seconds = Number(text.replace(",", "."))
                                                const ms = Math.round(Math.min(10, Math.max(0, isNaN(seconds) ? 0 : seconds)) * 1000)
                                                if (ms !== (stepRow.modelData.delay || 0))
                                                    editorSheet.changeStep(stepRow.index, "delay", ms)
                                                else
                                                    text = (ms / 1000).toString()
                                            }
                                            Accessible.name: qsTr("Seconds to wait after step %1").arg(stepRow.index + 1)
                                        }
                                    }
                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "bodySmall"
                                        muted: true
                                        text: qsTr("seconds")
                                    }
                                }
                            }
                        }
                    }
                }

                Txt {
                    visible: editorSheet.isToggle ? editorSheet.toggleGap >= 0 : editorSheet.macroSteps.length < 16
                    text: editorSheet.isToggle
                        ? (editorSheet.toggleGap === 0 ? qsTr("Choose what turning it on does:") : qsTr("Choose what turning it off does:"))
                        : editorSheet.macroSteps.length === 0 ? qsTr("Add a step:") : qsTr("Add another step:")
                    role: "bodySmall"
                    muted: true
                }
                Flow {
                    visible: editorSheet.isToggle ? editorSheet.toggleGap >= 0 : editorSheet.macroSteps.length < 16
                    width: parent.width
                    spacing: 6
                    Repeater {
                        model: page.stepChoices
                        delegate: Chip {
                            required property var modelData
                            interactive: true
                            text: modelData.label
                            onClicked: editorSheet.addStep(modelData.id)
                        }
                    }
                }
                Txt {
                    visible: !page.onMac && editorSheet.macroSteps.some(s => s && s.kind === "run_command")
                    width: parent.width
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    color: Theme.warning
                    text: qsTr("Settings › Control › Run Deck shell commands")
                }
            }

            Txt {
                visible: !page.onMac && (editorSheet.actionKind === "restart_pc" || editorSheet.actionKind === "shut_down_pc")
                width: parent.width
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: qsTr("The phone asks before it does it. Apps with unsaved work can still stop it.")
            }

            // Tile Label Input
            Column {
                width: parent.width
                spacing: 6
                Txt { text: qsTr("Label"); role: "label"; muted: true }
                Rectangle {
                    width: parent.width
                    height: 36
                    radius: Theme.radiusSm
                    color: Theme.surfaceContainerHigh
                    border.width: labelInput.activeFocus ? 2 : 1
                    border.color: labelInput.activeFocus ? Theme.primary : Theme.outlineVariant

                    TextInput {
                        id: labelInput
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 12
                        verticalAlignment: TextInput.AlignVCenter
                        clip: true
                        color: Theme.surfaceContent
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.primaryContainerContent
                        font.family: Theme.fontUi
                        font.variableAxes: Theme.fieldAxes
                        font.pixelSize: Theme.textPx(14)
                        renderType: Theme.textRenderType
                        text: editorSheet.tileLabel
                        onTextEdited: {
                            editorSheet.tileLabel = text
                            editorSheet.labelCustomized = true
                        }
                        Accessible.name: qsTr("Tile label")
                    }
                }
            }

            // Icon Picker
            Column {
                width: parent.width
                spacing: 6
                Txt { text: qsTr("Icon"); role: "label"; muted: true }
                Flow {
                    width: parent.width
                    spacing: 5
                    Repeater {
                        model: page.iconChoices
                        delegate: Rectangle {
                            id: iconCell
                            required property string modelData
                            readonly property bool chosen: editorSheet.tileIcon === modelData
                            width: 27; height: 27
                            radius: Theme.radiusSm
                            activeFocusOnTab: true
                            color: chosen ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                            border.width: chosen || Theme.focusVisible(iconCell) ? 2 : 0
                            border.color: Theme.primary
                            Accessible.role: Accessible.RadioButton
                            Accessible.name: modelData
                            Accessible.checked: chosen
                            Accessible.onPressAction: editorSheet.tileIcon = modelData
                            Keys.onPressed: (event) => {
                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                    editorSheet.tileIcon = modelData
                                    event.accepted = true
                                }
                            }
                            Icon {
                                anchors.centerIn: parent
                                size: 18
                                name: page.iconPathFor(modelData, "")
                                color: chosen ? Theme.secondaryContainerContent : Theme.surfaceContent
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: editorSheet.tileIcon = modelData }
                        }
                    }
                }
            }

            // Picture: shown instead of the icon, here and on phones (#490).
            Column {
                width: parent.width
                spacing: 6
                Txt { text: qsTr("Picture"); role: "label"; muted: true }
                Row {
                    spacing: 8
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTr("Choose…")
                        busy: editorSheet.choosingImage
                        onClicked: imagePicker.open()
                    }
                    Button {
                        visible: editorSheet.tileImage.length > 0 && !editorSheet.choosingImage
                        variant: "text"
                        size: "sm"
                        text: qsTr("Remove")
                        onClicked: {
                            editorSheet.tileImage = ""
                            editorSheet.tileImageUrl = ""
                        }
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        role: "bodySmall"
                        muted: true
                        text: editorSheet.choosingImage ? qsTr("Getting the picture ready…")
                            : !page.onMac && editorSheet.tileImage.length > 0 ? qsTr("Shown instead of the icon, here and on phones.")
                            : qsTr("Optional. Square pictures look best.")
                    }
                }
            }

            Txt {
                visible: editorSheet.errorText.length > 0
                width: parent.width
                wrapMode: Text.WordWrap
                role: "bodySmall"
                color: Theme.error
                text: editorSheet.errorText
            }

            // Sheet Actions
            Item {
                width: parent.width
                height: 38

                Row {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 8
                    visible: editorSheet.tileId.length > 0

                    Button {
                        variant: "outline"
                        size: "sm"
                        iconPath: Icons.trash
                        text: qsTr("Delete")
                        onClicked: {
                            DeckController.removeTile(page.currentPage.id, editorSheet.tileId)
                            editorSheet.close()
                        }
                    }
                    Button {
                        // Testing one of these would really restart or shut down this PC.
                        visible: page.canTest(page.currentTiles.find(tile => tile.id === editorSheet.tileId))
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.bolt
                        text: qsTr("Test")
                        onClicked: DeckController.testTile(editorSheet.tileId)
                    }
                }

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 8

                    Button {
                        variant: "text"
                        text: qsTr("Cancel")
                        onClicked: editorSheet.close()
                    }
                    Button {
                        variant: "fill"
                        text: qsTr("Save")
                        // Not before a chosen picture is ready.
                        enabled: !editorSheet.choosingImage
                        onClicked: {
                            const err = DeckController.saveTile(
                                page.currentPage.id,
                                editorSheet.tileId,
                                editorSheet.tileLabel,
                                editorSheet.tileIcon,
                                editorSheet.tileColor,
                                editorSheet.actionKind,
                                editorSheet.paramValue,
                                editorSheet.modCtrl,
                                editorSheet.modAlt,
                                editorSheet.modShift,
                                editorSheet.modWin,
                                editorSheet.tileImage
                            )
                            if (err.length > 0) {
                                editorSheet.errorText = err
                            } else {
                                editorSheet.close()
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- Add / Rename Page Sheet ----
    DeckPageNameSheet {
        id: pageNameSheet
        page: page
        property alias pageNameInput: pageNameInput
        property bool isNew: true
        cardWidth: 380

        function submitPageName() {
            const trimmed = pageNameInput.text.trim()
            if (trimmed.length === 0) return
            if (pageNameSheet.isNew) {
                DeckController.addPage(trimmed)
                page.currentPageIndex = page.pagesList.length - 1
            } else {
                DeckController.renamePage(page.currentPage.id, trimmed)
            }
            pageNameSheet.close()
        }

        Column {
            width: parent.width
            spacing: 14

            Txt {
                text: pageNameSheet.isNew ? qsTr("New page") : qsTr("Rename page")
                role: "headline"
            }

            Rectangle {
                width: parent.width
                height: 38
                radius: Theme.radiusSm
                color: Theme.surfaceContainerHigh
                border.width: pageNameInput.activeFocus ? 2 : 1
                border.color: pageNameInput.activeFocus ? Theme.primary : Theme.outlineVariant

                TextInput {
                    id: pageNameInput
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    verticalAlignment: TextInput.AlignVCenter
                    clip: true
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    Accessible.name: qsTr("Page name")
                    Keys.onReturnPressed: pageNameSheet.submitPageName()
                    Keys.onEnterPressed: pageNameSheet.submitPageName()
                }
            }

            Row {
                anchors.right: parent.right
                spacing: 8
                Button { variant: "text"; text: qsTr("Cancel"); onClicked: pageNameSheet.close() }
                Button {
                    variant: "fill"
                    text: pageNameSheet.isNew ? qsTr("Create") : qsTr("Save")
                    onClicked: pageNameSheet.submitPageName()
                }
            }
        }
    }

    // ---- Reset Confirmation Sheet ----
    DeckResetSheet {
        id: resetConfirmSheet
        page: page
        cardWidth: 400
        Column {
            width: parent.width
            spacing: 14
            Txt { text: qsTr("Reset Deck to defaults?"); role: "headline" }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("This replaces your custom pages and tiles with the default 11-tile Deck.")
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button { variant: "text"; text: qsTr("Cancel"); onClicked: resetConfirmSheet.close() }
                Button {
                    variant: "fill"
                    text: qsTr("Reset")
                    onClicked: {
                        DeckController.resetDefault()
                        page.currentPageIndex = 0
                        resetConfirmSheet.close()
                    }
                }
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: 10
        radius: Theme.radiusLg
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: opacity > 0
        opacity: AppController.highlightTarget === "deck:main" ? 1.0 : 0.0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    }
}
