// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts
import app.nectarlink

// Photos: the phone's gallery on the PC. Albums on the left, a virtualized
// GridView of thumbnails grouped by day on the right, multi-select, Save (to
// a chosen folder or Downloads\Nectarlink), Copy to clipboard, Open in the
// Windows Photos app, and an in-app viewer with arrow-key navigation.
// When the phone shares its storage, a Photos | Files switch heads the left
// column, and Files shows the phone's folders (PhoneFilesPane, #761).
Item {
    id: page
    property bool active: false
    property string deviceId
    property string deviceName

    readonly property var albums: { try { return JSON.parse(Photos.albums) } catch (e) { return [] } }
    readonly property var photosFeature: AppController.capsRevision >= 0 && page.deviceId.length > 0
        ? AppController.featureState(page.deviceId, "files.recent_photos") : ({})
    // The phone's files, a view of this page when the phone offers them; one
    // that's offered but locked still shows, to say what unlocks it.
    readonly property var filesFeature: AppController.capsRevision >= 0 && page.deviceId.length > 0
        ? AppController.featureState(page.deviceId, "files.browse_phone") : ({})
    readonly property bool filesOffered: filesFeature.state === "available" || filesFeature.state === "locked"
        || filesFeature.state === "partial"
    readonly property bool showingFiles: filesOffered && PhoneFiles.section === "files"
    // The Photos shortcuts work only while the photos are shown.
    readonly property bool photosActive: active && !showingFiles
    readonly property var sections: [
        { value: "photos", label: qsTr("Photos") },
        { value: "files", label: qsTr("Files") }
    ]
    function showSection(value) {
        if (value === "files") {
            confirmDelete = false
            confirmViewerDelete = false
            viewerIndex = -1
        }
        PhoneFiles.section = value
    }

    // Multi-select state: map of itemId -> true, and ordered array of selected IDs.
    property var selectedMap: ({})
    property var selectedIds: []
    // Delete asks once more: it reaches the phone's own gallery.
    property int confirmDeleteTimeoutMs: 5000
    property bool confirmDelete: false
    onSelectedIdsChanged: confirmDelete = false
    readonly property int selectedCount: selectedIds.length
    readonly property string viewerDeletePrompt: qsTr("Press again to move it to the phone's trash")
    readonly property string gridDeletePrompt: selectedCount > 1
        ? qsTr("Press again to move them to the phone's trash")
        : qsTr("Press again to move it to the phone's trash")
    onConfirmDeleteChanged: {
        if (confirmDelete) {
            gridDeleteTimer.restart()
            if (gridDeleteButton && typeof gridDeleteButton.Accessible.announce === "function")
                gridDeleteButton.Accessible.announce(gridDeletePrompt)
        } else {
            gridDeleteTimer.stop()
        }
    }
    Timer {
        id: gridDeleteTimer
        interval: page.confirmDeleteTimeoutMs
        onTriggered: page.confirmDelete = false
    }
    readonly property int selectionLimit: Photos.selectionLimit()
    property bool selectMode: false
    property int lastClickedIndex: -1

    // Box select (#587): a drag paints a box over the grid and selects what it
    // covers, on top of what was selected already. Points are in the grid's
    // content coordinates, so the box stays put while the grid scrolls.
    property bool banding: false
    property point bandFrom: Qt.point(0, 0)
    property point bandTo: Qt.point(0, 0)
    // Where the pointer is, in the grid's own coordinates (for scrolling at the edges).
    property point bandPointer: Qt.point(0, 0)
    property var bandBase: ({})

    // In-app viewer index (-1 when closed).
    property int viewerIndex: -1
    // The photo the viewer shows: its row moves when the grid's columns change
    // and the gaps between days with them.
    property string viewerId: ""
    property string lastClickedId: ""
    Connections {
        target: Photos
        function onRevisionChanged() {
            if (page.viewerId.length > 0) {
                const row = Photos.rowOf(page.viewerId)
                if (row < 0) {
                    page.viewerIndex = -1
                    page.viewerId = ""
                } else if (row !== page.viewerIndex) {
                    page.viewerIndex = row
                }
            }
            if (page.lastClickedId.length > 0)
                page.lastClickedIndex = Photos.rowOf(page.lastClickedId)
        }
        function onMoreChanged() { grid.maybeLoadOlder() }
    }
    onViewerIndexChanged: if (viewerIndex < 0) viewerId = ""
    // The viewer's Delete asks once more too, for the photo it shows (#734).
    property bool confirmViewerDelete: false
    onViewerIdChanged: confirmViewerDelete = false
    onConfirmViewerDeleteChanged: {
        if (confirmViewerDelete) {
            viewerDeleteTimer.restart()
            if (viewerDeleteButton && typeof viewerDeleteButton.Accessible.announce === "function")
                viewerDeleteButton.Accessible.announce(viewerDeletePrompt)
        } else {
            viewerDeleteTimer.stop()
        }
    }
    Timer {
        id: viewerDeleteTimer
        interval: page.confirmDeleteTimeoutMs
        onTriggered: page.confirmViewerDelete = false
    }
    readonly property var viewedItem: {
        if (Photos.revision < 0 || viewerIndex < 0 || viewerIndex >= Photos.count)
            return null
        try { return JSON.parse(Photos.itemAt(viewerIndex)) } catch (e) { return null }
    }

    readonly property bool canTransfer: !Photos.saving
        && (Photos.status === "ready" || (Photos.status === "loading" && Photos.count > 0))
    readonly property var photoDownload: {
        try {
            const job = JSON.parse(Photos.downloadProgress)
            return job && job.device === page.deviceId ? job : null
        } catch (e) { return null }
    }
    readonly property bool fileClipboard: Qt.platform.os === "windows"
    readonly property bool actionDialogOpen: moveSheet.opened || deleteSheet.opened
        || photoMenu.opened
    readonly property var actionIds: viewerIndex >= 0
        ? (viewedItem ? [viewedItem.id] : []) : selectedIds
    readonly property bool canCopySelection: selectedCount > 0
        && (fileClipboard || (selectedCount === 1 && !singleSelectedIsVideo))

    function canCopy(ids) {
        if (ids.length === 0 || Photos.saving)
            return false
        return fileClipboard ? canTransfer : (ids.length === 1 && !ids[0].startsWith("video:"))
    }

    // The photos the menu acts on, and the phone they're on.
    property var menuIds: []
    property string menuPhone: ""
    readonly property bool menuReady: menuPhone === page.deviceId && menuIds.length > 0 && !Photos.saving
    readonly property bool menuConnected: menuReady && page.canTransfer

    // Opens under `anchor` (from the keyboard), or at `x`, `y` in `source`
    // (a right-click). The app's own menu: Qt's Controls need a style the
    // Windows installer doesn't ship, and the page didn't load at all.
    function showPhotoMenu(ids, anchor, source, x, y) {
        if (ids.length === 0 || page.actionDialogOpen)
            return
        page.menuIds = ids.slice()
        page.menuPhone = page.deviceId
        const share = Qt.platform.os === "windows" || Qt.platform.os === "osx"
        const entries = [
            { key: "open", label: qsTr("Open"), icon: Icons.openExternal,
              enabled: page.menuReady && page.menuIds.length === 1 },
            { key: "copy", label: qsTr("Copy"), icon: Icons.copy,
              enabled: page.menuReady && page.canCopy(page.menuIds), hint: copyShortcut.nativeText },
            { separator: true },
            { key: "save", label: qsTr("Save"), icon: Icons.download, enabled: page.menuConnected },
            { key: "move", label: qsTr("Move"), icon: Icons.send, enabled: page.menuConnected },
            { key: "saveToFolder", label: qsTr("Save to folder…"), icon: Icons.folder, enabled: page.menuConnected },
            { key: "share", label: qsTr("Share"), icon: Icons.share, enabled: page.menuConnected && share },
            { separator: true },
            { key: "delete", label: qsTr("Delete"), icon: Icons.trash, danger: true, enabled: page.menuConnected }
        ]
        if (anchor)
            photoMenu.openAt(anchor, 0, anchor.height, entries, true)
        else
            photoMenu.openAt(source || page, x || 0, y || 0, entries, false)
    }
    function viewerRotationTurns(ids) {
        if (viewerIndex < 0 || !viewedItem || viewedItem.isVideo)
            return 0
        if (ids.length === 1 && ids[0] === viewedItem.id)
            return stage.stageImage.rotationTurns
        return 0
    }
    function savePhotoIds(ids, folderUrl, rotationTurns) {
        const turns = rotationTurns !== undefined ? rotationTurns : viewerRotationTurns(ids)
        if (turns !== 0 && ids.length === 1)
            Photos.saveRotated(ids[0], folderUrl, turns)
        else
            Photos.saveItems(ids, folderUrl)
    }
    function copyPhotoIds(ids) {
        const turns = viewerRotationTurns(ids)
        if (turns !== 0 && ids.length === 1)
            Photos.copyRotated(ids[0], turns)
        else
            Photos.copyItems(ids)
    }

    function photoMenuChosen(key) {
        const ids = page.menuIds
        switch (key) {
        case "open": Photos.openItem(ids[0]); break
        case "copy": page.copyPhotoIds(ids); break
        case "save": page.savePhotoIds(ids, ""); break
        case "move": moveSheet.ask(ids); break
        case "saveToFolder": saveToFolderPicker.ask(ids); break
        case "share": Photos.shareItems(ids); break
        case "delete":
            deleteSheet.ids = ids.slice()
            deleteSheet.phone = page.menuPhone
            deleteSheet.open()
            break
        }
    }

    // System image copy on other platforms only supports a single still.
    readonly property bool singleSelectedIsVideo: {
        if (selectedCount !== 1 || Photos.revision < 0) return false
        const id = selectedIds[0]
        return id.indexOf("video:") === 0
    }

    readonly property string currentAlbumName: {
        if (Photos.album.length === 0) return qsTr("All photos")
        for (let i = 0; i < albums.length; i++) {
            if (albums[i].id === Photos.album) return albums[i].name
        }
        return qsTr("Album")
    }

    readonly property int totalPhotosCount: {
        let sum = 0
        for (let i = 0; i < albums.length; i++)
            sum += (albums[i].count || 0)
        return sum > 0 ? sum : Photos.photoCount
    }

    function sameDay(a, b) {
        // By the calendar alone: a daylight-saving day has 25 hours.
        if (!a || !b) return false
        const da = new Date(a)
        const db = new Date(b)
        return da.getDate() === db.getDate()
            && da.getMonth() === db.getMonth()
            && da.getFullYear() === db.getFullYear()
    }

    function dayLabel(ms) {
        if (!ms || ms <= 0) return ""
        const date = new Date(ms)
        const today = new Date()
        const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1)
        if (date.toDateString() === today.toDateString()) return qsTr("Today")
        if (date.toDateString() === yesterday.toDateString()) return qsTr("Yesterday")
        const locale = Qt.locale()
        if (date.getFullYear() !== today.getFullYear())
            return date.toLocaleDateString(locale, Locale.LongFormat)
        const pattern = locale.dateFormat(Locale.LongFormat)
            .replace(/\s*yyyy\s*(?:'年'|年)\s*|[,\s]+yyyy\b|\byyyy[,\s]+/g, "")
        return date.toLocaleDateString(locale, pattern)
    }

    function shortDayLabel(ms) {
        if (!ms || ms <= 0) return ""
        const date = new Date(ms)
        const today = new Date()
        const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1)
        if (date.toDateString() === today.toDateString()) return qsTr("Today")
        if (date.toDateString() === yesterday.toDateString()) return qsTr("Yesterday")
        const locale = Qt.locale()
        let pattern = locale.dateFormat(Locale.LongFormat)
            .replace(/dddd[,\s]*|[,\s]*dddd/g, "")
            .replace(/MMMM/g, "MMM")
        if (date.getFullYear() === today.getFullYear())
            pattern = pattern.replace(/\s*yyyy\s*(?:'年'|年)\s*|[,\s]+yyyy\b|\byyyy[,\s]+/g, "")
        return date.toLocaleDateString(locale, pattern)
    }

    function formatVideoDuration(ms) {
        if (!ms || ms <= 0) return "0:00"
        const totalSec = Math.max(1, Math.round(ms / 1000))
        const h = Math.floor(totalSec / 3600)
        const m = Math.floor((totalSec % 3600) / 60)
        const s = totalSec % 60
        if (h > 0)
            return h + ":" + String(m).padStart(2, "0") + ":" + String(s).padStart(2, "0")
        return m + ":" + String(s).padStart(2, "0")
    }

    function formatBytes(bytes) {
        if (!bytes || bytes <= 0) return ""
        if (bytes < 1024) return qsTr("%1 B").arg(Math.round(bytes))
        const units = [qsTr("%1 KB"), qsTr("%1 MB"), qsTr("%1 GB"), qsTr("%1 TB")]
        let value = bytes / 1024
        let unit = 0
        while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++ }
        return units[unit].arg(unit === 0 ? Math.round(value) : (value < 10 ? Qt.locale().toString(value, "f", 1) : Math.round(value)))
    }

    function isSelected(id) {
        return !!selectedMap[id]
    }

    function toggleSelect(id, index, shiftHeld) {
        const next = Object.assign({}, selectedMap)
        let taken = selectedCount
        if (shiftHeld && lastClickedIndex >= 0 && index >= 0 && Photos.count > 0) {
            const from = Math.min(lastClickedIndex, index)
            const to = Math.max(lastClickedIndex, index)
            for (let r = from; r <= to && taken < selectionLimit; r++) {
                const rowId = Photos.idAt(r)
                if (rowId.length > 0 && !next[rowId]) { next[rowId] = true; taken++ }
            }
        } else if (next[id]) {
            delete next[id]
        } else if (taken < selectionLimit) {
            next[id] = true
        }
        if (index >= 0) {
            lastClickedIndex = index
            lastClickedId = Photos.idAt(index)
        }
        selectedMap = next
        selectedIds = Object.keys(next)
    }

    // The loaded items from the same day as `row`. They sit together: the grid
    // is in date order.
    function dayIds(row) {
        if (row < 0 || row >= Photos.count) return []
        const day = new Date(Photos.dateAt(row)).toDateString()
        const sameDay = (r) => new Date(Photos.dateAt(r)).toDateString() === day
        let first = row
        while (first > 0 && sameDay(first - 1)) first--
        const ids = []
        for (let r = first; r < Photos.count && ids.length < selectionLimit && sameDay(r); r++) {
            const rowId = Photos.idAt(r)
            if (rowId.length > 0) ids.push(rowId)
        }
        return ids
    }

    function dayAllSelected(row) {
        const ids = dayIds(row)
        return ids.length > 0 && ids.every(id => !!selectedMap[id])
    }

    // Selects a whole day (#388), or clears it when it's all selected already.
    function toggleDay(row) {
        const ids = dayIds(row)
        if (ids.length === 0) return
        const next = Object.assign({}, selectedMap)
        const clear = ids.every(id => !!next[id])
        let taken = selectedCount
        for (const id of ids) {
            if (clear) delete next[id]
            else if (taken < selectionLimit && !next[id]) { next[id] = true; taken++ }
        }
        selectedMap = next
        selectedIds = Object.keys(next)
        selectMode = selectedIds.length > 0
    }

    function selectAllLoaded() {
        const next = {}
        // Day headers leave empty cells in the grid.
        let taken = 0
        for (let r = 0; r < Photos.count && taken < selectionLimit; r++) {
            const rowId = Photos.idAt(r)
            if (rowId.length > 0) { next[rowId] = true; taken++ }
        }
        selectedMap = next
        selectedIds = Object.keys(next)
        selectMode = true
    }

    function startBand(from) {
        bandBase = Object.assign({}, selectedMap)
        bandFrom = from
        bandTo = from
        banding = true
        selectMode = true
    }

    function moveBand(pointer) {
        bandPointer = pointer
        bandTo = grid.mapToItem(grid.contentItem, pointer.x, pointer.y)
        bandSelect()
    }

    function bandSelect() {
        const columns = grid.columns
        const w = grid.cellWidth
        const h = grid.cellHeight
        if (columns <= 0 || w <= 0 || h <= 0) return
        // Mirrored, GridView puts the first column at the right: the column
        // under x counts from there, as GridView itself places them.
        const left = Math.floor(Math.min(bandFrom.x, bandTo.x) / w)
        const right = Math.floor(Math.max(bandFrom.x, bandTo.x) / w)
        const last = Math.floor(grid.width / w) - 1
        const c1 = Math.max(0, grid.LayoutMirroring.enabled ? last - right : left)
        const c2 = Math.min(columns - 1, grid.LayoutMirroring.enabled ? last - left : right)
        const r1 = Math.max(0, Math.floor(Math.min(bandFrom.y, bandTo.y) / h))
        const r2 = Math.floor(Math.max(bandFrom.y, bandTo.y) / h)
        const next = Object.assign({}, bandBase)
        let taken = Object.keys(next).length
        for (let r = r1; r <= r2 && r * columns < Photos.count && taken < selectionLimit; r++) {
            for (let c = c1; c <= c2 && taken < selectionLimit; c++) {
                const i = r * columns + c
                if (i >= Photos.count) break
                const id = Photos.idAt(i)
                if (id.length > 0 && !next[id]) { next[id] = true; taken++ }
            }
        }
        selectedMap = next
        selectedIds = Object.keys(next)
    }

    function endBand() {
        banding = false
        bandBase = ({})
    }

    function clearSelection() {
        selectedMap = ({})
        selectedIds = []
        selectMode = false
        lastClickedIndex = -1
        lastClickedId = ""
    }

    function openViewer(index) {
        if (index < 0 || index >= Photos.count) return
        viewerIndex = index
        viewerId = Photos.idAt(index)
        try {
            const item = JSON.parse(Photos.itemAt(index))
            if (item && !item.isVideo) {
                Photos.ensureShown(item.id)
            }
        } catch (e) {}
        if (Photos.step(index, 6) < 0 && Photos.more) {
            Photos.loadOlder()
        }
    }

    // The photo `delta` photos away, past the gaps between days.
    function viewerStep(delta) {
        return Photos.revision >= 0 && viewerIndex >= 0 ? Photos.step(viewerIndex, delta) : -1
    }

    function stepViewer(delta) {
        const next = viewerStep(delta)
        if (next >= 0) {
            openViewer(next)
        }
    }

    // The viewer's Delete: the first press asks, the next moves the photo to
    // the phone's trash, as the grid's does. The viewer goes on to the next
    // photo (the one before at the end), or closes on the last one.
    function deleteViewed() {
        if (!viewedItem || Photos.saving)
            return
        if (!confirmViewerDelete) {
            confirmViewerDelete = true
            return
        }
        const id = viewedItem.id
        let next = viewerStep(1)
        if (next < 0)
            next = viewerStep(-1)
        if (selectedMap[id]) {
            const map = Object.assign({}, selectedMap)
            delete map[id]
            selectedMap = map
            selectedIds = selectedIds.filter(s => s !== id)
        }
        Photos.deleteItems([id])
        if (next >= 0)
            openViewer(next)
        else
            viewerIndex = -1
    }

    // The gallery loads while it's shown: the Files view lists nothing from it.
    function load() {
        if (active && deviceId.length > 0 && !showingFiles)
            Photos.open(deviceId)
    }
    onShowingFilesChanged: load()

    onActiveChanged: {
        if (active) {
            load()
        } else {
            confirmDelete = false
            confirmViewerDelete = false
        }
    }
    Component.onCompleted: load()
    onDeviceIdChanged: {
        clearSelection()
        viewerIndex = -1
        load()
    }

    visible: active

    // Disarm a pending delete prompt if the user presses another key.
    Keys.onPressed: (event) => {
        event.accepted = false
        if (!confirmViewerDelete && !confirmDelete)
            return
        if (event.key === Qt.Key_Delete
            || event.key === Qt.Key_Shift
            || event.key === Qt.Key_Control
            || event.key === Qt.Key_Alt
            || event.key === Qt.Key_Meta
            || event.key === Qt.Key_Tab
            || event.key === Qt.Key_Backtab) {
            return
        }
        confirmViewerDelete = false
        confirmDelete = false
    }

    component PhotoActions: Flow {
        spacing: 8
        height: implicitHeight
        readonly property real naturalWidth: {
            const actions = children.filter(action => action.visible)
            return actions.reduce((total, action) => total + action.width, 0)
                + Math.max(0, actions.length - 1) * spacing
        }
    }

    // Keyboard shortcuts for viewer navigation and selection.
    Shortcut {
        sequence: "Left"
        enabled: page.photosActive && page.viewerStep(-1) >= 0
        onActivated: page.stepViewer(-1)
    }
    Shortcut {
        sequence: "Right"
        enabled: page.photosActive && page.viewerStep(1) >= 0
        onActivated: page.stepViewer(1)
    }
    Shortcut {
        sequence: "Esc"
        enabled: page.photosActive && !page.actionDialogOpen
            && !ModalStack.top(page.Window.window)
            && (page.viewerIndex >= 0 || page.selectedCount > 0 || page.selectMode)
        onActivated: {
            if (page.viewerIndex >= 0) {
                if (page.confirmViewerDelete)
                    page.confirmViewerDelete = false
                else
                    page.viewerIndex = -1
            } else if (page.confirmDelete) {
                page.confirmDelete = false
            } else {
                page.clearSelection()
            }
        }
    }
    Shortcut {
        sequences: [StandardKey.Delete]
        enabled: page.photosActive && viewer.opened && !Photos.saving
        onActivated: page.deleteViewed()
    }
    Shortcut {
        id: copyShortcut
        sequences: [StandardKey.Copy]
        enabled: page.photosActive && !page.actionDialogOpen && page.canCopy(page.actionIds)
        onActivated: {
            page.confirmDelete = false
            page.confirmViewerDelete = false
            page.copyPhotoIds(page.actionIds)
        }
    }
    Shortcut {
        id: rotateLeftShortcut
        sequences: ["Ctrl+L", "["]
        enabled: page.photosActive && viewer.opened && stage.zoomable
            && !page.actionDialogOpen && !ModalStack.top(page.Window.window)
        onActivated: {
            page.confirmViewerDelete = false
            stage.stageImage.rotateLeft()
        }
    }
    Shortcut {
        id: rotateRightShortcut
        sequences: ["Ctrl+R", "]"]
        enabled: page.photosActive && viewer.opened && stage.zoomable
            && !page.actionDialogOpen && !ModalStack.top(page.Window.window)
        onActivated: {
            page.confirmViewerDelete = false
            stage.stageImage.rotateRight()
        }
    }
    Shortcut {
        sequence: "Shift+F10"
        enabled: page.photosActive && page.actionIds.length > 0 && !page.actionDialogOpen
        onActivated: page.showPhotoMenu(page.actionIds,
                                       page.viewerIndex >= 0 ? viewerBar : toolbar)
    }

    PhotosDeleteSheet {
        id: deleteSheet
        page: page
        property var ids: []
        property string phone: ""
        Column {
            width: parent.width
            spacing: 14
            Txt { text: qsTr("Move to the phone's trash?"); role: "headline" }
            Txt {
                width: parent.width
                wrapMode: Text.Wrap
                text: deleteSheet.ids.length === 1
                    ? qsTr("Move the selected item to the phone's trash.")
                    : qsTr("Move %1 selected items to the phone's trash.").arg(deleteSheet.ids.length)
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button { variant: "text"; text: qsTr("Cancel"); onClicked: deleteSheet.close() }
                Button {
                    text: qsTr("Delete")
                    enabled: deleteSheet.phone === page.deviceId && page.canTransfer
                    onClicked: {
                        Photos.deleteItems(deleteSheet.ids)
                        // From the viewer, it's the photo shown: the selection stays.
                        if (page.viewerIndex < 0)
                            page.clearSelection()
                        deleteSheet.close()
                    }
                }
            }
        }
    }

    FolderDialog {
        id: defaultFolderPicker
        title: qsTr("Choose default folder for saved photos")
        onAccepted: Photos.chooseSaveFolder(selectedFolder.toString())
    }

    FolderDialog {
        id: saveToFolderPicker
        property var pendingIds: []
        property string phone: ""
        property int pendingRotationTurns: 0
        function ask(ids) {
            pendingIds = ids.slice()
            phone = page.deviceId
            pendingRotationTurns = page.viewerRotationTurns(pendingIds)
            open()
        }
        title: qsTr("Save to folder")
        onAccepted: {
            if (pendingIds.length > 0 && phone === page.deviceId) {
                page.savePhotoIds(pendingIds, selectedFolder.toString(), pendingRotationTurns)
                if (page.viewerIndex < 0)
                    page.clearSelection()
            }
        }
    }

    PhotosMoveSheet {
        id: moveSheet
        page: page
        property var ids: []
        property string phone: ""
        property string folder: ""

        function ask(items) {
            ids = items.slice()
            phone = page.deviceId
            folder = Photos.saveFolder
            open()
        }

        Column {
            width: parent.width
            spacing: 14
            Txt { text: qsTr("Move"); role: "headline" }
            Txt {
                width: parent.width
                wrapMode: Text.Wrap
                role: "body"
                muted: true
                text: moveSheet.ids.length === 1
                    ? qsTr("Save the selected item to %1, then move the original to the phone's trash.")
                        .arg(moveSheet.folder)
                    : qsTr("Save %1 selected items to %2, then move the originals to the phone's trash.")
                        .arg(moveSheet.ids.length).arg(moveSheet.folder)
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button { variant: "text"; text: qsTr("Cancel"); onClicked: moveSheet.close() }
                Button {
                    text: qsTr("Move")
                    enabled: page.canTransfer
                        && page.deviceId === moveSheet.phone && Photos.saveFolder === moveSheet.folder
                    onClicked: {
                        if (Photos.moveItems(moveSheet.ids, moveSheet.phone) && page.viewerIndex < 0)
                            page.clearSelection()
                        moveSheet.close()
                    }
                }
            }
        }
    }

    readonly property bool phoneOffline: page.deviceId.length === 0
        || (Photos.status === "offline" && Photos.count === 0 && page.albums.length === 0)

    // ---- No phone paired, or phone offline with nothing cached ----
    Column {
        anchors.centerIn: parent
        width: Math.min(parent.width - Theme.contentPadding * 2, 420)
        spacing: 12
        visible: page.phoneOffline && !page.showingFiles
        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            size: 40
            name: Icons.photo
            stroke: 1.5
            color: Theme.surfaceContentVariant
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "title"
            text: page.deviceId.length === 0 ? qsTr("Photos")
                : qsTr("%1 isn't connected").arg(page.deviceName)
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            text: page.deviceId.length === 0
                ? qsTr("Pair your phone to browse photos and albums.")
                : qsTr("Connect %1 to view photos.").arg(page.deviceName)
        }
    }

    // ---- Left pane: Albums list ----
    Item {
        id: albumPane
        anchors.left: parent.left
        visible: !page.phoneOffline && !page.showingFiles
        width: page.width < 760 ? 200 : 248
        height: parent.height

        Item {
            id: albumHeader
            width: parent.width
            height: 56
            Txt {
                anchors.left: parent.left
                anchors.leftMargin: 18
                anchors.verticalCenter: parent.verticalCenter
                visible: !page.filesOffered
                role: "label"
                muted: true
                text: qsTr("Albums")
            }
            Segmented {
                objectName: "photosSections"
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                visible: page.filesOffered
                options: page.sections
                value: "photos"
                onPicked: (value) => page.showSection(value)
            }
            IconButton {
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.refresh
                label: qsTr("Refresh")
                enabled: Photos.status !== "loading"
                onClicked: Photos.refresh()
            }
        }

        ScrollRail { flick: albumsFlick }
        Flickable {
            id: albumsFlick
            anchors.top: albumHeader.bottom
            anchors.bottom: parent.bottom
            width: parent.width
            contentHeight: albumCol.height + 16
            boundsBehavior: Flickable.StopAtBounds
            clip: true

            Column {
                id: albumCol
                width: parent.width
                spacing: 2

                AlbumRow {
                    width: albumCol.width
                    albumId: ""
                    title: qsTr("All photos")
                    count: page.totalPhotosCount
                    thumbUrl: page.albums.length > 0 ? (page.albums[0].thumb || "") : ""
                    selected: Photos.album === ""
                    onClicked: {
                        page.clearSelection()
                        page.viewerIndex = -1
                        Photos.selectAlbum("")
                    }
                }

                Repeater {
                    model: page.albums
                    delegate: AlbumRow {
                        required property var modelData
                        width: albumCol.width
                        albumId: modelData.id
                        title: modelData.name
                        count: modelData.count || 0
                        thumbUrl: modelData.thumb || ""
                        selected: Photos.album === modelData.id
                        onClicked: {
                            page.clearSelection()
                            page.viewerIndex = -1
                            Photos.selectAlbum(modelData.id)
                        }
                    }
                }
            }
        }

        Divider { anchors.right: parent.right; width: 1; height: parent.height }
    }

    // ---- Right pane: Toolbar + Virtualized GridView ----
    Item {
        id: gridPane
        visible: !page.phoneOffline && !page.showingFiles
        anchors.left: albumPane.right
        anchors.right: parent.right
        height: parent.height
        readonly property bool compactBar: width < 540

        // Top toolbar: album info OR multi-select actions.
        Item {
            id: toolbar
            width: parent.width
            readonly property bool stackSelection: selectionActions.visible
                && selectionInfo.implicitWidth + selectionActions.naturalWidth + 36 > width
            height: stackSelection ? 48 + selectionActions.height : 56

            // Normal mode header (no selection active).
            Row {
                id: normalLeftRow
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: normalRightRow.visible ? normalRightRow.left : parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 10
                visible: page.selectedCount === 0 && !page.selectMode
                clip: true

                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "title"
                    size: 16
                    elide: Text.ElideRight
                    text: page.currentAlbumName
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: Photos.photoCount > 0
                    role: "caption"
                    muted: true
                    text: Photos.more
                        ? qsTr("%1+ items").arg(Photos.photoCount)
                        : (Photos.photoCount === 1 ? qsTr("1 item") : qsTr("%1 items").arg(Photos.photoCount))
                }
            }

            PhotosToolbarActions {
                id: normalRightRow
                page: page
                gridPane: gridPane
                defaultFolderPicker: defaultFolderPicker
                anchors.right: parent.right
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8
                visible: page.selectedCount === 0 && !page.selectMode

                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: AppController.continuityCameraBusy
                    role: "caption"
                    muted: true
                    text: AppController.continuityCameraStatus
                }

                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: AppController.continuityCameraBusy
                    variant: "outline"
                    size: "sm"
                    iconPath: Icons.close
                    text: qsTr("Cancel")
                    onClicked: AppController.cancelContinuityCamera()
                }

                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !AppController.continuityCameraBusy
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.camera
                    text: gridPane.compactBar ? qsTr("Photo") : qsTr("Take photo")
                    onClicked: AppController.startContinuityCamera("photo")
                }

                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !AppController.continuityCameraBusy
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.scan
                    text: gridPane.compactBar ? qsTr("Scan") : qsTr("Scan document")
                    onClicked: AppController.startContinuityCamera("scan")
                }

                Chip {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: Photos.count > 0
                    iconPath: Icons.folder
                    interactive: true
                    text: {
                        const f = Photos.saveFolder || ""
                        if (!gridPane.compactBar) return f
                        const parts = f.split(/[\\/]/)
                        return parts.length > 0 && parts[parts.length - 1].length > 0
                            ? parts[parts.length - 1] : f
                    }
                    onClicked: defaultFolderPicker.open()
                }

                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: Photos.count > 0
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.check
                    text: qsTr("Select")
                    onClicked: page.selectMode = true
                }
            }

            // Selection mode toolbar.
            Row {
                id: selectionInfo
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.right: toolbar.stackSelection ? parent.right : selectionActions.left
                anchors.rightMargin: 8
                y: toolbar.stackSelection ? 6 : (toolbar.height - height) / 2
                clip: true
                spacing: 8
                visible: page.selectedCount > 0 || page.selectMode

                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.close
                    label: qsTr("Cancel selection")
                    onClicked: page.clearSelection()
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "title"
                    size: 15
                    text: page.selectedCount > 0
                        ? (page.selectedCount === page.selectionLimit
                            ? qsTr("%1 selected · limit reached").arg(page.selectionLimit)
                            : qsTr("%1 selected").arg(page.selectedCount))
                        : (gridPane.compactBar ? qsTr("Select items") : qsTr("Click items to select"))
                }
                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "text"
                    size: "sm"
                    text: Photos.photoCount >= page.selectionLimit
                        ? qsTr("Select first %1").arg(page.selectionLimit)
                        : Photos.more ? qsTr("Select loaded (%1)").arg(Photos.photoCount) : qsTr("Select all")
                    onClicked: page.selectAllLoaded()
                }
            }

            PhotoActions {
                id: selectionActions
                anchors.right: parent.right
                anchors.rightMargin: 16
                width: Math.min(naturalWidth, toolbar.width - 28)
                y: toolbar.stackSelection ? toolbar.height - height - 8 : (toolbar.height - height) / 2
                visible: page.selectedCount > 0 || page.selectMode

                Button {
                    visible: page.canCopySelection
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.copy
                    text: qsTr("Copy")
                    enabled: page.canCopy(page.selectedIds)
                    onClicked: {
                        page.confirmDelete = false
                        Photos.copyItems(page.selectedIds)
                    }
                }

                Button {
                    visible: page.selectedCount === 1
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.openExternal
                    text: qsTr("Open")
                    enabled: !Photos.saving
                    onClicked: {
                        page.confirmDelete = false
                        Photos.openItem(page.selectedIds[0])
                    }
                }

                Button {
                    variant: "fill"
                    size: "sm"
                    iconPath: Icons.download
                    busy: Photos.saving
                    enabled: page.selectedCount > 0 && page.canTransfer
                    text: page.selectedCount > 1
                        ? qsTr("Save (%1)").arg(page.selectedCount)
                        : qsTr("Save")
                    onClicked: {
                        Photos.saveItems(page.selectedIds, "")
                        page.clearSelection()
                    }
                }

                Button {
                    visible: page.selectedCount > 0
                    variant: "fill"
                    size: "sm"
                    iconPath: Icons.send
                    text: qsTr("Move")
                    enabled: page.canTransfer
                    onClicked: moveSheet.ask(page.selectedIds)
                }

                Button {
                    visible: page.selectedCount > 0 && (Qt.platform.os === "windows" || Qt.platform.os === "osx")
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.share
                    text: qsTr("Share")
                    enabled: !Photos.saving
                    onClicked: Photos.shareItems(page.selectedIds)
                }

                Button {
                    visible: page.selectedCount > 0
                    // As in the viewer and Files: it fills only when it asks.
                    variant: page.confirmDelete ? "fill" : "tonal"
                    id: gridDeleteButton
                    objectName: "gridDelete"
                    size: "sm"
                    iconPath: Icons.trash
                    text: page.confirmDelete ? qsTr("Move to the phone's trash?") : qsTr("Delete")
                    Accessible.description: page.confirmDelete ? page.gridDeletePrompt : ""
                    enabled: !Photos.saving
                    onClicked: {
                        if (!page.confirmDelete) {
                            page.confirmDelete = true
                            return
                        }
                        Photos.deleteItems(page.selectedIds)
                        page.clearSelection()
                    }
                }

                // Save to folder and the rest of the photo menu (#1104).
                ToolbarIconButton {
                    id: gridMore
                    objectName: "gridMore"
                    visible: page.selectedCount > 0
                    iconPath: Icons.more
                    label: qsTr("More")
                    onClicked: {
                        page.confirmDelete = false
                        page.showPhotoMenu(page.selectedIds, gridMore)
                    }
                }
            }

            Divider { anchors.bottom: parent.bottom; width: parent.width }
        }

        // Content area below toolbar.
        Item {
            id: gridContainer
            anchors.top: toolbar.bottom
            anchors.bottom: parent.bottom
            width: parent.width

            Spinner {
                anchors.centerIn: parent
                visible: Photos.status === "loading" && Photos.count === 0
            }

            // Permission / toggle / error state.
            Column {
                anchors.centerIn: parent
                width: Math.min(parent.width - 48, 400)
                spacing: 10
                visible: Photos.count === 0 && Photos.status !== "loading" && Photos.status !== "ready"
                Icon {
                    anchors.horizontalCenter: parent.horizontalCenter
                    size: 40
                    name: Icons.photo
                    stroke: 1.5
                    color: Theme.surfaceContentVariant
                }
                Txt {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    role: "title"
                    size: 16
                    text: Photos.status === "off" ? qsTr("Photos are off for %1").arg(page.deviceName)
                        : Photos.status === "unsupported" ? qsTr("Allow photos on %1").arg(page.deviceName)
                        : Photos.status === "offline" ? qsTr("%1 isn't connected").arg(page.deviceName)
                        : qsTr("Couldn't load photos")
                }
                Txt {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    muted: true
                    text: Photos.status === "off"
                        ? qsTr("Enable Photos in Settings.")
                        : Photos.status === "unsupported"
                          ? qsTr("Grant photos permission on %1.").arg(page.deviceName)
                          : Photos.status === "offline"
                            ? qsTr("Connect %1 to view photos.").arg(page.deviceName)
                            : qsTr("Unable to load photos.")
                }
                LockChip {
                    anchors.horizontalCenter: parent.horizontalCenter
                    visible: label.length > 0
                    feature: page.photosFeature
                }
                Button {
                    anchors.horizontalCenter: parent.horizontalCenter
                    visible: Photos.status === "failed"
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Try again")
                    onClicked: Photos.refresh()
                }
            }

            // Empty album / library state.
            Column {
                anchors.centerIn: parent
                width: Math.min(parent.width - 48, 360)
                spacing: 8
                visible: Photos.status === "ready" && Photos.count === 0
                Icon {
                    anchors.horizontalCenter: parent.horizontalCenter
                    size: 40
                    name: Icons.photo
                    stroke: 1.5
                    color: Theme.surfaceContentVariant
                }
                Txt {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    role: "title"
                    size: 15
                    text: qsTr("No photos or videos")
                }
            }

            // Virtualized thumbnail grid grouped by day.
            // Drag it to a date: the day at the top shows beside it.
            ScrollRail { flick: grid; label: grid.stickyDay; wheel: false }
            WheelScroll {
                flick: grid
                notch: Math.max(132, grid.cellHeight * 0.85)
                maxAdvance: Math.max(grid.cellHeight * 2, grid.height * 0.75)
            }
            GridView {
                id: grid
                objectName: "photosGrid"
                anchors.fill: parent
                anchors.leftMargin: 16
                anchors.rightMargin: 8
                topMargin: 44
                bottomMargin: 24
                visible: Photos.count > 0
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                reuseItems: true
                cacheBuffer: Math.max(0, height)
                readonly property int columns: Math.max(2, Math.floor((width - 8) / 164))
                cellWidth: Math.floor((width - 8) / columns)
                cellHeight: cellWidth
                model: Photos
                // Each day starts a row of its own (#388).
                onColumnsChanged: Photos.setColumns(columns)
                Component.onCompleted: Photos.setColumns(columns)

                function maybeLoadOlder() {
                    if (!Photos.more || Photos.loadingOlder || count <= 0 || Photos.status !== "ready" || height <= 0)
                        return
                    const nearBottom = atYEnd
                        || contentHeight <= height
                        || contentY + height >= originY + contentHeight + bottomMargin - cellHeight * 2
                    if (nearBottom)
                        Photos.loadOlder()
                }

                onAtYEndChanged: maybeLoadOlder()
                onContentYChanged: maybeLoadOlder()
                onContentHeightChanged: maybeLoadOlder()
                onHeightChanged: maybeLoadOlder()

                // Current top-visible item's day label, shown in the sticky day banner.
                readonly property int topVisibleRow: Math.max(
                    0,
                    Math.floor(Math.max(0, contentY + 20) / Math.max(1, cellHeight)) * columns
                )
                readonly property int stickyRow: Photos.count > 0 ? Math.min(topVisibleRow, Photos.count - 1) : -1
                readonly property string stickyDay: {
                    if (Photos.revision < 0 || stickyRow < 0) return ""
                    const ms = Photos.dateAt(stickyRow)
                    return ms > 0 ? page.dayLabel(ms) : ""
                }

                delegate: PhotoTile {
                    page: page
                    grid: grid
                    width: grid.cellWidth
                    height: grid.cellHeight
                }

                footer: Item {
                    width: grid.width
                    height: Photos.loadingOlder ? 52 : 0
                    Spinner {
                        anchors.centerIn: parent
                        visible: Photos.loadingOlder
                    }
                }
            }

            // The box being dragged out (#587), drawn in the grid's content so it scrolls with it.
            Rectangle {
                parent: grid.contentItem
                z: 5
                visible: page.banding
                x: Math.min(page.bandFrom.x, page.bandTo.x)
                y: Math.min(page.bandFrom.y, page.bandTo.y)
                width: Math.abs(page.bandTo.x - page.bandFrom.x)
                height: Math.abs(page.bandTo.y - page.bandFrom.y)
                radius: 4
                color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.14)
                border.width: 1
                border.color: Theme.primary
            }

            // Scrolls while the box is dragged to the top or bottom edge.
            Timer {
                interval: 16
                repeat: true
                running: page.banding
                onTriggered: {
                    const edge = 48
                    const y = page.bandPointer.y
                    let step = 0
                    if (y < grid.topMargin + edge) step = -Math.min(edge, grid.topMargin + edge - y) / 2
                    else if (y > grid.height - edge) step = Math.min(edge, y - (grid.height - edge)) / 2
                    if (step === 0) return
                    const top = grid.originY - grid.topMargin
                    const bottom = Math.max(top, grid.originY + grid.contentHeight + grid.bottomMargin - grid.height)
                    grid.contentY = Math.max(top, Math.min(bottom, grid.contentY + step))
                    page.moveBand(page.bandPointer)
                }
            }

            // Sticky day group banner at the top of the grid.
            Rectangle {
                anchors.top: parent.top
                anchors.topMargin: 8
                anchors.left: parent.left
                anchors.leftMargin: 20
                id: dayBanner
                // Clicking the day selects all of it, or clears it again (#388).
                readonly property bool allSelected: page.selectedCount > 0 && grid.stickyRow >= 0
                    && Photos.revision >= 0 && page.dayAllSelected(grid.stickyRow)
                visible: Photos.count > 0 && grid.stickyDay.length > 0
                height: 28
                width: dayCheck.width + 6 + stickyDayTxt.implicitWidth + 24
                radius: Theme.pill(height)
                color: allSelected
                    ? Theme.secondaryContainer
                    : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b,
                              dayArea.containsMouse ? 1 : 0.92)
                border.width: Theme.graphite || Theme.focusVisible(dayBanner) ? 1 : 0
                border.color: Theme.focusVisible(dayBanner) ? Theme.primary : Theme.outlineVariant
                activeFocusOnTab: visible
                Accessible.role: Accessible.CheckBox
                Accessible.name: grid.stickyDay
                Accessible.checkable: true
                Accessible.checked: allSelected
                Accessible.onPressAction: page.toggleDay(grid.stickyRow)
                Keys.onSpacePressed: page.toggleDay(grid.stickyRow)
                Keys.onReturnPressed: page.toggleDay(grid.stickyRow)

                Rectangle {
                    id: dayCheck
                    anchors.left: parent.left
                    anchors.leftMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    width: 14
                    height: 14
                    radius: 7
                    color: dayBanner.allSelected ? Theme.primary : "transparent"
                    border.width: dayBanner.allSelected ? 0 : 1.5
                    border.color: Theme.surfaceContentVariant
                    Icon {
                        anchors.centerIn: parent
                        visible: dayBanner.allSelected
                        name: Icons.check
                        stroke: 3
                        size: 12
                        color: Theme.primaryContent
                    }
                }
                Txt {
                    id: stickyDayTxt
                    anchors.left: dayCheck.right
                    anchors.leftMargin: 6
                    anchors.verticalCenter: parent.verticalCenter
                    role: "label"
                    size: 12
                    text: grid.stickyDay
                    color: dayBanner.allSelected ? Theme.secondaryContainerContent : Theme.surfaceContent
                }
                MouseArea {
                    id: dayArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: page.toggleDay(grid.stickyRow)
                }
            }
        }
    }

    PhotosTransferCard {
        id: transferCard
        page: page
        objectName: "photoTransferCard"
        z: 20
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 12
        width: Math.max(0, Math.min(352, parent.width - 24))
        height: Math.max(0, Math.min(transferColumn.implicitHeight + 26,
                                    Math.max(170, page.height * 0.45), page.height - 24))
        readonly property var job: page.photoDownload
        readonly property bool jobDone: job !== null && job.done === true
        readonly property bool hasTransfers: {
            for (let i = 0; i < transferItems.count; i++) {
                const row = transferItems.itemAt(i)
                if (row && row.relevant)
                    return true
            }
            return false
        }
        visible: page.photosActive && (Photos.saving || hasTransfers || jobDone)
        radius: Theme.radiusMd
        color: Theme.menuSurface
        border.width: 1
        border.color: Theme.outlineVariant
        Accessible.role: Accessible.Pane
        Accessible.name: qsTr("Transfers")

        Flickable {
            id: transferViewport
            anchors.fill: parent
            anchors.margins: 13
            clip: true
            contentWidth: width
            contentHeight: transferColumn.implicitHeight
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: transferColumn
                width: transferViewport.width
                spacing: 9
                RowLayout {
                    width: parent.width
                    spacing: 10
                    Rectangle {
                        Layout.preferredWidth: 32
                        Layout.preferredHeight: 32
                        Layout.alignment: Qt.AlignTop
                        radius: Theme.graphite ? Theme.radiusSm : Theme.pill(height)
                        color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                        border.width: Theme.graphite ? 1 : 0
                        border.color: Theme.outlineVariant
                        Icon {
                            anchors.centerIn: parent
                            size: Theme.iconSm
                            name: transferCard.jobDone ? Icons.check
                                : !transferCard.job ? Icons.folder
                                : transferCard.job.moving ? Icons.send : Icons.download
                            color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                        }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 3
                        Txt {
                            objectName: "photoTransferTitle"
                            Layout.fillWidth: true
                            role: "title"
                            size: 14
                            wrapMode: Text.Wrap
                            elide: Text.ElideNone
                            text: {
                                if (!transferCard.job)
                                    return page.deviceName.length > 0
                                        ? qsTr("Transfers · %1").arg(page.deviceName) : qsTr("Transfers")
                                if (transferCard.jobDone) {
                                    const completed = Number(transferCard.job.completed || 0)
                                    const total = Number(transferCard.job.total || 0)
                                    if (transferCard.job.stopped) {
                                        if (completed > 0) {
                                            if (transferCard.job.moving) {
                                                return completed === 1
                                                    ? qsTr("Moved 1 of %1 photos").arg(total)
                                                    : qsTr("Moved %1 of %2 photos").arg(completed).arg(total)
                                            }
                                            return completed === 1
                                                ? qsTr("Copied 1 of %1 photos").arg(total)
                                                : qsTr("Copied %1 of %2 photos").arg(completed).arg(total)
                                        }
                                        return transferCard.job.moving ? qsTr("Move stopped") : qsTr("Copy stopped")
                                    }
                                    if (transferCard.job.moving) {
                                        return completed === 1
                                            ? qsTr("Moved 1 photo")
                                            : qsTr("Moved %1 photos").arg(completed)
                                    }
                                    return completed === 1
                                        ? qsTr("Copied 1 photo")
                                        : qsTr("Copied %1 photos").arg(completed)
                                }
                                return transferCard.job.total === 1
                                    ? (transferCard.job.moving ? qsTr("Moving 1 item") : qsTr("Saving 1 item"))
                                    : transferCard.job.moving ? qsTr("Moving %1 items").arg(transferCard.job.total)
                                                              : qsTr("Saving %1 items").arg(transferCard.job.total)
                            }
                        }
                        Txt {
                            id: destination
                            Layout.fillWidth: true
                            visible: transferCard.job !== null
                            role: "bodySmall"
                            muted: true
                            elide: Text.ElideMiddle
                            text: transferCard.job ? qsTr("To %1").arg(transferCard.job.folder) : ""
                            HoverHandler { id: pathHover }
                            Accessible.description: transferCard.job ? transferCard.job.folder : ""
                            // The whole path while the pointer is on a shortened one.
                            Rectangle {
                                visible: destination.truncated && pathHover.hovered
                                z: 10
                                x: 0
                                y: destination.height + 4
                                width: Math.min(fullPath.implicitWidth + 16, transferCard.width - 26)
                                height: fullPath.implicitHeight + 10
                                radius: Theme.radiusSm
                                color: Theme.menuSurface
                                border.width: 1
                                border.color: Theme.outlineVariant
                                Txt {
                                    id: fullPath
                                    anchors.left: parent.left
                                    anchors.leftMargin: 8
                                    y: 5
                                    width: parent.width - 16
                                    role: "bodySmall"
                                    elide: Text.ElideMiddle
                                    text: destination.text
                                }
                            }
                        }
                    }
                    IconButton {
                        objectName: "closeTransferCard"
                        Layout.alignment: Qt.AlignTop
                        visible: transferCard.jobDone
                        compact: true
                        iconSize: 16
                        iconPath: Icons.close
                        label: qsTr("Close")
                        onClicked: Photos.dismissDownload()
                    }
                }
                Rectangle {
                    width: parent.width
                    height: 1
                    visible: !transferCard.jobDone
                        || transferCard.job.canShowFiles === true
                        || String(transferCard.job.statusText || "").length > 0
                    color: Theme.outlineVariant
                }
                Txt {
                    objectName: "photoTransferStatus"
                    width: parent.width
                    visible: transferCard.jobDone && String(transferCard.job.statusText || "").length > 0
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.Wrap
                    elide: Text.ElideNone
                    text: transferCard.job ? String(transferCard.job.statusText || "") : ""
                }
                Row {
                    anchors.right: parent.right
                    visible: transferCard.jobDone && transferCard.job.canShowFiles === true
                    spacing: 8
                    Button {
                        objectName: "showDownloadedFilesButton"
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.folder
                        text: qsTr("Show files")
                        onClicked: Photos.showDownloadedFiles()
                    }
                }
                Txt {
                    width: parent.width
                    visible: transferCard.job !== null && !transferCard.jobDone && transferCard.job.batches > 1
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.Wrap
                    elide: Text.ElideNone
                    text: transferCard.job ? qsTr("Batch %1/%2 · %3 saved · %4 queued")
                        .arg(transferCard.job.batch).arg(transferCard.job.batches)
                        .arg(transferCard.job.completed).arg(transferCard.job.queued) : ""
                }
                Txt {
                    width: parent.width
                    visible: Photos.saving && !transferCard.hasTransfers && !transferCard.jobDone
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.Wrap
                    elide: Text.ElideNone
                    text: qsTr("Preparing or finishing photos…")
                }
                Repeater {
                    id: transferItems
                    model: page.photosActive ? TransferList : null
                    delegate: Column {
                        id: transfer
                        required property string transferId
                        required property string deviceId
                        required property real progress
                        required property real done
                        required property real total
                        required property real rate
                        required property string status
                        readonly property bool relevant: deviceId === page.deviceId
                            && ["requested", "running", "waiting", "paused"].includes(status)
                            && (!transferCard.job || transferId === transferCard.job.id)
                        width: transferColumn.width
                        spacing: 5
                        visible: relevant

                        RowLayout {
                            width: parent.width
                            spacing: 8
                            Txt {
                                Layout.fillWidth: true
                                role: "bodySmall"
                                wrapMode: Text.Wrap
                                elide: Text.ElideNone
                                text: transfer.status === "paused" ? qsTr("Paused")
                                    : transfer.status === "waiting" ? qsTr("Waiting for %1").arg(page.deviceName)
                                    : qsTr("%1% · %2 / %3").arg(Math.round(transfer.progress * 100))
                                        .arg(page.formatBytes(transfer.done) || qsTr("0 B")).arg(page.formatBytes(transfer.total) || qsTr("0 B"))
                                        + (transfer.rate > 0 ? " · " + qsTr("%1/s").arg(page.formatBytes(transfer.rate)) : "")
                            }
                            Row {
                                spacing: 4
                                IconButton {
                                    tonal: true
                                    iconSize: 16
                                    visible: transfer.status === "running" || transfer.status === "paused"
                                    iconPath: transfer.status === "paused" ? Icons.play : Icons.pause
                                    label: transfer.status === "paused" ? qsTr("Resume") : qsTr("Pause")
                                    onClicked: transfer.status === "paused" ? TransferList.resume(transfer.transferId)
                                        : TransferList.pause(transfer.transferId)
                                }
                                IconButton {
                                    iconSize: 16
                                    iconPath: Icons.close
                                    label: qsTr("Cancel transfer")
                                    onClicked: TransferList.cancel(transfer.transferId)
                                }
                            }
                        }
                        Rectangle {
                            width: parent.width
                            height: 4
                            radius: 2
                            color: Theme.outlineVariant
                            Accessible.role: Accessible.ProgressBar
                            Accessible.name: qsTr("Transfer progress")
                            Accessible.description: qsTr("%1%").arg(Math.round(transfer.progress * 100))
                            Rectangle {
                                width: parent.width * Math.max(0, Math.min(1, transfer.progress))
                                height: parent.height
                                radius: parent.radius
                                color: transfer.status === "paused" ? Theme.surfaceContentVariant : Theme.primary
                            }
                        }
                    }
                }
            }
        }
        ScrollRail { flick: transferViewport; inset: 2 }
    }

    // ---- In-app Photo & Video Viewer Overlay ----
    Rectangle {
        id: viewer
        readonly property bool opened: page.viewerIndex >= 0 && page.viewedItem !== null
        anchors.fill: parent
        visible: opacity > 0
        opacity: opened ? 1.0 : 0.0
        scale: opened || Theme.reduceMotion ? 1.0 : 0.96
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        color: Theme.surface
        z: 10

        // Absorb background clicks, hover, and wheel events so they do not
        // pass through to the album sidebar or photo grid underneath.
        MouseArea {
            anchors.fill: parent
            enabled: viewer.opened
            acceptedButtons: Qt.AllButtons
            hoverEnabled: true
            onClicked: page.confirmViewerDelete = false
            onWheel: (wheel) => wheel.accepted = true
        }

        // Viewer top bar.
        Item {
            id: viewerBar
            width: parent.width
            height: Math.max(60, viewerActions.height + 16)

            IconButton {
                id: closeViewerBtn
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.back
                label: qsTr("Back to gallery")
                onClicked: page.viewerIndex = -1
            }

            Column {
                anchors.left: closeViewerBtn.right
                anchors.leftMargin: 12
                anchors.right: viewerActions.left
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2
                Txt {
                    width: parent.width
                    role: "title"
                    size: 15
                    elide: Text.ElideMiddle
                    text: page.viewedItem ? page.viewedItem.name : ""
                }
                Txt {
                    width: parent.width
                    role: "caption"
                    muted: true
                    elide: Text.ElideRight
                    text: {
                        if (!page.viewedItem) return ""
                        const parts = []
                        parts.push(Photos.ordinal(page.viewerIndex) + " / " + Photos.photoCount)
                        if (page.viewedItem.date > 0) {
                            const d = new Date(page.viewedItem.date)
                            parts.push(page.dayLabel(page.viewedItem.date) + " " + d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
                        }
                        if (page.viewedItem.width > 0 && page.viewedItem.height > 0)
                            parts.push(page.viewedItem.width + " × " + page.viewedItem.height)
                        if (page.viewedItem.size > 0)
                            parts.push(page.formatBytes(page.viewedItem.size))
                        return parts.join(" · ")
                    }
                }
            }

            PhotoActions {
                id: viewerActions
                anchors.right: parent.right
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(naturalWidth, viewerBar.width - 132)

                ToolbarIconButton {
                    id: viewerRotateLeft
                    objectName: "viewerRotateLeft"
                    visible: stage.zoomable
                    iconPath: Icons.rotateLeft
                    label: qsTr("Rotate left")
                    onClicked: {
                        page.confirmViewerDelete = false
                        stage.stageImage.rotateLeft()
                    }
                }

                ToolbarIconButton {
                    id: viewerRotateRight
                    objectName: "viewerRotateRight"
                    visible: stage.zoomable
                    iconPath: Icons.rotateRight
                    label: qsTr("Rotate right")
                    onClicked: {
                        page.confirmViewerDelete = false
                        stage.stageImage.rotateRight()
                    }
                }

                Button {
                    objectName: "viewerCopy"
                    visible: page.viewedItem !== null && (page.fileClipboard || !page.viewedItem.isVideo)
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.copy
                    text: qsTr("Copy")
                    enabled: !Photos.saving
                    onClicked: {
                        page.confirmViewerDelete = false
                        if (page.viewedItem) page.copyPhotoIds([page.viewedItem.id])
                    }
                }

                Button {
                    variant: "tonal"
                    size: "sm"
                    iconPath: page.viewedItem && page.viewedItem.isVideo ? Icons.play : Icons.openExternal
                    text: page.viewedItem && page.viewedItem.isVideo ? qsTr("Play video") : qsTr("Open in Photos")
                    enabled: !Photos.saving
                    onClicked: {
                        page.confirmViewerDelete = false
                        if (page.viewedItem) Photos.openItem(page.viewedItem.id)
                    }
                }

                Button {
                    id: viewerDeleteButton
                    objectName: "viewerDelete"
                    visible: page.viewedItem !== null
                    variant: page.confirmViewerDelete ? "fill" : "tonal"
                    size: "sm"
                    iconPath: Icons.trash
                    text: page.confirmViewerDelete ? qsTr("Move to the phone's trash?") : qsTr("Delete")
                    Accessible.description: page.confirmViewerDelete ? page.viewerDeletePrompt : ""
                    enabled: !Photos.saving
                    onClicked: page.deleteViewed()
                }

                Button {
                    objectName: "viewerSave"
                    variant: "fill"
                    size: "sm"
                    iconPath: Icons.download
                    busy: Photos.saving
                    enabled: page.canTransfer
                    text: qsTr("Save")
                    onClicked: {
                        page.confirmViewerDelete = false
                        if (page.viewedItem) page.savePhotoIds([page.viewedItem.id], "")
                    }
                }

                Button {
                    variant: "fill"
                    size: "sm"
                    iconPath: Icons.send
                    text: qsTr("Move")
                    enabled: page.viewedItem !== null && page.canTransfer
                    onClicked: if (page.viewedItem) moveSheet.ask([page.viewedItem.id])
                }

                Button {
                    visible: page.viewedItem !== null && (Qt.platform.os === "windows" || Qt.platform.os === "osx")
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.share
                    text: qsTr("Share")
                    enabled: page.canTransfer
                    onClicked: {
                        page.confirmViewerDelete = false
                        if (page.viewedItem) Photos.shareItems([page.viewedItem.id])
                    }
                }

                // Save to folder and the rest of the photo menu (#1104).
                ToolbarIconButton {
                    id: viewerMore
                    objectName: "viewerMore"
                    visible: page.viewedItem !== null
                    iconPath: Icons.more
                    label: qsTr("More")
                    onClicked: {
                        page.confirmViewerDelete = false
                        page.showPhotoMenu(page.actionIds, viewerMore)
                    }
                }
            }

            Divider { anchors.bottom: parent.bottom; width: parent.width }
        }

        // Main photo/video stage.
        PhotosViewerStage {
            id: stage
            page: page
            viewerBar: viewerBar
            property alias stageImage: stageImage
            anchors.top: viewerBar.bottom
            anchors.bottom: parent.bottom
            width: parent.width
            clip: true
            TapHandler {
                acceptedButtons: Qt.RightButton
                onTapped: (point) => page.showPhotoMenu(page.actionIds, null, stage,
                                                        point.position.x, point.position.y)
            }
            readonly property bool zoomable: page.viewedItem !== null && !page.viewedItem.isVideo

            // Zoom (#587) and rotate (#1503), in ZoomImage: the wheel, a double click,
            // dragging, and 90° turns.
            ZoomImage {
                id: stageImage
                objectName: "stageImage"
                anchors.fill: parent
                zoomable: stage.zoomable
                // Each photo opens fitted.
                resetKey: page.viewerId
                // The full photo couldn't be shown here (HEIC, which Qt can't
                // read, from a phone app before 0.1.6, which sends no JPEG of
                // it, #559): the preview stays, and Open in Photos shows it.
                property bool fullFailed: false
                readonly property string fullUrl: page.viewedItem && !page.viewedItem.isVideo && page.viewedItem.fullUrl ? page.viewedItem.fullUrl : ""
                onFullUrlChanged: fullFailed = false
                source: {
                    if (!page.viewedItem) return ""
                    if (fullUrl.length > 0 && !fullFailed)
                        return fullUrl
                    return page.viewedItem.thumb || ""
                }
                onStatusChanged: if (status === Image.Error && fullUrl.length > 0 && source == fullUrl) fullFailed = true
            }

            Rectangle {
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 20
                anchors.horizontalCenter: parent.horizontalCenter
                visible: stageImage.fullFailed && page.viewedItem !== null && !page.viewedItem.isVideo
                width: Math.min(parent.width - 48, cannotShow.implicitWidth + 28)
                height: cannotShow.implicitHeight + 16
                radius: Theme.radiusMd
                color: Theme.surfaceContainerHigh
                Txt {
                    id: cannotShow
                    anchors.centerIn: parent
                    width: Math.min(implicitWidth, parent.width - 28)
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    horizontalAlignment: Text.AlignHCenter
                    text: qsTr("This photo's format can't be shown here at full size. Open in Photos shows it.")
                }
            }

            // Loading badge while full-resolution photo is downloading in background.
            Rectangle {
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 20
                anchors.horizontalCenter: parent.horizontalCenter
                visible: page.viewedItem !== null
                    && !page.viewedItem.isVideo
                    && (!page.viewedItem.fullUrl || page.viewedItem.fullUrl.length === 0)
                    && Photos.busyItem === page.viewedItem.id
                height: 32
                width: loadingRow.implicitWidth + 24
                radius: Theme.pill(height)
                color: Theme.surfaceContainerHigh
                border.width: Theme.graphite ? 1 : 0
                border.color: Theme.outlineVariant
                Row {
                    id: loadingRow
                    anchors.centerIn: parent
                    spacing: 8
                    Spinner { width: 14; height: 14; anchors.verticalCenter: parent.verticalCenter }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        role: "caption"
                        text: qsTr("Loading full resolution…")
                    }
                }
            }

            // Video play button overlay in viewer.
            Rectangle {
                id: playOverlayBtn
                anchors.centerIn: parent
                visible: page.viewedItem !== null && !!page.viewedItem.isVideo
                readonly property bool busy: Photos.saving && page.viewedItem !== null && Photos.busyItem === page.viewedItem.id
                enabled: !Photos.saving
                width: 76; height: 76
                radius: 38
                color: Qt.rgba(0, 0, 0, 0.68)
                border.width: 2
                border.color: "#ffffff"
                opacity: enabled || busy ? 1 : 0.45
                scale: playTap.pressed && enabled ? Theme.pressScale : 1
                Behavior on scale { enabled: !Theme.reduceMotion; SpringAnimation { spring: Theme.springSnappy; damping: Theme.dampingSnappy } }
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Play video")
                Accessible.onPressAction: if (playOverlayBtn.enabled && page.viewedItem) Photos.openItem(page.viewedItem.id)
                Keys.onPressed: (event) => {
                    if (playOverlayBtn.enabled
                        && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                        if (page.viewedItem)
                            Photos.openItem(page.viewedItem.id)
                        event.accepted = true
                    }
                }
                Rectangle {
                    anchors.fill: parent
                    anchors.margins: -3
                    radius: parent.radius + 3
                    color: "transparent"
                    border.width: 2
                    border.color: Theme.primary
                    visible: Theme.focusVisible(playOverlayBtn)
                }
                Icon {
                    anchors.centerIn: parent
                    visible: !playOverlayBtn.busy
                    size: 32
                    name: Icons.play
                    filled: true
                    opticalX: 1
                    color: "#ffffff"
                }
                Spinner {
                    anchors.centerIn: parent
                    visible: playOverlayBtn.busy
                    width: 28; height: 28
                    color: "#ffffff"
                }
                HoverHandler { cursorShape: playOverlayBtn.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor }
                TapHandler {
                    id: playTap
                    enabled: playOverlayBtn.enabled
                    onTapped: if (page.viewedItem) Photos.openItem(page.viewedItem.id)
                }
            }

            // Previous photo button (Left arrow).
            IconButton {
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                width: 44; height: 44
                tonal: true
                visible: page.viewerStep(-1) >= 0
                iconPath: Icons.back
                label: qsTr("Previous photo")
                onClicked: page.stepViewer(-1)
            }

            // Next photo button (Right arrow).
            IconButton {
                anchors.right: parent.right
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                width: 44; height: 44
                tonal: true
                visible: page.viewerStep(1) >= 0
                iconPath: Icons.chevronRight
                label: qsTr("Next photo")
                onClicked: page.stepViewer(1)
            }
        }
    }

    // ---- Album row component ----
    component AlbumRow: PhotosAlbumRow {
        id: albumRow
        property string albumId
        property string title
        property int count: 0
        property string thumbUrl
        property bool selected: false
        signal clicked

        height: 54
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: albumRow.title
        Accessible.onPressAction: albumRow.clicked()
        Keys.onReturnPressed: albumRow.clicked()
        Keys.onEnterPressed: albumRow.clicked()
        Keys.onSpacePressed: albumRow.clicked()

        Rectangle {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            anchors.topMargin: 2
            anchors.bottomMargin: 2
            radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
            color: albumRow.selected
                ? Theme.secondaryContainer
                : albumHover.hovered
                  ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
                  : "transparent"
            border.width: Theme.focusVisible(albumRow) ? 2 : (Theme.graphite && albumRow.selected ? 1 : 0)
            border.color: Theme.focusVisible(albumRow) ? Theme.primary : Theme.surfaceContent

            Item {
                id: coverBox
                anchors.left: parent.left
                anchors.leftMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                width: 36; height: 36
                Rectangle {
                    anchors.fill: parent
                    radius: Theme.radiusSm
                    color: Theme.surfaceContainerHigh
                    Icon {
                        anchors.centerIn: parent
                        size: 18
                        name: Icons.photo
                        color: Theme.surfaceContentVariant
                        visible: coverImg.status !== Image.Ready
                    }
                    Image {
                        id: coverImg
                        autoTransform: true
                        anchors.fill: parent
                        asynchronous: true
                        fillMode: Image.PreserveAspectCrop
                        sourceSize: Qt.size(72, 72)
                        source: albumRow.thumbUrl
                        visible: status === Image.Ready
                    }
                }
            }

            Column {
                anchors.left: coverBox.right
                anchors.leftMargin: 10
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                spacing: 1
                Txt {
                    width: parent.width
                    role: "body"
                    elide: Text.ElideRight
                    color: albumRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                    text: albumRow.title
                }
                Txt {
                    width: parent.width
                    role: "caption"
                    muted: !albumRow.selected
                    color: albumRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                    text: qsTr("%1").arg(albumRow.count)
                }
            }
        }

        HoverHandler { id: albumHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: albumRow.clicked() }
    }

    // ---- Virtualized GridView cell component ----
    component PhotoTile: PhotosPhotoTile {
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
        GridView.onPooled: {
            if (requestedThumbId.length > 0 && thumb.length === 0) {
                Photos.dropThumb(requestedThumbId)
                requestedThumbId = ""
            }
        }
        GridView.onReused: checkThumb()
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
            border.width: tile.selected ? 3 : (Theme.focusVisible(tile) ? 2 : (Theme.graphite ? 1 : 0))
            border.color: (tile.selected || Theme.focusVisible(tile)) ? Theme.primary : Theme.outlineVariant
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
                        ? page.shortDayLabel(tile.date) : ""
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
                Accessible.name: qsTr("Select photo")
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

            HoverHandler { id: tileHover; cursorShape: Qt.PointingHandCursor }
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
                    if (!tile.isVideo && tile.fullUrl.length === 0)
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
                            // Unwind MouseArea::onPositionChanged before starting the nested
                            // OS drag loop so a concurrent gallery refresh cannot recycle this
                            // delegate mid-delivery (#1143).
                            const dragId = tile.itemId
                            Qt.callLater(() => Photos.startDrag(dragId))
                        }
                    }
                }
                onReleased: if (page.banding) page.endBand()
                onCanceled: if (page.banding) page.endBand()
                // Scrolled far enough to be dropped while painting a box: stop there.
                Component.onDestruction: if (pressed && page.banding) page.endBand()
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

    // ---- The phone's files ----
    PhoneFilesPane {
        id: filesPane
        objectName: "photosFiles"
        anchors.fill: parent
        visible: page.showingFiles
        active: page.active && page.showingFiles
        deviceId: page.deviceId
        deviceName: page.deviceName
        sections: page.sections
        onSectionPicked: (value) => page.showSection(value)
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: 10
        radius: Theme.radiusLg
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: opacity > 0
        opacity: AppController.highlightTarget === "photos:main" ? 1.0 : 0.0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    }

    ContextMenu {
        id: photoMenu
        objectName: "photosContextMenu"
        onChosen: (key) => page.photoMenuChosen(key)
    }
}
