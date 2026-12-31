// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    // Where the dragged tile lands on release. The move happens only then.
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
        case "touchpad": return Icons.touchpad
        default: return Icons.dashboard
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
        "zoom_in", "zoom_out", "magnifier_off", "touchpad"
    ]

    property bool onMac: Qt.platform.os === "osx"
    readonly property string macNote: qsTr("On a Mac, Deck works here only, not from your phone. Tiles that press keys don't run.")
    readonly property var actionChoices: [
        { id: "media_play_pause", hidden: page.onMac, group: "media", label: qsTr("Play / pause") },
        { id: "media_previous", hidden: page.onMac,   group: "media", label: qsTr("Previous track") },
        { id: "media_next", hidden: page.onMac,       group: "media", label: qsTr("Next track") },
        { id: "volume_down",      group: "media", label: qsTr("Volume down") },
        { id: "volume_up",        group: "media", label: qsTr("Volume up") },
        { id: "volume_mute",      group: "media", label: qsTr("Mute speaker") },
        { id: "mic_mute",         group: "media", label: qsTr("Mute microphone") },
        { id: "show_desktop", hidden: page.onMac,     group: "pc", label: Qt.platform.os === "linux" ? qsTr("Show desktop (Super+D)") : qsTr("Show desktop (Win+D)") },
        { id: "switch_window", hidden: page.onMac,    group: "pc", label: qsTr("Switch window (Alt+Tab)") },
        { id: "screenshot", hidden: page.onMac,       group: "pc", label: Qt.platform.os === "linux" ? qsTr("Screenshot") : qsTr("Screenshot (Win+Shift+S)") },
        { id: "lock_pc",          group: "pc", label: page.onMac ? qsTr("Lock Mac") : qsTr("Lock PC") },
        { id: "screen_off",       group: "pc", label: qsTr("Turn the screens off"), hidden: !DeckController.canScreenOff() },
        // The screen magnifier: not on macOS, which takes no input from the phone yet.
        { id: "zoom_in",          group: "pc", label: qsTr("Zoom in (magnifier)"), hidden: page.onMac },
        { id: "zoom_out",         group: "pc", label: qsTr("Zoom out (magnifier)"), hidden: page.onMac },
        { id: "magnifier_off",    group: "pc", label: qsTr("Magnifier off"), hidden: page.onMac },
        // Opens on the phone, over its Deck (#1704). Not on macOS either, for the same reason.
        { id: "touchpad",         group: "pc", label: qsTr("Touchpad (on the phone)"), hidden: page.onMac },
        { id: "shortcut", hidden: page.onMac,         group: "type", label: qsTr("Keyboard shortcut") },
        { id: "open_url",         group: "open", label: qsTr("Open website") },
        { id: "type_text", hidden: page.onMac,        group: "type", label: qsTr("Type text") },
        { id: "launch_app",       group: "open", label: page.onMac ? qsTr("Launch app") : Qt.platform.os === "linux" ? qsTr("Launch application (.desktop / binary)") : qsTr("Launch application (.exe / .lnk)") },
        { id: "run_command",      group: "open", label: qsTr("Run shell command") },
        { id: "app_group",        group: "open", label: qsTr("App group (phone apps)") },
        { id: "macro",            group: "several", label: qsTr("Macro (several actions)") },
        { id: "toggle",           group: "several", label: qsTr("On / off (two actions in turn)") },
        // Not on macOS yet: the Mac app doesn't restart or shut down the Mac.
        { id: "restart_pc",       group: "power", label: qsTr("Restart PC"), hidden: page.onMac },
        { id: "shut_down_pc",     group: "power", label: qsTr("Shut down PC"), hidden: page.onMac }
    ]
    readonly property var availableChoices: actionChoices.filter(c => !c.hidden)
    // The same, in the groups the editor lists them in.
    readonly property var actionGroups: [
        { id: "media", title: qsTr("Media") },
        { id: "pc", title: page.onMac ? qsTr("This Mac") : qsTr("This PC") },
        { id: "open", title: qsTr("Open") },
        { id: "type", title: qsTr("Type") },
        { id: "several", title: qsTr("Multiple actions") },
        { id: "power", title: qsTr("Power") }
    ].map(g => Object.assign(g, { choices: availableChoices.filter(c => c.group === g.id) })).filter(g => g.choices.length > 0)

    // The groups of phone apps a tile can open (#1085), made on the Apps page.
    readonly property var appGroups: {
        Preferences.pinsRevision
        try { return JSON.parse(Preferences.appGroups()) } catch (e) { return [] }
    }

    // What a new tile is called, in the app's language. A tile still called
    // what its action was called to begin with is saved with that plain name,
    // so it follows the app's language here; a name someone gave it stays.
    function defaultName(kind) {
        switch (kind) {
        case "media_play_pause": return qsTr("Play / pause")
        case "media_next": return qsTr("Next")
        case "media_previous": return qsTr("Previous")
        case "volume_up": return qsTr("Volume up")
        case "volume_down": return qsTr("Volume down")
        case "volume_mute": return qsTr("Mute audio")
        case "mic_mute": return qsTr("Mic mute")
        case "lock_pc": return page.onMac ? qsTr("Lock Mac") : qsTr("Lock PC")
        case "screen_off": return qsTr("Turn the screens off")
        case "show_desktop": return qsTr("Show desktop")
        case "switch_window": return qsTr("Switch window")
        case "screenshot": return qsTr("Screenshot")
        case "shortcut": return qsTr("Shortcut")
        case "open_url": return qsTr("Open website")
        case "type_text": return qsTr("Type text")
        case "launch_app": return qsTr("Launch app")
        case "run_command": return qsTr("Run command")
        case "app_group": return qsTr("App group")
        case "restart_pc": return qsTr("Restart")
        case "shut_down_pc": return qsTr("Shut down")
        case "macro": return qsTr("Macro")
        case "toggle": return qsTr("On / off")
        case "zoom_in": return qsTr("Zoom in")
        case "zoom_out": return qsTr("Zoom out")
        case "magnifier_off": return qsTr("Magnifier off")
        case "touchpad": return qsTr("Touchpad")
        }
        return DeckController.defaultLabelFor(kind)
    }
    function shownName(kind, label) {
        return label === DeckController.defaultLabelFor(kind) ? defaultName(kind) : label
    }
    function savedName(kind, label) {
        return label.trim() === defaultName(kind) ? DeckController.defaultLabelFor(kind) : label
    }

    // A click runs the tile, as on the phone. One that can't be run from here
    // (Restart, Shut down, the phone's touchpad) opens in the editor instead.
    function runTile(tile) {
        if (canTest(tile))
            DeckController.testTile(tile.id)
        else
            openEditTile(tile)
    }
    function openTileMenu(tile, source, x, y, fromKeyboard) {
        tileMenu.tile = tile
        const entries = [{ key: "edit", label: qsTr("Edit…"), icon: Icons.edit }]
        if (canTest(tile))
            entries.unshift({ key: "run", label: qsTr("Run"), icon: Icons.play })
        const at = currentTiles.findIndex(t => t.id === tile.id)
        entries.push({ separator: true })
        entries.push({ key: "earlier", label: qsTr("Move earlier"), icon: Icons.arrowUp, enabled: at > 0 })
        entries.push({ key: "later", label: qsTr("Move later"), icon: Icons.arrowDown, enabled: at >= 0 && at < currentTiles.length - 1 })
        tileMenu.openAt(source, x, y, entries, fromKeyboard)
    }
    // What a macro step can be: the plain actions (#490).
    readonly property var stepChoices: availableChoices.filter(c => !["macro", "toggle", "restart_pc", "shut_down_pc", "touchpad"].includes(c.id))
    function choiceLabel(kind) {
        const c = actionChoices.find(x => x.id === kind)
        return c && !c.hidden ? c.label : kind
    }

    // Test runs the saved tile, not the changes in the open editor.
    function canTest(tile) {
        if (!tile || ["restart_pc", "shut_down_pc", "touchpad"].includes(tile.kind))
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
        editorSheet.tileLabel = page.defaultName(initial)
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
        editorSheet.tileLabel = shownName(tile.kind, tile.label)
        editorSheet.labelCustomized = tile.label !== DeckController.defaultLabelFor(tile.kind)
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
    FilePicker {
        id: imagePicker
        what: "deck_picture"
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

    FilePicker {
        id: appFilePicker
        what: "deck_app"
        title: qsTr("Choose an application or shortcut")
        nameFilters: page.onMac ? [qsTr("All files (*)")] : Qt.platform.os === "linux"
            ? [qsTr("Applications and launchers (*.desktop *.AppImage *)"), qsTr("All files (*)")]
            : [qsTr("Applications and shortcuts (*.exe *.lnk)")]
        onAccepted: {
            const localPath = DeckController.urlToLocalPath(selectedFile.toString())
            if (localPath.length > 0) {
                editorSheet.paramValue = localPath
                if (!editorSheet.labelCustomized || editorSheet.tileLabel.length === 0 || editorSheet.tileLabel === page.defaultName("launch_app")) {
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
        contentHeight: mainCol.height + Theme.pageTop + Theme.contentPadding
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        PageColumn {
            id: mainCol
            room: deckFlick.width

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

    ContextMenu {
        id: tileMenu
        objectName: "deckTileMenu"
        property var tile: null
        onChosen: (key) => {
            const tile = tileMenu.tile
            const at = tile ? page.currentTiles.findIndex(t => t.id === tile.id) : -1
            if (at < 0)
                return
            if (key === "run")
                page.runTile(tile)
            else if (key === "edit")
                page.openEditTile(tile)
            else
                DeckController.moveTile(page.currentPage.id, at, key === "earlier" ? at - 1 : at + 1)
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
}
