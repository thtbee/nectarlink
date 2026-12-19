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

    // Unloaded a while after it's left (PageHost): the Deck page shown and
    // the scroll come back. A tile or page being edited or dragged keeps it.
    readonly property var scrollViews: [deckFlick]
    function keepLoaded() { return editorSheet.opened || pageNameSheet.opened || draggedTileIndex >= 0 }
    function saveState() { return { deckPage: currentPageIndex } }
    function restoreState(state) { currentPageIndex = state.deckPage }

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
            }

            // ---- Page Tabs & Page Management ----
            DeckPageTabs {
                page: page
                pageNameSheet: pageNameSheet
            }

            // ---- Tile Grid (Phone Preview & Interactive Editor) ----
            DeckTileGrid {
                id: tileGrid
                page: page
            }
        }
    }

    // ---- Add / Edit Tile Sheet ----
    DeckEditorSheet {
        id: editorSheet
        page: page
        imagePicker: imagePicker
        appFilePicker: appFilePicker
    }

    // ---- Add / Rename Page Sheet ----
    DeckPageNameSheet {
        id: pageNameSheet
        page: page
    }

    // ---- Reset Confirmation Sheet ----
    DeckResetSheet {
        id: resetConfirmSheet
        page: page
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
