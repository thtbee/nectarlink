// SPDX-License-Identifier: GPL-3.0-or-later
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
// service, behind the same switches as File Explorer.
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
    ListModel { id: rowModel }
    function syncRows() {
        const next = parse(PhoneFiles.rows)
        const sameFolder = listedFolder === PhoneFiles.folder
        const y = listArea.fileList.contentY
        const cursorPath = listArea.fileList.currentIndex >= 0 && listArea.fileList.currentIndex < rows.length
            ? rows[listArea.fileList.currentIndex].path : ""
        rows = next
        rowModel.clear()
        if (next.length > 0)
            rowModel.append(next)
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
        if (bytes < 1024) return qsTr("%1 B").arg(Math.round(bytes))
        if (bytes < 1024 * 1024) return qsTr("%1 KB").arg(Math.max(1, Math.round(bytes / 1024)))
        if (bytes < 1024 * 1024 * 1024) return qsTr("%1 MB").arg((bytes / (1024 * 1024)).toFixed(1))
        return qsTr("%1 GB").arg((bytes / (1024 * 1024 * 1024)).toFixed(1))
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
    property int anchorIndex: -1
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
        anchorIndex = -1
    }
    function isSelected(path) { return selectedMap[path] === true }
    function selectOnly(index) {
        if (index < 0 || index >= rows.length) return
        setSelection([rows[index].path])
        anchorIndex = index
    }
    function toggleAt(index) {
        if (index < 0 || index >= rows.length) return
        const path = rows[index].path
        if (isSelected(path)) {
            // Taken out: Shift runs on from the last one still picked.
            const kept = selectedPaths.filter(p => p !== path)
            setSelection(kept)
            const last = kept.length > 0 ? kept[kept.length - 1] : ""
            anchorIndex = last.length > 0 ? rows.findIndex(r => r.path === last) : -1
        } else {
            setSelection(selectedPaths.concat([path]))
            anchorIndex = index
        }
    }
    function selectRange(index) {
        if (index < 0 || index >= rows.length) return
        const from = anchorIndex >= 0 ? anchorIndex : index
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
    function deleteSelected() {
        if (!canChange || selectedCount === 0) return
        if (!confirmDelete) {
            confirmDelete = true
            return
        }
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
        onAccepted: PhoneFiles.upload(pane.urlStrings(selectedFiles))
    }

    // Names the reason the list has nothing to show, with a way on.
    component Notice: Column {
        id: notice
        property string icon: Icons.folder
        property string title
        property string hint
        property var feature: ({})
        property string action
        signal acted
        spacing: 10
        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            size: 36
            name: notice.icon
            color: Theme.surfaceContentVariant
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            role: "title"
            size: 16
            text: notice.title
        }
        Txt {
            width: parent.width
            visible: text.length > 0
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            role: "bodySmall"
            muted: true
            text: notice.hint
        }
        LockChip {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: label.length > 0
            feature: notice.feature
        }
        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: notice.action.length > 0
            variant: "tonal"
            size: "sm"
            text: notice.action
            onClicked: notice.acted()
        }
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
            color: placeRow.selected
                ? Theme.secondaryContainer
                : placeHover.hovered
                  ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
                  : "transparent"
            border.width: Theme.focusVisible(placeRow) ? 2 : (Theme.graphite && placeRow.selected ? 1 : 0)
            border.color: Theme.focusVisible(placeRow) ? Theme.primary : Theme.surfaceContent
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

    // A column head: a click sorts by it, again turns the order round.
    component Head: Item {
        id: head
        property string key
        property string label
        property int align: Text.AlignLeft
        readonly property bool sorted: PhoneFiles.sort === key
        height: parent.height
        activeFocusOnTab: true
        Accessible.role: Accessible.ColumnHeader
        Accessible.name: sorted
            ? (PhoneFiles.descending ? qsTr("%1, sorted down").arg(label) : qsTr("%1, sorted up").arg(label))
            : label
        Accessible.onPressAction: PhoneFiles.sortBy(key)
        Keys.onReturnPressed: PhoneFiles.sortBy(key)
        Keys.onSpacePressed: PhoneFiles.sortBy(key)
        Row {
            anchors.verticalCenter: parent.verticalCenter
            anchors.left: head.align === Text.AlignLeft ? parent.left : undefined
            anchors.right: head.align === Text.AlignRight ? parent.right : undefined
            spacing: 4
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                role: "caption"
                muted: !head.sorted
                text: head.label
            }
            Icon {
                anchors.verticalCenter: parent.verticalCenter
                visible: head.sorted
                size: 12
                name: PhoneFiles.descending ? Icons.chevronDown : Icons.chevronUp
                color: Theme.surfaceContentVariant
            }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -2
            radius: Theme.radiusXs
            color: "transparent"
            border.width: Theme.focusVisible(head) ? 2 : 0
            border.color: Theme.primary
        }
        HoverHandler { cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: PhoneFiles.sortBy(head.key) }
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
            Column {
                id: placesColumn
                width: parent.width
                spacing: 2
                Repeater {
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
            addFilesPicker: addFilesPicker
            property alias crumbArea: crumbArea
            property alias pathField: pathField
            property alias searchBox: searchBox
            property alias searchField: searchField
            property alias deleteButton: deleteButton
            width: parent.width
            height: 56
            readonly property bool picking: pane.selectedCount > 0

            // Where you are: the folder shown always in view, the folders
            // before it folded into "…" when there's no room. A click on the
            // empty part (or Ctrl+L) turns it into a field for a path.
            Item {
                id: crumbBar
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.right: tools.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                height: 34
                visible: !toolbar.picking && pane.available

                IconButton {
                    id: upButton
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.back
                    label: qsTr("Up one folder")
                    enabled: pane.crumbs.length > 1
                    onClicked: pane.goUp()
                }

                Item {
                    id: crumbArea
                    objectName: "filesPathBar"
                    anchors.left: upButton.right
                    anchors.leftMargin: 2
                    anchors.right: parent.right
                    height: parent.height
                    visible: !pane.editingPath
                    clip: true
                    // The first crumb shown; those before it are in "…".
                    property int firstShown: 0
                    readonly property bool folded: firstShown > 0
                    // Folded crumbs keep their size (they're only narrowed to
                    // nothing), so this measures the same however many are folded.
                    function fit() {
                        const n = crumbRepeater.count
                        let all = 0
                        for (let i = 0; i < n; i++) {
                            const item = crumbRepeater.itemAt(i)
                            all += item ? item.implicitWidth : 0
                        }
                        if (n <= 1 || all <= width) {
                            firstShown = 0
                            return
                        }
                        const room = width - foldChip.implicitWidth
                        const lastItem = crumbRepeater.itemAt(n - 1)
                        let first = n - 1
                        let used = lastItem ? lastItem.implicitWidth : 0
                        for (let i = n - 2; i >= 1; i--) {
                            const item = crumbRepeater.itemAt(i)
                            if (!item || used + item.implicitWidth > room) break
                            used += item.implicitWidth
                            first = i
                        }
                        firstShown = first
                    }
                    onWidthChanged: Qt.callLater(fit)
                    Connections {
                        target: pane
                        function onCrumbsChanged() { Qt.callLater(crumbArea.fit) }
                    }
                    // The rest of the bar takes a path.
                    MouseArea {
                        anchors.fill: parent
                        enabled: pane.ready
                        cursorShape: Qt.IBeamCursor
                        onClicked: pane.editPath()
                    }
                    Row {
                        id: crumbRow
                        height: parent.height
                        spacing: 0
                        Accessible.role: Accessible.List
                        Accessible.name: qsTr("Folder path")
                        Chip {
                            id: foldChip
                            objectName: "filesPathFold"
                            anchors.verticalCenter: parent.verticalCenter
                            // Narrowed to nothing when unused, so it's measured the same.
                            width: crumbArea.folded ? implicitWidth : 0
                            clip: true
                            enabled: crumbArea.folded
                            Accessible.ignored: !crumbArea.folded
                            text: "…"
                            description: qsTr("Folders before this one")
                            interactive: true
                            onClicked: menu.openAt(foldChip, 0, foldChip.height + 4, pane.foldedEntries(), false)
                        }
                        Repeater {
                            id: crumbRepeater
                            model: pane.crumbs
                            onItemAdded: Qt.callLater(crumbArea.fit)
                            delegate: Row {
                                id: crumb
                                required property var modelData
                                required property int index
                                readonly property bool last: index === pane.crumbs.length - 1
                                // In "…": narrowed to nothing, not hidden, so it keeps its size.
                                readonly property bool folded: index < crumbArea.firstShown
                                width: folded ? 0 : implicitWidth
                                clip: folded
                                height: crumbRow.height
                                leftPadding: index > 0 ? 2 : 0
                                spacing: 2
                                Accessible.ignored: folded
                                Icon {
                                    visible: crumb.index > 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    size: 14
                                    name: Icons.chevronRight
                                    color: Theme.surfaceContentVariant
                                }
                                Chip {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: crumb.modelData.name.length > 0 ? crumb.modelData.name : pane.deviceName
                                    iconPath: crumb.index === 0 ? Icons.phone : ""
                                    selected: crumb.last
                                    interactive: !crumb.last
                                    enabled: !crumb.folded
                                    onClicked: pane.openFolder(crumb.modelData.path)
                                }
                            }
                        }
                    }
                }

                // A path to type or paste: Enter opens it, Escape goes back.
                FocusScope {
                    id: pathEditor
                    anchors.left: upButton.right
                    anchors.leftMargin: 4
                    anchors.right: parent.right
                    height: parent.height
                    visible: pane.editingPath
                    onActiveFocusChanged: if (!activeFocus && pane.editingPath) pane.leavePath()
                    Rectangle {
                        anchors.fill: parent
                        radius: Theme.graphite ? Theme.radiusSm : height / 2
                        color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHighest)
                        border.width: 2
                        border.color: pane.pathMessage.length > 0 ? Theme.error : Theme.primary
                    }
                    TextInput {
                        id: pathField
                        objectName: "filesPathField"
                        anchors.left: parent.left
                        anchors.leftMargin: 14
                        anchors.right: copyPathButton.left
                        anchors.rightMargin: 4
                        anchors.verticalCenter: parent.verticalCenter
                        focus: true
                        font.family: Theme.fontUi
                        font.pixelSize: Theme.textPx(13)
                        renderType: Theme.textRenderType
                        color: Theme.surfaceContent
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.primaryContainerContent
                        clip: true
                        selectByMouse: true
                        maximumLength: 2048
                        Accessible.role: Accessible.EditableText
                        Accessible.name: qsTr("Path on the phone")
                        Accessible.description: pane.pathMessage
                        onTextEdited: {
                            pane.pathProblem = ""
                            PhoneFiles.clearPathProblem()
                        }
                        Keys.onReturnPressed: pane.goToTypedPath()
                        Keys.onEnterPressed: pane.goToTypedPath()
                        Keys.onEscapePressed: {
                            pane.leavePath()
                            fileList.forceActiveFocus()
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width
                            elide: Text.ElideRight
                            visible: Theme.hintShown(pathField)
                            role: "bodySmall"
                            muted: true
                            text: qsTr("A path on the phone, like /DCIM/Camera")
                        }
                    }
                    IconButton {
                        id: copyPathButton
                        objectName: "filesCopyPath"
                        anchors.right: parent.right
                        anchors.rightMargin: 2
                        anchors.verticalCenter: parent.verticalCenter
                        compact: true
                        width: 30; height: 30
                        iconSize: Theme.iconXs
                        iconPath: Icons.copy
                        label: qsTr("Copy path")
                        onClicked: pane.copyPath()
                    }
                }
            }

            Row {
                id: tools
                anchors.right: parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                visible: !toolbar.picking && pane.available

                Rectangle {
                    id: searchBox
                    objectName: "filesSearchBox"
                    readonly property bool expanded: pane.searchOpen || searchField.activeFocus || searchField.text.length > 0
                    anchors.verticalCenter: parent.verticalCenter
                    width: expanded ? (folderPane.compact ? 140 : 180) : height
                    Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
                    height: 34
                    clip: true
                    radius: Theme.graphite ? Theme.radiusSm : height / 2
                    color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHighest)
                    readonly property bool ringed: searchField.activeFocus || Theme.focusVisible(searchBox)
                    border.width: ringed ? 2 : (Theme.graphite || Theme.glass ? 1 : 0)
                    border.color: ringed ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
                    function open() {
                        pane.searchOpen = true
                        searchField.forceActiveFocus()
                    }
                    // Folded, Tab reaches it and Enter or Space opens it.
                    activeFocusOnTab: !expanded && pane.ready
                    Keys.onPressed: (event) => {
                        if (!expanded && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                            open()
                            event.accepted = true
                        }
                    }
                    opacity: pane.ready ? 1 : 0.5
                    Icon {
                        id: searchIcon
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        size: 15
                        name: Icons.search
                        color: Theme.surfaceContentVariant
                    }
                    // Folded, it's a button that opens the field.
                    MouseArea {
                        anchors.fill: parent
                        visible: !searchBox.expanded
                        enabled: pane.ready
                        cursorShape: Theme.controlCursor
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Search this folder")
                        onClicked: searchBox.open()
                    }
                    TextInput {
                        id: searchField
                        objectName: "filesSearch"
                        visible: searchBox.expanded
                        onActiveFocusChanged: if (!activeFocus && text.length === 0) pane.searchOpen = false
                        anchors.left: searchIcon.right
                        anchors.leftMargin: 6
                        anchors.right: clearSearch.visible ? clearSearch.left : parent.right
                        anchors.rightMargin: clearSearch.visible ? 0 : 10
                        anchors.verticalCenter: parent.verticalCenter
                        enabled: pane.ready
                        font.family: Theme.fontUi
                        font.variableAxes: Theme.fieldAxes
                        font.pixelSize: Theme.textPx(13)
                        renderType: Theme.textRenderType
                        color: Theme.surfaceContent
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.primaryContainerContent
                        clip: true
                        Accessible.role: Accessible.EditableText
                        Accessible.name: qsTr("Search this folder")
                        onTextChanged: PhoneFiles.search(text)
                        Keys.onEscapePressed: (event) => {
                            event.accepted = text.length > 0
                            text = ""
                        }
                        Keys.onDownPressed: fileList.forceActiveFocus()
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width
                            elide: Text.ElideRight
                            visible: Theme.hintShown(searchField)
                            role: "bodySmall"
                            muted: true
                            text: qsTr("Search this folder")
                        }
                    }
                    IconButton {
                        id: clearSearch
                        anchors.right: parent.right
                        anchors.rightMargin: 2
                        anchors.verticalCenter: parent.verticalCenter
                        width: 30; height: 30
                        visible: searchField.text.length > 0
                        iconPath: Icons.close
                        label: qsTr("Clear search")
                        onClicked: searchField.text = ""
                    }
                }
                IconButton {
                    id: sortButton
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.listBullets
                    label: qsTr("Sort")
                    enabled: pane.ready
                    onClicked: menu.openAt(sortButton, 0, sortButton.height + 4, pane.sortEntries())
                }
                IconButton {
                    id: moreButton
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.more
                    label: qsTr("More")
                    enabled: pane.ready
                    onClicked: menu.openAt(moreButton, 0, moreButton.height + 4, pane.moreEntries())
                }
                Button {
                    objectName: "filesAdd"
                    anchors.verticalCenter: parent.verticalCenter
                    visible: PhoneFiles.canWrite
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.plus
                    text: qsTr("Add files")
                    enabled: pane.canChange
                    onClicked: addFilesPicker.open()
                }
            }

            // What's picked, and what can be done with it.
            Row {
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8
                visible: toolbar.picking
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.close
                    label: qsTr("Cancel selection")
                    onClicked: pane.clearSelection()
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "title"
                    size: 15
                    text: qsTr("%1 selected").arg(pane.selectedCount)
                }
                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !folderPane.compact && pane.selectedCount < pane.rows.length
                    variant: "text"
                    size: "sm"
                    text: qsTr("Select all")
                    onClicked: pane.selectAll()
                }
            }
            // What can be done with what's picked: one height for all, as in
            // Photos, and the rest (Save to folder, Copy path) under More.
            Row {
                anchors.right: parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                visible: toolbar.picking

                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: pane.singleRow !== null && !pane.singleRow.isDir
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.openExternal
                    text: qsTr("Open")
                    enabled: pane.canRead
                    onClicked: pane.openRow(pane.singleRow)
                }
                ToolbarIconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: pane.singleRow !== null && PhoneFiles.canWrite
                    iconPath: Icons.edit
                    label: qsTr("Rename")
                    enabled: pane.canChange
                    onClicked: pane.startRename()
                }
                Button {
                    objectName: "filesMove"
                    anchors.verticalCenter: parent.verticalCenter
                    visible: PhoneFiles.canWrite && !folderPane.compact
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.folder
                    text: qsTr("Move to…")
                    Accessible.description: qsTr("Move to another folder on the phone")
                    enabled: pane.canChange
                    onClicked: pane.startMove()
                }
                Button {
                    id: deleteButton
                    objectName: "filesDelete"
                    anchors.verticalCenter: parent.verticalCenter
                    visible: PhoneFiles.canWrite
                    variant: pane.confirmDelete ? "fill" : "tonal"
                    size: "sm"
                    iconPath: Icons.trash
                    text: pane.confirmDelete
                        ? (pane.allMedia ? qsTr("Move to the phone's trash?") : qsTr("Delete for good?"))
                        : qsTr("Delete")
                    Accessible.name: pane.confirmDelete ? text : qsTr("Delete")
                    Accessible.description: pane.confirmDelete ? pane.deletePrompt : ""
                    enabled: pane.canChange
                    onClicked: pane.deleteSelected()
                }
                Button {
                    objectName: "filesSave"
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "fill"
                    size: "sm"
                    iconPath: Icons.download
                    text: qsTr("Save to PC")
                    enabled: pane.canRead
                    onClicked: pane.saveSelected("")
                }
                ToolbarIconButton {
                    id: pickedMore
                    objectName: "filesPickedMore"
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.more
                    label: qsTr("More")
                    onClicked: {
                        pane.confirmDelete = false
                        menu.openAt(pickedMore, 0, pickedMore.height + 4, pane.rowEntries(), false)
                    }
                }
            }

            Divider { anchors.bottom: parent.bottom; width: parent.width }
        }

        // The phone went away: what's shown is the folder as it was.
        Rectangle {
            id: offlineBar
            anchors.top: toolbar.bottom
            width: parent.width
            height: visible ? 36 : 0
            visible: pane.ready && !PhoneFiles.connected
            color: Theme.surfaceContainerHigh
            Txt {
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: parent.right
                anchors.rightMargin: 20
                anchors.verticalCenter: parent.verticalCenter
                elide: Text.ElideRight
                role: "bodySmall"
                text: qsTr("%1 isn't connected. This is the folder as it was.").arg(pane.deviceName)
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
                    : qsTr("Moving %1 items. Open the folder they go to, then Move here.").arg(pane.movingPaths.length)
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
                    : qsTr("The phone has no trash for %1 files. Delete them for good?").arg(PhoneFiles.untrashable)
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
                    variant: "tonal"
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
            width: parent.width
            height: visible ? 30 : 0
            visible: pane.ready && pane.rows.length > 0
            readonly property bool wide: width >= 520

            Head {
                anchors.left: parent.left
                anchors.leftMargin: 56
                width: parent.width - 56 - (heads.wide ? 260 : 100)
                key: "name"
                label: qsTr("Name")
            }
            Head {
                // The columns mirror in a right-to-left language.
                x: LayoutMirroring.enabled ? 260 - width : parent.width - 260
                width: 150
                visible: heads.wide
                key: "date"
                label: qsTr("Modified")
            }
            Head {
                x: LayoutMirroring.enabled ? 100 - width : parent.width - 100
                width: 80
                key: "size"
                label: qsTr("Size")
                align: Text.AlignRight
            }
        }

        PhoneFilesListArea {
            id: listArea
            pane: pane
            heads: heads
            menu: menu
            rowModel: rowModel
            anchors.top: heads.bottom
            anchors.bottom: jobBar.top
            property alias fileList: fileList
            width: parent.width

            ScrollRail { flick: fileList }
            ListView {
                id: fileList
                objectName: "filesList"
                anchors.fill: parent
                anchors.leftMargin: 8
                anchors.rightMargin: 8
                visible: pane.ready && pane.rows.length > 0
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                reuseItems: true
                cacheBuffer: 440
                model: rowModel
                currentIndex: -1
                keyNavigationEnabled: false
                activeFocusOnTab: true
                // Keyboard use shows the cursor's ring; a click hides it again.
                property bool keyed: false
                Accessible.role: Accessible.List
                Accessible.name: qsTr("Files in %1").arg(pane.folderName)

                function moveTo(index, modifiers) {
                    if (pane.rows.length === 0) return
                    const i = Math.max(0, Math.min(pane.rows.length - 1, index))
                    currentIndex = i
                    positionViewAtIndex(i, ListView.Contain)
                    if (modifiers & Qt.ShiftModifier) pane.selectRange(i)
                    else if (!(modifiers & Qt.ControlModifier)) pane.selectOnly(i)
                }

                Keys.onPressed: (event) => {
                    keyed = true
                    const ctrl = (event.modifiers & Qt.ControlModifier) !== 0
                    const row = currentIndex >= 0 && currentIndex < pane.rows.length ? pane.rows[currentIndex] : null
                    if (event.key === Qt.Key_Down) {
                        moveTo(currentIndex < 0 ? 0 : currentIndex + 1, event.modifiers)
                    } else if (event.key === Qt.Key_Up) {
                        moveTo(currentIndex < 0 ? 0 : currentIndex - 1, event.modifiers)
                    } else if (event.key === Qt.Key_Home) {
                        moveTo(0, event.modifiers)
                    } else if (event.key === Qt.Key_End) {
                        moveTo(pane.rows.length - 1, event.modifiers)
                    } else if (event.key === Qt.Key_PageDown) {
                        moveTo(currentIndex + Math.max(1, Math.floor(height / 44) - 1), event.modifiers)
                    } else if (event.key === Qt.Key_PageUp) {
                        moveTo(currentIndex - Math.max(1, Math.floor(height / 44) - 1), event.modifiers)
                    } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        pane.openRow(row)
                    } else if (event.key === Qt.Key_Space) {
                        pane.toggleAt(currentIndex)
                    } else if (event.key === Qt.Key_A && ctrl) {
                        pane.selectAll()
                    } else if (event.key === Qt.Key_Delete) {
                        pane.selectCurrentIfNone()
                        pane.deleteSelected()
                    } else if (event.key === Qt.Key_F2) {
                        pane.selectCurrentIfNone()
                        pane.startRename()
                    } else if (event.key === Qt.Key_Backspace
                               || ((event.key === Qt.Key_Up || event.key === Qt.Key_Left) && (event.modifiers & Qt.AltModifier))) {
                        pane.goUp()
                    } else if (event.key === Qt.Key_Escape && (pane.confirmDelete || pane.selectedCount > 0)) {
                        if (pane.confirmDelete) pane.confirmDelete = false
                        else pane.clearSelection()
                    } else {
                        // Any other key leaves a Delete that asked.
                        if (event.key !== Qt.Key_Shift && event.key !== Qt.Key_Control
                                && event.key !== Qt.Key_Alt && event.key !== Qt.Key_Meta)
                            pane.confirmDelete = false
                        return
                    }
                    event.accepted = true
                }

                // A click on the space below the rows picks nothing.
                footer: Item {
                    width: fileList.width
                    height: Math.max(24, fileList.height - fileList.count * 44)
                    TapHandler { onTapped: pane.clearSelection() }
                }

                delegate: Item {
                    id: fileRow
                    required property int index
                    required property string name
                    required property string path
                    required property bool isDir
                    required property string kind
                    required property string sizeText
                    required property real modified
                    readonly property bool selected: pane.isSelected(path)
                    readonly property bool cursor: fileList.activeFocus && fileList.keyed && fileList.currentIndex === index
                    readonly property bool wantsThumb: !isDir && (kind === "image" || kind === "video")
                    property string requestedThumbPath: ""
                    property string thumbUrl: ""
                    width: fileList.width
                    height: 44
                    Accessible.role: Accessible.ListItem
                    Accessible.name: isDir
                        ? qsTr("%1, folder, modified %2").arg(name).arg(pane.dateText(modified))
                        : qsTr("%1, %2, %3, modified %4").arg(name).arg(pane.kindLabel(kind))
                            .arg(sizeText).arg(pane.dateText(modified))
                    Accessible.selectable: true
                    Accessible.selected: selected
                    Accessible.onPressAction: pane.openRow(pane.rows[index])

                    function releaseThumb() {
                        if (requestedThumbPath.length > 0) {
                            PhoneFiles.dropThumb(requestedThumbPath)
                            requestedThumbPath = ""
                        }
                    }
                    function syncThumb() {
                        if (!wantsThumb || path.length === 0) {
                            releaseThumb()
                            thumbUrl = ""
                            return
                        }
                        const readyUrl = PhoneFiles.thumbFor(path)
                        if (readyUrl.length > 0) {
                            releaseThumb()
                            thumbUrl = readyUrl
                            return
                        }
                        thumbUrl = ""
                        if (requestedThumbPath !== path) {
                            releaseThumb()
                            requestedThumbPath = path
                            const immediate = PhoneFiles.needThumb(path)
                            if (immediate.length > 0) {
                                requestedThumbPath = ""
                                thumbUrl = immediate
                            }
                        }
                    }

                    Component.onCompleted: syncThumb()
                    onPathChanged: syncThumb()
                    ListView.onPooled: {
                        releaseThumb()
                        thumbUrl = ""
                        if (rowMouse.dragWanted) pane.releaseDrag()
                    }
                    ListView.onReused: syncThumb()
                    Component.onDestruction: {
                        releaseThumb()
                        if (rowMouse.dragWanted && rowMouse.pressed) pane.releaseDrag()
                    }

                    Connections {
                        target: PhoneFiles
                        function onThumbRevisionChanged() {
                            if (!fileRow.wantsThumb) return
                            const url = PhoneFiles.thumbFor(fileRow.path)
                            if (url !== fileRow.thumbUrl) {
                                fileRow.thumbUrl = url
                                if (url.length > 0)
                                    fileRow.requestedThumbPath = ""
                                else
                                    fileRow.syncThumb()
                            }
                        }
                    }

                    Rectangle {
                        anchors.fill: parent
                        anchors.topMargin: 1
                        anchors.bottomMargin: 1
                        radius: Theme.radiusSm
                        color: fileRow.selected
                            ? Theme.secondaryContainer
                            : rowMouse.containsMouse
                              ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
                              : "transparent"
                        border.width: fileRow.cursor ? 2 : (Theme.graphite && fileRow.selected ? 1 : 0)
                        border.color: fileRow.cursor ? Theme.primary : Theme.surfaceContent
                        Behavior on color { ColorAnimation { duration: Theme.reduceMotion ? 0 : Theme.fadeFast } }
                    }
                    Item {
                        id: kindSlot
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        width: 28
                        height: 28
                        Icon {
                            id: kindGlyph
                            anchors.centerIn: parent
                            size: 20
                            name: pane.kindIcon(fileRow.kind)
                            color: fileRow.selected ? Theme.secondaryContainerContent
                                : fileRow.isDir ? Theme.primary : Theme.surfaceContentVariant
                            visible: rowThumb.status !== Image.Ready
                        }
                        RoundedImage {
                            id: rowThumb
                            objectName: "filesRowThumb"
                            anchors.fill: parent
                            visible: fileRow.thumbUrl.length > 0
                            radius: Theme.radiusXs
                            sourceSize: Qt.size(56, 56)
                            source: fileRow.thumbUrl
                        }
                    }
                    Txt {
                        anchors.left: kindSlot.right
                        anchors.leftMargin: 10
                        anchors.right: dateCell.visible ? dateCell.left : sizeCell.left
                        anchors.rightMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        elide: Text.ElideMiddle
                        role: "body"
                        color: fileRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                        text: fileRow.name
                    }
                    Txt {
                        id: dateCell
                        x: LayoutMirroring.enabled ? 252 - width : parent.width - 252
                        width: 150
                        anchors.verticalCenter: parent.verticalCenter
                        visible: heads.wide
                        elide: Text.ElideRight
                        role: "bodySmall"
                        muted: !fileRow.selected
                        color: fileRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                        text: pane.dateText(fileRow.modified)
                    }
                    Txt {
                        id: sizeCell
                        anchors.right: parent.right
                        anchors.rightMargin: 12
                        width: 80
                        anchors.verticalCenter: parent.verticalCenter
                        horizontalAlignment: Text.AlignRight
                        role: "bodySmall"
                        muted: !fileRow.selected
                        color: fileRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                        text: fileRow.sizeText
                    }
                    MouseArea {
                        id: rowMouse
                        objectName: "filesRow:" + fileRow.path
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        cursorShape: Theme.controlCursor
                        property point pressPos: Qt.point(0, 0)
                        // Pressed and taken out of the list: a drag onto the PC. Only
                        // then do the files come over, so a row nudged in place, or a
                        // press that wanders within the list, copies nothing.
                        property bool dragWanted: false
                        onPressed: (mouse) => {
                            fileList.forceActiveFocus(Qt.MouseFocusReason)
                            pressPos = Qt.point(mouse.x, mouse.y)
                            dragWanted = false
                            // A mouse drags rows out; a finger still scrolls the list.
                            preventStealing = mouse.button === Qt.LeftButton && mouse.source === Qt.MouseEventNotSynthesized
                        }
                        onPositionChanged: (mouse) => {
                            if (!pressed || dragWanted || !preventStealing || !(pressedButtons & Qt.LeftButton))
                                return
                            const at = mapToItem(fileList, mouse.x, mouse.y)
                            if (at.x < 0 || at.y < 0 || at.x > fileList.width || at.y > fileList.height) {
                                dragWanted = true
                                pane.dragFrom(fileRow.index)
                            }
                        }
                        onReleased: if (dragWanted) pane.releaseDrag()
                        onCanceled: if (dragWanted) pane.releaseDrag()
                        onClicked: (mouse) => {
                            if (dragWanted) return
                            fileList.keyed = false
                            fileList.currentIndex = fileRow.index
                            if (mouse.button === Qt.RightButton) {
                                if (!fileRow.selected) pane.selectOnly(fileRow.index)
                                menu.openAt(fileRow, mouse.x, mouse.y, pane.rowEntries())
                            } else if (mouse.modifiers & Qt.ShiftModifier) {
                                pane.selectRange(fileRow.index)
                            } else if (mouse.modifiers & Qt.ControlModifier) {
                                pane.toggleAt(fileRow.index)
                            } else {
                                pane.selectOnly(fileRow.index)
                            }
                        }
                        onDoubleClicked: (mouse) => {
                            if (mouse.button === Qt.LeftButton) pane.openRow(pane.rows[fileRow.index])
                        }
                    }
                }
            }

            Spinner {
                anchors.centerIn: parent
                visible: pane.available && PhoneFiles.status === "loading"
            }

            // Why there's nothing to show, with a way on.
            Notice {
                anchors.centerIn: parent
                width: Math.min(parent.width - 48, 400)
                visible: pane.deviceId.length === 0 || !pane.available
                    || (PhoneFiles.status !== "ready" && PhoneFiles.status !== "loading" && PhoneFiles.status !== "idle")
                icon: Icons.folder
                feature: pane.available ? ({}) : pane.filesFeature
                title: pane.deviceId.length === 0 ? qsTr("Pair your phone to browse its files")
                    : !pane.available ? qsTr("%1 doesn't share its files with this PC yet").arg(pane.deviceName)
                    : PhoneFiles.status === "offline" ? qsTr("%1 isn't connected").arg(pane.deviceName)
                    : PhoneFiles.status === "off" ? qsTr("%1 doesn't share its files with this PC").arg(pane.deviceName)
                    : PhoneFiles.status === "unsupported" ? qsTr("Allow file access on %1").arg(pane.deviceName)
                    : qsTr("Couldn't open this folder")
                hint: pane.deviceId.length === 0 ? ""
                    : !pane.available ? qsTr("On the phone, allow All files access (or pick folders) in Settings › Files and photos, then turn on Browse this phone's storage in File Explorer for this PC in Settings › Your devices.")
                    : PhoneFiles.status === "offline" ? qsTr("Connect %1 to browse its files.").arg(pane.deviceName)
                    : PhoneFiles.status === "off" ? qsTr("On the phone, open Settings › Your devices and turn on Browse this phone's storage in File Explorer for this PC. The phone may ask you to allow it.")
                    : PhoneFiles.status === "unsupported" ? qsTr("On the phone, open Settings › Files and photos and allow All files access, or add folders under Selected folders only.")
                    : qsTr("It may have been moved or deleted on the phone.")
                action: pane.available && pane.deviceId.length > 0 ? qsTr("Try again") : ""
                onActed: PhoneFiles.refresh()
            }
            Notice {
                anchors.centerIn: parent
                width: Math.min(parent.width - 48, 400)
                visible: pane.ready && pane.rows.length === 0
                icon: PhoneFiles.query.length > 0 ? Icons.search : Icons.folder
                title: PhoneFiles.query.length > 0 ? qsTr("No names here have “%1” in them").arg(PhoneFiles.query)
                    : PhoneFiles.hidden > 0 ? qsTr("Only hidden files here")
                    : qsTr("This folder is empty")
                hint: PhoneFiles.query.length === 0 && PhoneFiles.hidden === 0 && pane.canChange
                    ? qsTr("Drop files here to send them to the phone.") : ""
                action: PhoneFiles.query.length === 0 && PhoneFiles.hidden > 0 ? qsTr("Show hidden files") : ""
                onActed: PhoneFiles.revealHidden(true)
            }

            // Files dragged in from this PC go to the folder shown.
            DropArea {
                id: dropArea
                anchors.fill: parent
                enabled: pane.canChange && !pane.draggingOut
                function localUrls(drag) {
                    return drag.hasUrls && (drag.supportedActions & Qt.CopyAction) ? pane.urlStrings(drag.urls) : []
                }
                onEntered: (drag) => {
                    if (localUrls(drag).length > 0)
                        drag.accept(Qt.CopyAction)
                    else
                        drag.accepted = false
                }
                onPositionChanged: (drag) => drag.accept(Qt.CopyAction)
                onDropped: (drop) => {
                    const urls = localUrls(drop)
                    if (urls.length > 0) {
                        PhoneFiles.upload(urls)
                        drop.accept(Qt.CopyAction)
                    } else {
                        drop.accepted = false
                    }
                }
            }
            Rectangle {
                anchors.fill: parent
                anchors.margins: 12
                z: 10
                visible: opacity > 0
                opacity: dropArea.containsDrag ? 1 : 0
                Behavior on opacity { NumberAnimation { duration: Theme.reduceMotion ? 0 : Theme.fadeFast } }
                radius: Theme.radiusLg
                color: Qt.rgba(Theme.primaryContainer.r, Theme.primaryContainer.g, Theme.primaryContainer.b, 0.92)
                border.width: 2
                border.color: Theme.primary
                Column {
                    anchors.centerIn: parent
                    width: parent.width - 48
                    spacing: 8
                    Icon {
                        anchors.horizontalCenter: parent.horizontalCenter
                        size: 32
                        name: Icons.download
                        rotation: 180
                        color: Theme.primaryContainerContent
                    }
                    Txt {
                        width: parent.width
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.WordWrap
                        role: "title"
                        color: Theme.primaryContainerContent
                        text: qsTr("Drop to send to %1").arg(pane.folderName)
                    }
                }
            }
        }

        // The job running, with its progress and Stop.
        PhoneFilesJobBar {
            id: jobBar
            pane: pane
            objectName: "filesJob"
            anchors.bottom: parent.bottom
            width: parent.width
            height: pane.busy ? 52 : 0
            clip: true
            color: Theme.surfaceContainer
            Behavior on height { NumberAnimation { duration: Theme.reduceMotion ? 0 : Theme.fadeNormal; easing.type: Easing.OutCubic } }
            readonly property real progress: PhoneFiles.jobBytes > 0 ? Math.min(1, PhoneFiles.jobBytesDone / PhoneFiles.jobBytes)
                : PhoneFiles.jobFiles > 0 ? Math.min(1, PhoneFiles.jobFilesDone / PhoneFiles.jobFiles) : -1
            readonly property bool stoppable: ["open", "save", "upload", "delete", "move", "drag"].indexOf(PhoneFiles.job) >= 0
            readonly property string text: {
                const name = PhoneFiles.jobName
                const many = PhoneFiles.jobFiles > 0
                switch (PhoneFiles.job) {
                case "open": return qsTr("Opening %1…").arg(name)
                case "save": return name.length > 0 ? qsTr("Saving %1…").arg(name)
                    : many ? qsTr("Saving %1 of %2 files…").arg(PhoneFiles.jobFilesDone).arg(PhoneFiles.jobFiles)
                    : qsTr("Getting ready to save…")
                case "upload": return name.length > 0 ? qsTr("Sending %1 to the phone…").arg(name)
                    : many ? qsTr("Sending %1 of %2 files…").arg(PhoneFiles.jobFilesDone).arg(PhoneFiles.jobFiles)
                    : qsTr("Getting ready to send…")
                case "delete": return qsTr("Deleting…")
                case "move": return name.length > 0 ? qsTr("Moving %1…").arg(name)
                    : qsTr("Moving %1 of %2 items…").arg(PhoneFiles.jobFilesDone).arg(PhoneFiles.jobFiles)
                case "rename": return qsTr("Renaming…")
                case "newFolder": return qsTr("Making the folder…")
                case "drag": return name.length > 0 ? qsTr("Getting %1 ready to drag…").arg(name)
                    : many ? qsTr("Getting %1 of %2 files ready to drag…").arg(PhoneFiles.jobFilesDone).arg(PhoneFiles.jobFiles)
                    : qsTr("Getting ready to drag…")
                default: return ""
                }
            }
            Divider { anchors.top: parent.top; width: parent.width }
            Txt {
                id: jobText
                objectName: "filesJobText"
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: jobBytesText.visible ? jobBytesText.left : (stopButton.visible ? stopButton.left : parent.right)
                anchors.rightMargin: 12
                y: 9
                elide: Text.ElideMiddle
                role: "bodySmall"
                text: jobBar.text
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
            Txt {
                id: jobBytesText
                objectName: "filesJobBytes"
                anchors.right: stopButton.visible ? stopButton.left : parent.right
                anchors.rightMargin: 12
                y: 9
                visible: PhoneFiles.jobBytes > 0
                role: "caption"
                muted: true
                text: qsTr("%1 of %2").arg(pane.bytesText(PhoneFiles.jobBytesDone)).arg(pane.bytesText(PhoneFiles.jobBytes))
            }
            Rectangle {
                id: track
                objectName: "filesJobTrack"
                anchors.left: jobText.left
                anchors.right: stopButton.visible ? stopButton.left : parent.right
                anchors.rightMargin: 12
                y: 34
                height: 4
                radius: 2
                color: Theme.surfaceContainerHighest
                Accessible.role: Accessible.ProgressBar
                Accessible.name: jobBar.text
                Rectangle {
                    height: parent.height
                    radius: 2
                    color: Theme.primary
                    // Without a size to go by, a short piece sweeps across.
                    width: jobBar.progress >= 0 ? parent.width * jobBar.progress : parent.width * 0.25
                    x: jobBar.progress >= 0 ? 0 : sweep.x
                    Behavior on width { enabled: jobBar.progress >= 0 && !Theme.reduceMotion; NumberAnimation { duration: 160 } }
                }
                Item {
                    id: sweep
                    objectName: "filesJobSweep"
                    // Not while the pane, or its window (hidden to the tray), is out of sight.
                    readonly property bool windowShown: Window.window !== null
                        && Window.window.visible
                        && Window.window.visibility !== Window.Hidden
                        && Window.window.visibility !== Window.Minimized
                    readonly property bool moving: pane.busy && jobBar.progress < 0 && !Theme.reduceMotion
                        && track.visible && windowShown
                    NumberAnimation on x {
                        running: sweep.moving
                        loops: Animation.Infinite
                        from: 0
                        to: track.width * 0.75
                        duration: 1100
                        easing.type: Easing.InOutSine
                    }
                }
            }
            Button {
                id: stopButton
                anchors.right: parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                visible: jobBar.stoppable
                variant: "text"
                size: "sm"
                text: qsTr("Stop")
                onClicked: PhoneFiles.stop()
            }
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
        out.push({ key: "goToPath", label: qsTr("Go to path"), icon: Icons.edit, hint: "Ctrl+L" })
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
        objectName: "filesNameSheet"
        property string mode: "rename"
        property string path
        property string problem
        cardWidth: 420

        function ask(kind, row) {
            mode = kind
            problem = ""
            path = row ? row.path : ""
            nameField.text = row ? row.name : PhoneFiles.newFolderName()
            open()
            nameField.forceActiveFocus()
            // The name without its extension is picked, ready to type over.
            const dot = row && !row.isDir ? nameField.text.lastIndexOf(".") : -1
            nameField.select(0, dot > 0 ? dot : nameField.text.length)
        }
        function accept() {
            const reason = mode === "rename" ? PhoneFiles.rename(path, nameField.text) : PhoneFiles.newFolder(nameField.text)
            if (reason.length > 0) {
                problem = reason
                return
            }
            close()
            fileList.forceActiveFocus()
        }

        Column {
            width: parent.width
            spacing: 14
            Txt {
                role: "title"
                text: nameSheet.mode === "rename" ? qsTr("Rename") : qsTr("New folder")
                Accessible.role: Accessible.Heading
            }
            Rectangle {
                width: parent.width
                height: 40
                radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                border.width: nameField.activeFocus ? 2 : 1
                border.color: nameField.activeFocus ? Theme.primary : Theme.outlineVariant
                TextInput {
                    id: nameField
                    objectName: "filesNameField"
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    verticalAlignment: TextInput.AlignVCenter
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    clip: true
                    maximumLength: 255
                    Accessible.role: Accessible.EditableText
                    Accessible.name: nameSheet.mode === "rename" ? qsTr("New name") : qsTr("Folder name")
                    onTextChanged: nameSheet.problem = ""
                    Keys.onReturnPressed: nameSheet.accept()
                    Keys.onEnterPressed: nameSheet.accept()
                }
            }
            Txt {
                width: parent.width
                visible: nameSheet.problem.length > 0
                wrapMode: Text.WordWrap
                role: "bodySmall"
                color: Theme.error
                text: nameSheet.problem
                Accessible.role: Accessible.AlertMessage
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button {
                    variant: "text"
                    text: qsTr("Cancel")
                    onClicked: nameSheet.close()
                }
                Button {
                    text: nameSheet.mode === "rename" ? qsTr("Rename") : qsTr("Make folder")
                    enabled: nameField.text.trim().length > 0
                    onClicked: nameSheet.accept()
                }
            }
        }
    }
}
