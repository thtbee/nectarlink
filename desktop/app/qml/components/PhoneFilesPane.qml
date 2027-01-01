// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import QtQuick.Window
import app.nectarlink

// The phone's files: the Files view of the Photos page (#761, #734). Places
// (the phone's storage and its known folders) on the left; the folder shown on
// the right, with a path bar, sort, search in the folder, multi-select, Open,
// Save, Rename, New folder, Move to another folder, Delete (asks first, as
// Photos does) and files dropped in or added to send. The path bar keeps the
// folder shown in view, folds the rest into "…", and turns into a field to
// type or paste a path (a click on its empty part, or Ctrl+L) (#1104).
// PhoneFiles (Rust) lists and does the work over the phone's storage
// service, when the phone allows it. Showing the phone in File Explorer is a
// switch of its own.
// Icons come from Icons.* through kindIcon() and placeIcon() only, so another
// icon set means changing those two.
Item {
    id: pane
    property bool active: false
    property string deviceId
    property string deviceName
    // The Photos | Files choice the Photos page shows in the header.
    property var sections: []
    signal sectionPicked(string value)

    readonly property var filesFeature: AppController.capsRevision >= 0 && deviceId.length > 0
        ? AppController.featureState(deviceId, "files.browse_phone") : ({})
    readonly property bool available: filesFeature.state === "available"
    // What the phone can be asked to allow (`perm.ask`) so its files show,
    // or "" when there's nothing to ask.
    readonly property string wayIn: {
        if (available || filesFeature.state !== "locked" || !online || !phoneTakesAsks)
            return ""
        return filesFeature.action === "allowOnPhone" ? "allow:" + filesFeature.target
            : filesFeature.action === "grantPermission" ? "permission:" + filesFeature.target : ""
    }
    readonly property bool online: DeviceList.revision >= 0 && deviceId.length > 0
        && Boolean(DeviceList.roleAt(DeviceList.rowOf(deviceId), "online"))
    readonly property bool phoneTakesAsks: {
        if (AppController.capsRevision < 0 || deviceId.length === 0)
            return false
        try { return Boolean(JSON.parse(AppController.peerPermissions(deviceId) || "{}").canAsk) } catch (e) { return false }
    }
    // The phone was asked for this just now: say so instead of asking again.
    property string asked: ""
    readonly property bool wasAsked: asked.length > 0 && asked === deviceId + "|" + wayIn
    property int askAgainMs: 60000
    Timer {
        id: askAgain
        interval: pane.askAgainMs
        onTriggered: pane.asked = ""
    }
    function askPhone() {
        if (wayIn.length === 0)
            return
        AppController.askPeer(deviceId, wayIn)
        asked = deviceId + "|" + wayIn
        askAgain.restart()
    }
    readonly property bool ready: available && PhoneFiles.status === "ready"
    readonly property bool busy: PhoneFiles.job.length > 0
    // Whether the phone takes a change now.
    readonly property bool canChange: ready && PhoneFiles.connected && PhoneFiles.canWrite && !busy
    readonly property bool canRead: ready && PhoneFiles.connected && !busy

    function parse(text) { try { return JSON.parse(text) } catch (e) { return [] } }
    readonly property var crumbs: parse(PhoneFiles.crumbs)
    readonly property var places: parse(PhoneFiles.places)
    // The rows shown, and the same rows as a model for the list: refreshed in
    // place, so a refresh keeps the list where it was scrolled to.
    property var rows: []
    property string listedFolder: ""
    property string listedQuery: ""
    SyncModel { id: rowModel }
    // The folder whose files are in the list, to know which way another is.
    property string turnedFrom: ""
    // Whether the files that stayed are in the same order: another sort, or
    // another folder, is a new list.
    function sameOrder(next) {
        const at = {}
        next.forEach((row, i) => { at[row.path] = i })
        let last = -1
        for (const row of rows) {
            const i = at[row.path]
            if (i === undefined)
                continue
            if (i < last)
                return false
            last = i
        }
        return true
    }
    function syncRows() {
        // One that comes twice shows once, as the list has it: a file that arrives while a
        // long folder loads moves the last one of a part into the next.
        const seen = {}
        const next = parse(PhoneFiles.rows).filter(row => seen[row.path] !== true && (seen[row.path] = true))
        const sameFolder = listedFolder === PhoneFiles.folder
        const y = listArea.fileList.contentY
        const cursorPath = listArea.fileList.currentIndex >= 0 && listArea.fileList.currentIndex < rows.length
            ? rows[listArea.fileList.currentIndex].path : ""
        const keeps = sameFolder && toolbar.searchField.text === listedQuery && sameOrder(next)
        // What's typed: PhoneFiles says its query after the rows.
        listedQuery = toolbar.searchField.text
        listArea.fileList.livens = keeps && rowModel.count > 0
        rows = next
        if (!keeps)
            rowModel.clear()
        rowModel.sync(next.map(row => Object.assign({ id: row.path }, row)))
        listedFolder = PhoneFiles.folder
        pruneSelection()
        if (sameFolder) {
            let index = -1
            for (let i = 0; cursorPath.length > 0 && i < next.length; i++) {
                if (next[i].path === cursorPath) {
                    index = i
                    break
                }
            }
            listArea.fileList.currentIndex = index
            Qt.callLater(() => listArea.fileList.contentY = Math.max(0, Math.min(y, listArea.fileList.contentHeight - listArea.fileList.height)))
        } else {
            listArea.fileList.currentIndex = -1
            listArea.fileList.positionViewAtBeginning()
        }
        if (ready && turnedFrom !== listedFolder) {
            // Into a folder it comes from ahead, out of one from behind.
            const out = listedFolder.length === 0 || turnedFrom.indexOf(listedFolder + "/") === 0
            listArea.turnTo(out ? -1 : 1)
            turnedFrom = listedFolder
        }
    }
    function urlStrings(list) {
        const out = []
        for (let i = 0; i < list.length; i++) {
            const url = list[i].toString()
            if (/^file:\/\//i.test(url)) out.push(url)
        }
        return out
    }
    readonly property string parentPath: crumbs.length > 1 ? crumbs[crumbs.length - 2].path : ""
    readonly property string folderName: crumbs.length > 1 ? crumbs[crumbs.length - 1].name : deviceName

    // ---- The path bar: a path as it shows, typing one, and why it didn't open ----
    function shownPath(path) { return "/" + path }
    property bool editingPath: false
    // What was typed last, to show again if the phone hasn't got that folder.
    property string typedPath: ""
    property string pathProblem: ""
    readonly property string pathMessage: pathProblem.length > 0 ? pathProblem : PhoneFiles.pathProblem
    function editPath() {
        if (!ready) return
        clearSelection()
        editingPath = true
        toolbar.pathField.text = shownPath(PhoneFiles.folder)
        toolbar.pathField.selectAll()
        toolbar.pathField.forceActiveFocus()
    }
    function goToTypedPath() {
        const problem = PhoneFiles.goToPath(toolbar.pathField.text)
        if (problem.length > 0) {
            pathProblem = problem
            return
        }
        typedPath = toolbar.pathField.text
        editingPath = false
        listArea.fileList.forceActiveFocus()
    }
    function leavePath() {
        editingPath = false
        typedPath = ""
        pathProblem = ""
        PhoneFiles.clearPathProblem()
    }
    function copyPath() {
        AppController.copyText(shownPath(PhoneFiles.folder))
    }

    // The search field opens from its icon, so the path keeps the room.
    property bool searchOpen: false

    // ---- Move to: what's picked goes to the folder opened next ----
    property var movingPaths: []
    property string movingFrom: ""
    readonly property bool moving: movingPaths.length > 0
    // Not where they are, nor into a folder being moved.
    readonly property bool canMoveHere: {
        if (!moving || !canChange) return false
        const here = PhoneFiles.folder
        if (here === movingFrom) return false
        for (let i = 0; i < movingPaths.length; i++) {
            const p = movingPaths[i]
            if (here === p || here.indexOf(p + "/") === 0) return false
        }
        return true
    }
    function startMove() {
        if (!canChange || selectedCount === 0) return
        confirmDelete = false
        movingPaths = selectedPaths.slice()
        movingFrom = PhoneFiles.folder
        clearSelection()
    }
    function moveHere() {
        if (!canMoveHere) return
        PhoneFiles.moveItems(movingPaths)
        cancelMove()
    }
    function cancelMove() {
        movingPaths = []
        movingFrom = ""
    }

    // ---- What a file is (the icon set lives here) ----
    function kindIcon(kind) {
        switch (kind) {
        case "folder": return Icons.folder
        case "image": return Icons.photo
        case "video": return Icons.video
        case "audio": return Icons.music
        case "document": return Icons.text
        case "package": return Icons.apps
        default: return Icons.file
        }
    }
    function placeIcon(name) {
        switch (name.toLowerCase()) {
        case "": return Icons.phone
        case "download": return Icons.download
        case "documents": return Icons.text
        case "dcim": return Icons.camera
        case "pictures": return Icons.photo
        case "movies": return Icons.video
        case "music": return Icons.music
        default: return Icons.folder
        }
    }
    function kindLabel(kind) {
        switch (kind) {
        case "folder": return qsTr("Folder")
        case "image": return qsTr("Picture")
        case "video": return qsTr("Video")
        case "audio": return qsTr("Audio")
        case "document": return qsTr("Document")
        case "archive": return qsTr("Archive")
        case "package": return qsTr("App package")
        default: return qsTr("File")
        }
    }
    function dateText(ms) {
        return ms > 0 ? new Date(ms).toLocaleString(Qt.locale(), Locale.ShortFormat) : ""
    }
    function bytesText(bytes) {
        return Format.bytes(bytes)
    }
    // The place the folder shown is in: the deepest one it's at or under.
    readonly property string currentPlace: {
        const folder = PhoneFiles.folder
        let best = ""
        for (let i = 0; i < places.length; i++) {
            const p = places[i].path
            if (p.length > best.length && (folder === p || folder.indexOf(p + "/") === 0))
                best = p
        }
        return best
    }

    // ---- Dragging out onto the PC (#1389) ----
    // A drag carries files that are on this PC: the ones picked come over
    // first (a job, with its progress and Stop), and the system drag starts
    // once they're here, at once while the button is still held.
    readonly property var readyToDrag: {
        try { return JSON.parse(PhoneFiles.dragReady) } catch (e) { return [] }
    }
    // What the last drag picked, while it comes over or waits to be dragged.
    property var dragPaths: []
    // The mouse still holds the drag that asked for them.
    property bool dragHeld: false
    // A system drag from here is under way: the list takes no drop meanwhile,
    // so files let go over it aren't sent back to the phone.
    property bool draggingOut: false
    // They came after the button was let go: say they're ready.
    property bool dragHint: false
    function sameSet(a, b) {
        if (a.length !== b.length) return false
        const x = a.slice().sort()
        const y = b.slice().sort()
        return x.every((v, i) => v === y[i])
    }
    function isReady(paths) { return paths.length > 0 && sameSet(paths, readyToDrag) }
    // The row at `index` was pressed and the pointer left the list with it:
    // it drags with the rest of the selection when it's picked, else alone.
    function dragFrom(index) {
        const row = rows[index]
        if (!row) return
        if (!isSelected(row.path)) selectOnly(index)
        const paths = selectedPaths.slice()
        dragHint = false
        if (isReady(paths)) {
            dragPaths = paths
            dragHeld = true
            Qt.callLater(dragOutIfHeld, paths)
        } else if (canRead) {
            dragPaths = paths
            dragHeld = true
            PhoneFiles.prepareDrag(paths)
        }
    }
    function dragOut(paths) {
        if (draggingOut || !isReady(paths)) return
        draggingOut = true
        dragHeld = false
        dragHint = false
        const dropped = PhoneFiles.startDrag(paths)
        draggingOut = false
        if (dropped) dragPaths = []
    }
    // Queued, so the system drag starts outside the pointer's delivery: by
    // then the button may be up, and a drag started without it would drop
    // wherever the pointer is.
    function dragOutIfHeld(paths) {
        if (dragHeld) dragOut(paths)
        else if (isReady(paths)) dragHint = true
    }
    // Let go before they came: they wait for the next drag.
    function releaseDrag() { dragHeld = false }
    onReadyToDragChanged: {
        if (!isReady(dragPaths)) return
        if (dragHeld) Qt.callLater(dragOutIfHeld, dragPaths)
        else dragHint = true
    }

    // ---- Selection: path -> true, and the paths in the order picked ----
    property var selectedMap: ({})
    property var selectedPaths: []
    // Where a Shift range starts: the row's path, so a sort or a refresh
    // doesn't move it onto another file.
    property string anchorPath: ""
    readonly property int selectedCount: selectedPaths.length
    readonly property var selectedRows: {
        const out = []
        for (let i = 0; i < rows.length; i++)
            if (selectedMap[rows[i].path] === true) out.push(rows[i])
        return out
    }
    readonly property var singleRow: selectedRows.length === 1 ? selectedRows[0] : null
    // Whether everything picked goes to the phone's trash (photos, videos, music).
    readonly property bool allMedia: {
        if (selectedRows.length === 0) return false
        for (let i = 0; i < selectedRows.length; i++)
            if (!selectedRows[i].media) return false
        return true
    }

    function setSelection(paths) {
        const map = {}
        for (let i = 0; i < paths.length; i++) map[paths[i]] = true
        selectedMap = map
        selectedPaths = paths
    }
    function clearSelection() {
        setSelection([])
        anchorPath = ""
    }
    function isSelected(path) { return selectedMap[path] === true }
    function selectOnly(index) {
        if (index < 0 || index >= rows.length) return
        setSelection([rows[index].path])
        anchorPath = rows[index].path
    }
    function toggleAt(index) {
        if (index < 0 || index >= rows.length) return
        const path = rows[index].path
        if (isSelected(path)) {
            // Taken out: Shift runs on from the last one still picked.
            const kept = selectedPaths.filter(p => p !== path)
            setSelection(kept)
            anchorPath = kept.length > 0 ? kept[kept.length - 1] : ""
        } else {
            setSelection(selectedPaths.concat([path]))
            anchorPath = path
        }
    }
    function selectRange(index) {
        if (index < 0 || index >= rows.length) return
        const anchor = anchorPath.length > 0 ? rows.findIndex(r => r.path === anchorPath) : -1
        const from = anchor >= 0 ? anchor : index
        anchorPath = rows[from].path
        const lo = Math.min(from, index), hi = Math.max(from, index)
        const paths = []
        for (let i = lo; i <= hi; i++) paths.push(rows[i].path)
        setSelection(paths)
    }
    function selectAll() {
        setSelection(rows.map(r => r.path))
    }
    // Keeps only what's still listed.
    function pruneSelection() {
        if (selectedPaths.length === 0) return
        const listed = {}
        for (let i = 0; i < rows.length; i++) listed[rows[i].path] = true
        const kept = selectedPaths.filter(p => listed[p] === true)
        if (kept.length !== selectedPaths.length) setSelection(kept)
    }

    // ---- Delete asks once more, as Photos does ----
    property int confirmDeleteTimeoutMs: 5000
    property bool confirmDelete: false
    // The answer has to be a press of its own: a key held down, and the second
    // half of a double click, don't count.
    property int confirmDeleteArmMs: 500
    property double deleteAskedAt: 0
    onSelectedPathsChanged: confirmDelete = false
    readonly property string deletePrompt: allMedia
        ? (selectedCount > 1 ? qsTr("Press again to move them to the phone's trash")
                             : qsTr("Press again to move it to the phone's trash"))
        : (selectedCount > 1 ? qsTr("Press again to delete them for good. Photos, videos and music go to the phone's trash.")
                             : qsTr("Press again to delete it for good"))
    onConfirmDeleteChanged: {
        if (confirmDelete) {
            deleteTimer.restart()
            if (typeof toolbar.deleteButton.Accessible.announce === "function")
                toolbar.deleteButton.Accessible.announce(deletePrompt)
        } else {
            deleteTimer.stop()
        }
    }
    Timer {
        id: deleteTimer
        interval: pane.confirmDeleteTimeoutMs
        onTriggered: pane.confirmDelete = false
    }

    // ---- Actions ----
    function openRow(row) {
        if (!row || !canRead) return
        if (row.isDir) PhoneFiles.openFolder(row.path)
        else PhoneFiles.openFile(row.path)
    }
    function openFolder(path) {
        if (PhoneFiles.status === "loading" && path === PhoneFiles.folder) return
        PhoneFiles.openFolder(path)
    }
    function goUp() {
        if (crumbs.length > 1) openFolder(parentPath)
    }
    function saveSelected(folderUrl) {
        if (!canRead || selectedCount === 0) return
        confirmDelete = false
        PhoneFiles.saveItems(selectedPaths, folderUrl)
    }
    // `repeat`: the key that asks is held down.
    function deleteSelected(repeat) {
        if (repeat === true || !canChange || selectedCount === 0) return
        if (!confirmDelete) {
            deleteAskedAt = Date.now()
            confirmDelete = true
            return
        }
        if (Math.abs(Date.now() - deleteAskedAt) < confirmDeleteArmMs) return
        PhoneFiles.deleteItems(selectedPaths, !allMedia)
        clearSelection()
    }
    function startRename() {
        if (canChange && singleRow) nameSheet.ask("rename", singleRow)
    }
    function startNewFolder() {
        if (canChange) nameSheet.ask("folder", null)
    }
    // A key on a row picked nothing yet: it acts on the row the cursor is on.
    function selectCurrentIfNone() {
        if (selectedCount === 0 && listArea.fileList.currentIndex >= 0) selectOnly(listArea.fileList.currentIndex)
    }

    function load() {
        if (active && available && deviceId.length > 0)
            PhoneFiles.open(deviceId)
    }
    onActiveChanged: {
        if (active) {
            load()
        } else {
            PhoneFiles.hide()
            confirmDelete = false
            if (editingPath) leavePath()
        }
    }
    onDeviceIdChanged: {
        clearSelection()
        cancelMove()
        if (editingPath) leavePath()
        // What was being named, or picked to send, was for the device before.
        nameSheet.close()
        filesPickedFor = ""
        load()
    }
    onAvailableChanged: load()
    Component.onCompleted: {
        syncRows()
        load()
    }

    Connections {
        target: PhoneFiles
        function onRowsChanged() { pane.syncRows() }
        function onFolderChanged() {
            pane.clearSelection()
            pane.dragHint = false
            pane.dragPaths = []
            toolbar.searchField.text = ""
            pane.searchOpen = false
            pane.editingPath = false
            pane.pathProblem = ""
            pane.typedPath = ""
        }
        // The phone hasn't got the folder typed: the field comes back with it.
        function onPathProblemChanged() {
            if (PhoneFiles.pathProblem.length > 0 && pane.typedPath.length > 0 && !pane.editingPath) {
                pane.editingPath = true
                toolbar.pathField.text = pane.typedPath
                toolbar.pathField.forceActiveFocus()
            }
        }
    }

    Shortcut {
        sequence: "Ctrl+L"
        enabled: pane.active && pane.ready && pane.visible
        onActivated: pane.editPath()
    }
    Shortcut {
        sequences: [StandardKey.Find]
        enabled: pane.active && pane.ready && pane.visible
        onActivated: toolbar.searchBox.open()
    }

    FolderDialog {
        id: saveToFolderPicker
        title: qsTr("Save to folder")
        onAccepted: pane.saveSelected(selectedFolder.toString())
    }
    FileDialog {
        id: addFilesPicker
        title: qsTr("Send files to the phone")
        fileMode: FileDialog.OpenFiles
        onAccepted: pane.sendPicked(selectedFiles)
    }
    // The device the picker was opened for: "" once another one shows.
    property string filesPickedFor: ""
    function chooseFiles() {
        filesPickedFor = deviceId
        addFilesPicker.open()
    }
    function sendPicked(files) {
        if (filesPickedFor.length > 0) PhoneFiles.upload(urlStrings(files))
    }

    component PlaceRow: Item {
        id: placeRow
        property string name
        property string path
        property bool selected: false
        signal clicked

        height: 44
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: placeRow.name.length > 0 ? placeRow.name : qsTr("Phone storage")
        Accessible.onPressAction: placeRow.clicked()
        Keys.onReturnPressed: placeRow.clicked()
        Keys.onEnterPressed: placeRow.clicked()
        Keys.onSpacePressed: placeRow.clicked()

        Rectangle {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            anchors.topMargin: 2
            anchors.bottomMargin: 2
            radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
            // The picked one's fill is the list's Marker.
            color: placeHover.hovered && !placeRow.selected
                  ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
                  : "transparent"
            border.width: Theme.focusVisible(placeRow) ? 2 : 0
            border.color: Theme.primary
            Behavior on color { ColorAnimation { duration: Theme.reduceMotion ? 0 : Theme.fadeFast } }

            Icon {
                id: placeGlyph
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                size: 18
                name: pane.placeIcon(placeRow.name)
                color: placeRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
            }
            Txt {
                anchors.left: placeGlyph.right
                anchors.leftMargin: 12
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                role: "body"
                elide: Text.ElideRight
                color: placeRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                text: placeRow.name.length > 0 ? placeRow.name : qsTr("Phone storage")
            }
        }
        HoverHandler { id: placeHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: placeRow.clicked() }
    }

    // ---- Left: places ----
    Item {
        id: placesPane
        anchors.left: parent.left
        width: pane.width < 760 ? 200 : 248
        height: parent.height

        Item {
            id: placesHeader
            width: parent.width
            height: 56
            Segmented {
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                visible: pane.sections.length > 1
                options: pane.sections
                value: "files"
                onPicked: (value) => pane.sectionPicked(value)
            }
            IconButton {
                objectName: "filesRefresh"
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.refresh
                label: qsTr("Refresh")
                enabled: pane.ready && PhoneFiles.connected && !PhoneFiles.refreshing
                onClicked: PhoneFiles.refresh()
            }
        }

        Txt {
            id: placesLabel
            anchors.top: placesHeader.bottom
            anchors.left: parent.left
            anchors.leftMargin: 20
            height: 26
            visible: pane.available && pane.places.length > 0
            role: "label"
            muted: true
            text: qsTr("Places")
        }

        ScrollRail { flick: placesFlick }
        Flickable {
            id: placesFlick
            anchors.top: placesLabel.bottom
            anchors.bottom: parent.bottom
            width: parent.width
            contentHeight: placesColumn.height + 16
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            visible: pane.available
            Marker {
                objectName: "placeMarker"
                readonly property Item picked: placeRows.count > 0
                    ? placeRows.itemAt(pane.places.findIndex(p => p.path === pane.currentPlace)) : null
                at: picked ? { key: picked.path, x: 10, y: picked.y + 2,
                               width: placesColumn.width - 20, height: picked.height - 4 } : null
                radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
                color: Theme.pageFill(Theme.secondaryContainer)
                border.width: Theme.graphite ? 1 : 0
                border.color: Theme.surfaceContent
            }
            Column {
                id: placesColumn
                width: parent.width
                spacing: 2
                Repeater {
                    id: placeRows
                    model: pane.places
                    delegate: PlaceRow {
                        required property var modelData
                        width: placesColumn.width
                        name: modelData.name
                        path: modelData.path
                        selected: pane.currentPlace === modelData.path
                        onClicked: pane.openFolder(modelData.path)
                    }
                }
            }
        }

        Divider { anchors.right: parent.right; width: 1; height: parent.height }
    }

    // ---- Right: the folder ----
    Item {
        id: folderPane
        anchors.left: placesPane.right
        anchors.right: parent.right
        height: parent.height
        readonly property bool compact: width < 620

        // Toolbar: where you are and what you can do, or what's picked.
        PhoneFilesToolbar {
            id: toolbar
            pane: pane
            folderPane: folderPane
            fileList: listArea.fileList
            menu: menu
        }

        // The phone went away: what's shown is the folder as it was.
        Rectangle {
            id: offlineBar
            anchors.top: toolbar.bottom
            width: parent.width
            height: visible ? 36 : 0
            visible: pane.ready && !PhoneFiles.connected
            color: Theme.pageFill(Theme.surfaceContainerHigh)
            Txt {
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: parent.right
                anchors.rightMargin: 20
                anchors.verticalCenter: parent.verticalCenter
                elide: Text.ElideRight
                role: "bodySmall"
                text: Iphone.asleep(pane.deviceId)
                    ? qsTr("%1 is asleep. This is the folder as it was.").arg(pane.deviceName)
                    : qsTr("%1 isn't connected. This is the folder as it was.").arg(pane.deviceName)
                Accessible.role: Accessible.AlertMessage
            }
        }

        // The path typed isn't a folder the phone has.
        Rectangle {
            id: pathProblemBar
            objectName: "filesPathProblem"
            anchors.top: offlineBar.bottom
            width: parent.width
            height: visible ? 36 : 0
            visible: pane.pathMessage.length > 0
            color: Theme.surfaceContainerHigh
            Txt {
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: parent.right
                anchors.rightMargin: 20
                anchors.verticalCenter: parent.verticalCenter
                elide: Text.ElideRight
                role: "bodySmall"
                text: pane.pathMessage
                Accessible.role: Accessible.AlertMessage
            }
        }

        // Files that came over after the button was let go: drag them again.
        Rectangle {
            id: dragHintBar
            objectName: "filesDragReady"
            anchors.top: pathProblemBar.bottom
            width: parent.width
            height: visible ? 36 : 0
            visible: pane.dragHint && pane.isReady(pane.dragPaths)
            color: Theme.surfaceContainerHigh
            Txt {
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: dragHintClose.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                elide: Text.ElideRight
                role: "bodySmall"
                text: pane.dragPaths.length === 1
                    ? qsTr("Ready. Drag it to the desktop or a folder.")
                    : qsTr("Ready. Drag them to the desktop or a folder.")
                Accessible.role: Accessible.AlertMessage
            }
            IconButton {
                id: dragHintClose
                anchors.right: parent.right
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                compact: true
                iconPath: Icons.close
                label: qsTr("Close")
                onClicked: pane.dragHint = false
            }
        }

        // Moving: open the folder they go to, then Move here.
        Rectangle {
            id: movingBar
            objectName: "filesMoving"
            anchors.top: dragHintBar.bottom
            width: parent.width
            height: visible ? 48 : 0
            visible: pane.moving && pane.available
            color: Theme.surfaceContainerHigh
            Txt {
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: movingActions.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                elide: Text.ElideRight
                role: "bodySmall"
                text: pane.movingPaths.length === 1
                    ? qsTr("Moving %1. Open the folder it goes to, then Move here.")
                        .arg(pane.movingPaths[0].split("/").pop())
                    : qsTr("Moving %n items. Open the folder they go to, then Move here.", "", pane.movingPaths.length)
                Accessible.role: Accessible.AlertMessage
            }
            Row {
                id: movingActions
                anchors.right: parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Button {
                    variant: "text"
                    size: "sm"
                    text: qsTr("Cancel")
                    onClicked: pane.cancelMove()
                }
                Button {
                    objectName: "filesMoveHere"
                    variant: "fill"
                    size: "sm"
                    iconPath: Icons.folder
                    text: qsTr("Move here")
                    enabled: pane.canMoveHere
                    onClicked: pane.moveHere()
                }
            }
        }

        // What the phone has no trash for waits for a yes.
        Rectangle {
            id: untrashableBar
            anchors.top: movingBar.bottom
            width: parent.width
            height: visible ? 48 : 0
            visible: PhoneFiles.untrashable > 0
            color: Theme.surfaceContainerHigh
            Txt {
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: untrashableActions.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                elide: Text.ElideRight
                role: "bodySmall"
                text: PhoneFiles.untrashable === 1
                    ? qsTr("The phone has no trash for 1 file. Delete it for good?")
                    : qsTr("The phone has no trash for %n files. Delete them for good?", "", PhoneFiles.untrashable)
                Accessible.role: Accessible.AlertMessage
            }
            Row {
                id: untrashableActions
                anchors.right: parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Button {
                    variant: "text"
                    size: "sm"
                    text: qsTr("Keep")
                    onClicked: PhoneFiles.keepUntrashable()
                }
                Button {
                    variant: "danger"
                    size: "sm"
                    iconPath: Icons.trash
                    text: qsTr("Delete for good")
                    enabled: pane.canChange
                    onClicked: PhoneFiles.deleteUntrashable()
                }
            }
        }

        // Column heads: a click sorts by that column, again turns it round.
        PhoneFilesHeads {
            id: heads
            pane: pane
            anchors.top: untrashableBar.bottom
        }

        PhoneFilesListArea {
            id: listArea
            pane: pane
            heads: heads
            menu: menu
            rowModel: rowModel
            anchors.top: heads.bottom
            anchors.bottom: jobBar.top
        }

        // The job running, with its progress and Stop.
        PhoneFilesJobBar {
            id: jobBar
            pane: pane
        }
    }

    // ---- Menus ----
    function sortEntries() {
        const mark = (key) => PhoneFiles.sort === key ? Icons.check : ""
        return [
            { key: "sort:name", label: qsTr("Name"), icon: mark("name") },
            { key: "sort:date", label: qsTr("Date modified"), icon: mark("date") },
            { key: "sort:size", label: qsTr("Size"), icon: mark("size") },
            { key: "sort:kind", label: qsTr("Kind"), icon: mark("kind") }
        ]
    }
    function moreEntries() {
        const out = []
        if (PhoneFiles.canWrite)
            out.push({ key: "newFolder", label: qsTr("New folder"), icon: Icons.plus })
        out.push({ key: "goToPath", label: qsTr("Go to path"), icon: Icons.edit, hint: Format.keys("Ctrl+L") })
        out.push({ key: "copyPath", label: qsTr("Copy path"), icon: Icons.copy })
        out.push({ separator: true })
        out.push({ key: "hidden", label: qsTr("Show hidden files"), icon: PhoneFiles.showHidden ? Icons.check : Icons.eyeOff })
        out.push({ key: "selectAll", label: qsTr("Select all"), icon: Icons.checkSquare })
        return out
    }
    // The folders "…" in the path bar holds, nearest last.
    function foldedEntries() {
        const out = []
        for (let i = 0; i < toolbar.crumbArea.firstShown && i < crumbs.length; i++) {
            const c = crumbs[i]
            out.push({ key: "crumb:" + c.path, label: c.name.length > 0 ? c.name : deviceName,
                       icon: i === 0 ? Icons.phone : Icons.folder })
        }
        return out
    }
    function rowEntries() {
        const out = []
        if (singleRow)
            out.push({ key: "open", label: singleRow.isDir ? qsTr("Open folder") : qsTr("Open"), icon: Icons.openExternal })
        out.push({ key: "save", label: qsTr("Save to PC"), icon: Icons.download })
        out.push({ key: "saveTo", label: qsTr("Save to folder…"), icon: Icons.folder })
        if (singleRow)
            out.push({ key: "copyItemPath", label: qsTr("Copy path"), icon: Icons.copy })
        if (PhoneFiles.canWrite) {
            out.push({ key: "move", label: qsTr("Move to…"), icon: Icons.folder })
            if (singleRow)
                out.push({ key: "rename", label: qsTr("Rename"), icon: Icons.edit })
            out.push({ key: "delete", label: allMedia ? qsTr("Move to the phone's trash") : qsTr("Delete for good"),
                       icon: Icons.trash, danger: true })
        }
        return out
    }

    ContextMenu {
        id: menu
        onChosen: (key) => {
            if (key.indexOf("sort:") === 0) {
                PhoneFiles.sortBy(key.slice(5))
            } else if (key.indexOf("crumb:") === 0) {
                pane.openFolder(key.slice(6))
            } else if (key === "goToPath") {
                pane.editPath()
            } else if (key === "copyPath") {
                pane.copyPath()
            } else if (key === "copyItemPath") {
                if (pane.singleRow) AppController.copyText(pane.shownPath(pane.singleRow.path))
            } else if (key === "move") {
                pane.startMove()
            } else if (key === "newFolder") {
                pane.startNewFolder()
            } else if (key === "hidden") {
                PhoneFiles.revealHidden(!PhoneFiles.showHidden)
            } else if (key === "selectAll") {
                pane.selectAll()
            } else if (key === "open") {
                pane.openRow(pane.singleRow)
            } else if (key === "save") {
                pane.saveSelected("")
            } else if (key === "saveTo") {
                saveToFolderPicker.open()
            } else if (key === "rename") {
                pane.startRename()
            } else if (key === "delete") {
                // The menu was the ask: it says which way they go.
                if (pane.canChange && pane.selectedCount > 0) {
                    PhoneFiles.deleteItems(pane.selectedPaths, !pane.allMedia)
                    pane.clearSelection()
                }
            }
        }
    }

    // Rename, or name a new folder.
    PhoneFilesNameSheet {
        id: nameSheet
        fileList: listArea.fileList
    }
}
