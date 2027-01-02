// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts
import app.nectarlink

// Photos: the phone's gallery on the PC. Albums on the left, a virtualized
// GridView of thumbnails grouped by day on the right, multi-select, Save (to
// a chosen folder or Downloads\Nectarlink), Copy to clipboard, Open in the
// Windows Photos app, and an in-app viewer with arrow-key navigation, where a
// phone's videos play too (PhotosVideo).
// When the phone shares its storage, a Photos | Files switch heads the left
// column, and Files shows the phone's folders (PhoneFilesPane, #761).
Item {
    id: page
    property bool active: false
    // The switch to this page is over (PageHost).
    property bool settled: active
    property string deviceId
    property string deviceName

    readonly property var albums: { try { return JSON.parse(Photos.albums) } catch (e) { return [] } }
    SyncModel { id: albumModel }
    onAlbumsChanged: albumModel.sync(albums)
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
            viewer.closeNow()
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

    // Dragging a photo out: it comes over first, and the drag starts once it's
    // here, if the button is still held. Let go before, it's here for the next one.
    property string dragId: ""
    property bool dragHeld: false
    readonly property bool dragWaiting: dragHeld && Photos.dragReady !== dragId
    function dragPhoto(id) {
        dragId = id
        dragHeld = true
        if (Photos.dragReady === id) Qt.callLater(dragIfHeld)
        else Photos.prepareDrag(id)
    }
    function releaseDrag() { dragHeld = false }
    // Queued, so the system's nested drag loop starts outside the pointer's
    // delivery and a gallery refresh can't recycle the tile meanwhile (#1143).
    // By then the button may be up.
    function dragIfHeld() {
        if (!dragHeld || Photos.dragReady !== dragId) return
        dragHeld = false
        Photos.startDrag(dragId)
    }

    // The shown album's place in the list (-1 for all photos), and which way
    // it was from the last one until its photos are there.
    property int albumPlace: -1
    property int albumWay: 0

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
            // Another album comes from the way it is in the list, once its
            // photos are there.
            if (page.albumWay !== 0 && Photos.count > 0) {
                gridTurn.come(0, page.albumWay * Theme.pageTravel)
                page.albumWay = 0
            }
        }
        function onMoreChanged() { grid.maybeLoadOlder() }
        function onAlbumChanged() {
            const place = page.albums.findIndex(a => a.id === Photos.album)
            page.albumWay = Math.sign(place - page.albumPlace)
            page.albumPlace = place
        }
        function onDragReadyChanged() { if (page.dragHeld) Qt.callLater(page.dragIfHeld) }
    }
    onViewerIndexChanged: if (viewerIndex < 0) viewerId = ""
    // The viewer's Delete asks once more too, for the photo it shows (#734).
    property bool confirmViewerDelete: false
    onViewerIdChanged: {
        confirmViewerDelete = false
        // One video at a time, and only the one that's shown.
        if (VideoPlayer.item.length > 0 && VideoPlayer.item !== viewerId)
            VideoPlayer.close()
    }
    // The viewed video plays here, or was started and is paused.
    readonly property bool videoStarted: viewerId.length > 0 && VideoPlayer.item === viewerId
    property bool videoFullscreen: false
    onVideoStartedChanged: if (!videoStarted) videoFullscreen = false
    // Back from full screen the keys work here again.
    onVideoFullscreenChanged: if (!videoFullscreen && windowShown) Window.window.requestActivate()
    // Plays the viewed video here, or in the default player where this PC or
    // an older phone app can't.
    function playViewed() {
        confirmViewerDelete = false
        if (!viewedItem)
            return
        if (VideoPlayer.canPlay(viewedItem.id))
            VideoPlayer.open(viewedItem.id)
        else
            Photos.openItem(viewedItem.id)
    }
    function openViewedElsewhere() {
        videoFullscreen = false
        VideoPlayer.pause()
        if (viewedItem)
            Photos.openItem(viewedItem.id)
    }
    // Another page is in front: it waits, and full screen ends. The window
    // closed to the tray: it's over, and nothing more is read.
    onPhotosActiveChanged: {
        if (!photosActive && videoStarted) {
            videoFullscreen = false
            VideoPlayer.pause()
        }
    }
    readonly property bool windowShown: Window.window !== null && Window.window.visible
    onWindowShownChanged: if (!windowShown && videoStarted) VideoPlayer.close()
    Component.onDestruction: if (videoStarted) VideoPlayer.close()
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
    // What the viewer draws: the last photo stays while it goes back.
    readonly property var shownItem: viewedItem || lastViewed
    property var lastViewed: null
    onViewedItemChanged: if (viewedItem) lastViewed = viewedItem
    // The tile that shows this photo, or null when it's gone or scrolled away.
    function tileOf(id) {
        const row = id.length > 0 ? Photos.rowOf(id) : -1
        const tile = row >= 0 ? grid.itemAtIndex(row) : null
        if (!tile || !tile.isPhoto || tile.itemId !== id || !gridPane.visible)
            return null
        const y = tile.mapToItem(gridContainer, 0, 0).y
        return y >= -tile.height / 4 && y < gridContainer.height ? tile.card : null
    }
    readonly property var viewedItem: {
        if (Photos.revision < 0 || viewerIndex < 0 || viewerIndex >= Photos.count)
            return null
        try { return JSON.parse(Photos.itemAt(viewerIndex)) } catch (e) { return null }
    }

    // ---- An iPhone ----
    readonly property bool iphone: Iphone.is(page.deviceId)
    readonly property bool asleep: Iphone.asleep(page.deviceId)
    // Its app doesn't share photos yet.
    readonly property bool notHere: Iphone.out(photosFeature)
    // It takes "Ask on phone", to choose more photos there.
    readonly property bool takesAsks: {
        if (AppController.capsRevision < 0 || page.deviceId.length === 0)
            return false
        try { return Boolean(JSON.parse(AppController.peerPermissions(page.deviceId) || "{}").canAsk) } catch (e) { return false }
    }
    // Asked to choose more photos on the phone, until it's worth asking again.
    property bool askedForMore: false
    // The first answer takes long: a large library, or photos in iCloud.
    property int slowAfterMs: 8000
    property bool slow: false
    readonly property bool waitingForFirst: Photos.status === "loading" && Photos.count === 0
    onWaitingForFirstChanged: slow = false
    Timer {
        interval: page.slowAfterMs
        running: page.photosActive && page.waitingForFirst
        onTriggered: page.slow = true
    }
    Timer {
        interval: 60000
        running: page.askedForMore
        onTriggered: page.askedForMore = false
    }
    // Whether `ids` has a HEIC photo, which an iPhone can send as JPEG.
    function hasHeic(ids) {
        return ids.some(id => {
            const row = Photos.rowOf(id)
            if (row < 0) return false
            try { return /\.hei[cf]$/i.test(JSON.parse(Photos.itemAt(row)).name) } catch (e) { return false }
        })
    }

    readonly property bool canTransfer: !Photos.saving
        && (Photos.status === "ready" || (Photos.status === "loading" && Photos.count > 0))
    // Not dropped from memory (PageHost) while photos are chosen, one is
    // open, or something is on its way.
    readonly property bool keepBuilt: selectMode || selectedIds.length > 0 || viewerIndex >= 0 || Photos.saving
        || PhoneFiles.job.length > 0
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

    // An iPhone's IDs don't say what an item is.
    function isVideoId(id) {
        const row = Photos.rowOf(id)
        return row >= 0 && !!(JSON.parse(Photos.itemAt(row)) || {}).isVideo
    }

    function canCopy(ids) {
        if (ids.length === 0 || Photos.saving)
            return false
        return fileClipboard ? canTransfer : (ids.length === 1 && !isVideoId(ids[0]))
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
            ...(page.iphone && !Preferences.iphonePhotosAsJpeg && page.hasHeic(page.menuIds)
                ? [{ key: "saveJpeg", label: qsTr("Save as JPEG"), icon: Icons.download, enabled: page.menuConnected }] : []),
            { key: "move", label: qsTr("Move"), icon: Icons.photo, enabled: page.menuConnected },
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
    // The viewer's "…": what its bar has no button for.
    function showViewerMenu(anchor) {
        if (!viewedItem || page.actionDialogOpen)
            return
        page.menuIds = [viewedItem.id]
        page.menuPhone = page.deviceId
        const entries = []
        if (stage.zoomable) {
            entries.push({ key: "rotateLeft", label: qsTr("Rotate left"), icon: Icons.rotateLeft,
                           enabled: true, hint: rotateLeftShortcut.nativeText },
                         { key: "rotateRight", label: qsTr("Rotate right"), icon: Icons.rotateRight,
                           enabled: true, hint: rotateRightShortcut.nativeText },
                         { separator: true },
                         { key: "open", label: qsTr("Open in Photos"), icon: Icons.openExternal, enabled: page.menuReady })
        } else {
            entries.push({ key: "open", label: qsTr("Open in the default player"), icon: Icons.openExternal, enabled: page.menuReady })
        }
        entries.push({ key: "saveToFolder", label: qsTr("Save to folder…"), icon: Icons.folder, enabled: page.menuConnected },
                     { key: "move", label: qsTr("Move"), icon: Icons.photo, enabled: page.menuConnected })
        photoMenu.openAt(anchor, 0, anchor.height, entries, true)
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
        case "open":
            VideoPlayer.pause()
            Photos.openItem(ids[0])
            break
        case "rotateLeft": stage.stageImage.rotateLeft(); break
        case "rotateRight": stage.stageImage.rotateRight(); break
        case "copy": page.copyPhotoIds(ids); break
        case "save": page.savePhotoIds(ids, ""); break
        case "saveJpeg": Photos.saveItemsAsJpeg(ids, ""); break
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
        return isVideoId(selectedIds[0])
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

    function formatVideoDuration(ms) {
        return Format.clock(!ms || ms <= 0 ? 0 : Math.max(1, Math.round(ms / 1000)))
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
        const way = viewerIndex < 0 ? 0 : Math.sign(index - viewerIndex)
        viewerIndex = index
        viewerId = Photos.idAt(index)
        if (way !== 0)
            stage.turnTo(way)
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

    // The grid's shortcuts: not with the viewer, a menu or a sheet over it.
    readonly property bool gridKeys: photosActive && viewerIndex < 0 && !actionDialogOpen
        && !ModalStack.top(page.Window.window)

    // The grid's Delete: the first press asks, the next moves them to the
    // phone's trash.
    function deleteSelected() {
        if (!confirmDelete) {
            confirmDelete = true
            return
        }
        Photos.deleteItems(selectedIds)
        clearSelection()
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
    // With this phone's photos there already, it's asked again once the switch
    // to the page is over: a grid that changes in its fade holds it up.
    property bool readAgain: false
    function load() {
        readAgain = active && !settled && Photos.device === deviceId && Photos.count > 0
        if (!readAgain && active && deviceId.length > 0 && !showingFiles)
            Photos.open(deviceId)
    }
    onSettledChanged: if (settled && readAgain) load()
    onShowingFilesChanged: load()

    onActiveChanged: {
        if (active) {
            load()
        } else {
            confirmDelete = false
            confirmViewerDelete = false
        }
    }
    Component.onCompleted: {
        albumModel.sync(albums)
        load()
    }
    onDeviceIdChanged: {
        askedForMore = false
        clearSelection()
        viewerIndex = -1
        viewer.closeNow()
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
    // The photos run right to left in a right-to-left language. A video's time doesn't.
    readonly property int rightStep: LayoutMirroring.enabled ? -1 : 1
    Shortcut {
        sequence: "Left"
        enabled: page.photosActive && (page.videoStarted || page.viewerStep(-page.rightStep) >= 0)
        onActivated: page.videoStarted ? stage.seekBy(-5000) : page.stepViewer(-page.rightStep)
    }
    Shortcut {
        sequence: "Right"
        enabled: page.photosActive && (page.videoStarted || page.viewerStep(page.rightStep) >= 0)
        onActivated: page.videoStarted ? stage.seekBy(5000) : page.stepViewer(page.rightStep)
    }
    // The way on from a video, whose arrow keys move in it.
    Shortcut {
        sequences: [StandardKey.MoveToPreviousPage]
        enabled: page.photosActive && page.viewerStep(-1) >= 0
        onActivated: page.stepViewer(-1)
    }
    Shortcut {
        sequences: [StandardKey.MoveToNextPage]
        enabled: page.photosActive && page.viewerStep(1) >= 0
        onActivated: page.stepViewer(1)
    }
    Shortcut {
        sequence: "F11"
        autoRepeat: false
        enabled: page.photosActive && page.videoStarted && !page.actionDialogOpen
        onActivated: page.videoFullscreen = true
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
        // Held down, it asks and doesn't answer itself.
        autoRepeat: false
        enabled: page.photosActive && viewer.opened && !Photos.saving
        onActivated: page.deleteViewed()
    }
    Shortcut {
        sequences: [StandardKey.Delete]
        autoRepeat: false
        enabled: page.gridKeys && page.selectedCount > 0 && !Photos.saving
        onActivated: page.deleteSelected()
    }
    Shortcut {
        sequences: [StandardKey.SelectAll]
        autoRepeat: false
        enabled: page.gridKeys && Photos.photoCount > 0
        onActivated: page.selectAllLoaded()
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
    }

    // The page's objects the grid's delegate needs, under names it doesn't
    // shadow: a delegate is a component of its own, so `page: page` inside it
    // would find its own required `page` property before the page's id.
    QtObject {
        id: delegateRefs
        readonly property Item pageItem: page
        readonly property GridView photoGrid: grid
    }

    FolderPicker {
        id: defaultFolderPicker
        what: "photo_folder"
        title: qsTr("Choose default folder for saved photos")
        onAccepted: Photos.chooseSaveFolder(selectedFolder.toString())
    }

    FolderPicker {
        id: saveToFolderPicker
        what: "save_photos"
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
    }

    readonly property bool phoneOffline: page.deviceId.length === 0 || page.notHere
        || (Photos.status === "offline" && Photos.count === 0 && page.albums.length === 0)

    // ---- No phone paired, or phone offline with nothing cached ----
    EmptyState {
        visible: page.phoneOffline && !page.showingFiles
        iconPath: Icons.photo
        title: page.deviceId.length === 0 ? qsTr("Photos")
            : page.notHere ? Iphone.title(page.photosFeature)
            : page.asleep ? Iphone.asleepTitle(page.deviceName)
            : qsTr("%1 isn't connected").arg(page.deviceName)
        body: page.deviceId.length === 0
            ? qsTr("Pair your phone to see its photos.")
            : page.notHere ? qsTr("NectarLink can't show an iPhone's photos on this PC yet.")
            : page.asleep ? qsTr("Open NectarLink on it to see its photos here.")
            : ""
        offline: page.deviceId.length > 0 && !page.notHere && !page.asleep
    }

    // ---- Photos | Files ----
    // One for both views, in the header each leaves free for it, so its
    // highlight slides over. Before them: their sheets open over it.
    Item {
        enabled: !viewer.covers
        visible: page.filesOffered && (page.showingFiles || !page.phoneOffline)
        width: albumPane.width
        height: 56
        Segmented {
            objectName: "photosSections"
            anchors.left: parent.left
            anchors.leftMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            options: page.sections
            value: page.showingFiles ? "files" : "photos"
            onPicked: (value) => page.showSection(value)
        }
    }

    // ---- Left pane: Albums list ----
    Item {
        id: albumPane
        // Tab stays in the viewer while it covers this.
        enabled: !viewer.covers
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

            Marker {
                objectName: "albumMarker"
                readonly property Item picked: Photos.album === "" ? allPhotos
                    : albumRepeater.count > 0 ? albumRepeater.itemAt(albumModel.indexOfId(Photos.album)) : null
                at: picked ? { key: Photos.album, x: 10, y: picked.y + 2,
                               width: albumCol.width - 20, height: picked.height - 4 } : null
                radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
                color: Theme.pageFill(Theme.secondaryContainer)
                border.width: Theme.graphite ? 1 : 0
                border.color: Theme.surfaceContent
            }
            Column {
                id: albumCol
                width: parent.width
                spacing: 2
                Glides {}

                AlbumRow {
                    id: allPhotos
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
                    id: albumRepeater
                    model: albumModel
                    delegate: AlbumRow {
                        required property string json
                        readonly property var entry: JSON.parse(json)
                        width: albumCol.width
                        albumId: entry.id
                        title: entry.name
                        count: entry.count || 0
                        thumbUrl: entry.thumb || ""
                        selected: Photos.album === entry.id
                        onClicked: {
                            page.clearSelection()
                            page.viewerIndex = -1
                            Photos.selectAlbum(entry.id)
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
        enabled: !viewer.covers
        visible: !page.phoneOffline && !page.showingFiles
        anchors.left: albumPane.right
        anchors.right: parent.right
        height: parent.height
        readonly property bool compactBar: width < 540 * Theme.textScale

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
                Glide { moves: false; comes: true }

                Txt {
                    id: albumTitle
                    objectName: "albumTitle"
                    anchors.verticalCenter: parent.verticalCenter
                    width: Math.min(implicitWidth, normalLeftRow.width)
                    role: "title"
                    size: 16
                    elide: Text.ElideRight
                    text: page.currentAlbumName
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    // Whole or not at all: the album list has the count too.
                    visible: Photos.photoCount > 0
                             && albumTitle.implicitWidth + normalLeftRow.spacing + implicitWidth <= normalLeftRow.width
                    role: "caption"
                    muted: true
                    text: Photos.more
                        ? qsTr("%1+ items").arg(Photos.photoCount)
                        : (Photos.photoCount === 1 ? qsTr("1 item") : qsTr("%n items", "", Photos.photoCount))
                }
            }

            PhotosToolbarActions {
                id: normalRightRow
                anchors.right: parent.right
                anchors.rightMargin: 16
                page: page
                gridPane: gridPane
                titleWidth: albumTitle.implicitWidth
                defaultFolderPicker: defaultFolderPicker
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
                Glide { moves: false; comes: true }

                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.close
                    label: qsTr("Cancel selection")
                    onClicked: page.clearSelection()
                }
                ChangingText {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "title"
                    size: 15
                    text: page.selectedCount > 0
                        ? (page.selectedCount === page.selectionLimit
                            ? qsTr("%n selected · limit reached", "", page.selectionLimit)
                            : qsTr("%n selected", "", page.selectedCount))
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
                Glide { moves: false; comes: true }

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
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.photo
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
                    variant: page.confirmDelete ? "danger" : "tonal"
                    id: gridDeleteButton
                    objectName: "gridDelete"
                    size: "sm"
                    iconPath: Icons.trash
                    text: page.confirmDelete ? qsTr("Move to the phone's trash?") : qsTr("Delete")
                    Accessible.description: page.confirmDelete ? page.gridDeletePrompt : ""
                    enabled: !Photos.saving
                    onClicked: page.deleteSelected()
                }

                // Rotate, move, save to a folder, open in the PC's photos app.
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

        // What's different about these photos: more once the phone is awake,
        // or only the ones its user chose.
        Rectangle {
            id: iphoneNote
            objectName: "photosNote"
            readonly property bool asleep: page.asleep && Photos.count > 0
            readonly property bool chosen: !asleep && Photos.limited && Photos.status !== "offline"
            readonly property bool canAskMore: chosen && page.takesAsks && !page.askedForMore
            anchors.top: toolbar.bottom
            width: parent.width
            height: visible ? Math.max(40, noteText.implicitHeight + 16) : 0
            visible: asleep || chosen
            color: Theme.pageFill(Theme.surfaceContainerLow)
            Txt {
                id: noteText
                objectName: "photosNoteText"
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: askMore.visible ? askMore.left : parent.right
                anchors.rightMargin: askMore.visible ? 8 : 20
                anchors.verticalCenter: parent.verticalCenter
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: iphoneNote.asleep ? qsTr("%1 is asleep. Open NectarLink on it to load more.").arg(page.deviceName)
                    : page.askedForMore ? qsTr("Sent. Choose more photos on %1.").arg(page.deviceName)
                    : qsTr("%1 shares only the photos you chose.").arg(page.deviceName)
                Accessible.role: Accessible.StaticText
            }
            Button {
                id: askMore
                objectName: "photosAskMore"
                anchors.right: parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                visible: iphoneNote.canAskMore
                variant: "text"
                size: "sm"
                text: qsTr("Choose more")
                onClicked: {
                    AppController.askPeer(page.deviceId, "permission:photos")
                    page.askedForMore = true
                }
            }
        }

        // Content area below toolbar.
        Item {
            id: gridContainer
            anchors.top: iphoneNote.bottom
            anchors.bottom: parent.bottom
            width: parent.width

            Spinner {
                anchors.centerIn: parent
                visible: page.waitingForFirst
            }
            Txt {
                objectName: "photosSlow"
                anchors.horizontalCenter: parent.horizontalCenter
                y: Math.round(parent.height / 2) + 34
                width: Math.min(360, parent.width - 40)
                visible: page.waitingForFirst && page.slow
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: page.iphone ? qsTr("Still loading. Keep NectarLink open on %1.").arg(page.deviceName)
                                  : qsTr("Still loading. A large library takes a while.")
            }

            // Permission / toggle / error state.
            EmptyState {
                visible: Photos.count === 0 && Photos.status !== "loading" && Photos.status !== "ready"
                iconPath: Icons.photo
                title: Photos.status === "off" ? qsTr("Photos are off for %1").arg(page.deviceName)
                    : Photos.status === "unsupported" ? qsTr("Allow photos on %1").arg(page.deviceName)
                    : Photos.status === "offline" ? (page.asleep ? Iphone.asleepTitle(page.deviceName)
                        : qsTr("%1 isn't connected").arg(page.deviceName))
                    : qsTr("Couldn't load photos")
                body: Photos.status === "off"
                    ? qsTr("Turn on Photos in Settings.")
                    : Photos.status === "offline" && page.asleep
                      ? qsTr("Open NectarLink on it to see its photos here.")
                      : ""
                offline: Photos.status === "offline" && !page.asleep
                actionText: Photos.status === "failed" ? qsTr("Try again") : ""
                onAction: Photos.refresh()
                LockChip {
                    anchors.horizontalCenter: parent.horizontalCenter
                    visible: label.length > 0
                    maxWidth: 360
                    feature: page.photosFeature
                }
            }

            // Empty album / library state.
            EmptyState {
                visible: Photos.status === "ready" && Photos.count === 0
                iconPath: Icons.photo
                title: qsTr("No photos or videos")
            }

            // Virtualized thumbnail grid grouped by day.
            // Drag it to a date: the day at the top shows beside it.
            ScrollRail { flick: grid; label: grid.stickyDay; wheel: false }
            WheelScroll {
                flick: grid
                notch: Math.max(132, grid.cellHeight * 0.85)
                maxAdvance: Math.max(grid.cellHeight * 2, grid.height * 0.75)
            }
            Glide { id: gridTurn; item: grid }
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
                property double scrolledAt: 0
                onContentYChanged: {
                    scrolledAt = Date.now()
                    maybeLoadOlder()
                }

                // Photos that come and go move the others: pictures, not text,
                // so the view does it itself, and only then. A tile that's
                // used again while scrolling is just where it belongs.
                property bool livens: false
                Connections {
                    target: Photos
                    function onRowsAboutToBeInserted() { grid.readyToMove() }
                    function onRowsAboutToBeRemoved() { grid.readyToMove() }
                }
                function readyToMove() {
                    livens = !Theme.reduceMotion && page.settled && page.Window.window !== null
                        && page.Window.window.placing !== true && Date.now() - scrolledAt > 100
                }
                remove: RowLeaves { on: grid.livens }
                displaced: Transition {
                    id: shifts
                    enabled: grid.livens
                    // Each row moves along by itself: a photo that goes to the
                    // next one, or the one before, comes in at its edge rather
                    // than across all the others.
                    readonly property bool turns: ViewTransition.item !== null
                        && ViewTransition.destination.y !== ViewTransition.item.y
                    readonly property real edge: (ViewTransition.item !== null
                        && ViewTransition.destination.y < ViewTransition.item.y) !== grid.LayoutMirroring.enabled
                        ? grid.cellWidth : -grid.cellWidth
                    PropertyAction { property: "y"; value: shifts.ViewTransition.destination.y }
                    NumberAnimation {
                        property: "x"
                        from: shifts.turns ? shifts.ViewTransition.destination.x + shifts.edge
                            : shifts.ViewTransition.item ? shifts.ViewTransition.item.x : 0
                        to: shifts.ViewTransition.destination.x
                        duration: Theme.smallTime
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.smallCurve
                    }
                }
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
                    return ms > 0 ? Format.day(ms) : ""
                }

                delegate: PhotoTile {
                    page: delegateRefs.pageItem
                    grid: delegateRefs.photoGrid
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
    }

    // ---- In-app Photo & Video Viewer Overlay ----
    Opener {
        id: viewer
        objectName: "photosViewer"
        // Out of the photo's tile, and back into the tile of the one shown last.
        readonly property bool wanted: page.viewerIndex >= 0 && page.viewedItem !== null
        onWantedChanged: {
            const photo = wanted ? page.viewedItem : page.lastViewed
            const tile = photo ? page.tileOf(photo.id) : null
            if (wanted) {
                stage.stageImage.reset()
                stage.large = tile === null || Theme.reduceMotion
                open(tile)
                const window = page.Window.window
                returnFocusTo = window ? window.activeFocusItem : null
                covers = true
                closeViewerBtn.forceActiveFocus()
            } else {
                // It lies in its tile the right way up.
                stage.stageImage.reset()
                from = tile
                close()
                covers = false
                if (returnFocusTo && returnFocusTo.visible)
                    returnFocusTo.forceActiveFocus()
                returnFocusTo = null
            }
        }
        onPartChanged: if (opened && part > 0.95) stage.large = true
        onClosed: page.lastViewed = null
        anchors.fill: parent
        fromRadius: Theme.radiusSm
        carries: [{ item: stage.stageImage.paper, from: from, fills: true }]
        z: 10

        // What had the keyboard before it opened gets it back.
        property Item returnFocusTo: null
        // Set by hand: the panes behind go off only once that's known.
        property bool covers: false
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
                    text: page.shownItem ? page.shownItem.name : ""
                }
                Txt {
                    width: parent.width
                    role: "caption"
                    muted: true
                    elide: Text.ElideRight
                    text: {
                        if (!page.shownItem) return ""
                        const parts = []
                        const row = Photos.rowOf(page.shownItem.id)
                        if (row >= 0)
                            parts.push(Photos.ordinal(row) + " / " + Photos.photoCount)
                        if (page.shownItem.date > 0) {
                            const d = new Date(page.shownItem.date)
                            parts.push(Format.day(page.shownItem.date) + " " + d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
                        }
                        if (page.shownItem.width > 0 && page.shownItem.height > 0)
                            parts.push(page.shownItem.width + " × " + page.shownItem.height)
                        if (page.shownItem.size > 0)
                            parts.push(Format.bytes(page.shownItem.size))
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

                Button {
                    objectName: "viewerPlay"
                    visible: page.viewedItem !== null && page.viewedItem.isVideo && !page.videoStarted
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.play
                    text: qsTr("Play video")
                    enabled: !Photos.saving
                    onClicked: page.playViewed()
                }

                ToolbarIconButton {
                    objectName: "viewerCopy"
                    visible: page.viewedItem !== null && (page.fileClipboard || !page.viewedItem.isVideo)
                    iconPath: Icons.copy
                    label: qsTr("Copy")
                    enabled: !Photos.saving
                    onClicked: {
                        page.confirmViewerDelete = false
                        if (page.viewedItem) page.copyPhotoIds([page.viewedItem.id])
                    }
                }

                ToolbarIconButton {
                    objectName: "viewerShare"
                    visible: page.viewedItem !== null && (Qt.platform.os === "windows" || Qt.platform.os === "osx")
                    iconPath: Icons.share
                    label: qsTr("Share")
                    enabled: page.canTransfer
                    onClicked: {
                        page.confirmViewerDelete = false
                        if (page.viewedItem) Photos.shareItems([page.viewedItem.id])
                    }
                }

                // Its question in words once pressed, in the error color.
                ToolbarIconButton {
                    id: viewerDeleteButton
                    objectName: "viewerDelete"
                    visible: page.viewedItem !== null
                    danger: page.confirmViewerDelete
                    iconPath: Icons.trash
                    text: page.confirmViewerDelete ? qsTr("Move to the phone's trash?") : ""
                    label: page.confirmViewerDelete ? "" : qsTr("Delete")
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

                // Rotate, move, save to a folder, open in the PC's photos app.
                ToolbarIconButton {
                    id: viewerMore
                    objectName: "viewerMore"
                    visible: page.viewedItem !== null
                    iconPath: Icons.more
                    label: qsTr("More")
                    onClicked: {
                        page.confirmViewerDelete = false
                        page.showViewerMenu(viewerMore)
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
        }

        Loader {
            active: page.videoFullscreen && page.videoStarted
            sourceComponent: PhotosVideoWindow {
                over: page.Window.window
                deviceName: page.deviceName
                onLeft: page.videoFullscreen = false
                onOpenElsewhere: page.openViewedElsewhere()
            }
        }
    }

    // ---- Album row component ----
    component AlbumRow: PhotosAlbumRow {
    }

    // ---- Virtualized GridView cell component ----
    component PhotoTile: PhotosPhotoTile {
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
    }

    ContextMenu {
        id: photoMenu
        objectName: "photosContextMenu"
        onChosen: (key) => page.photoMenuChosen(key)
    }
}
