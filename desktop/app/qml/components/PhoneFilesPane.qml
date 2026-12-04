// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// The phone's files: the Files view of the Photos page (#761, #734). Places
// (the phone's storage and its known folders) on the left; the folder shown on
// the right, with breadcrumbs, sort, search in the folder, multi-select, Open,
// Save, Rename, New folder, Delete (asks first, as Photos does) and files
// dropped in or added to send. PhoneFiles (Rust) lists and does the work over
// the phone's storage service, behind the same switches as File Explorer.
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
        const y = fileList.contentY
        const cursorPath = fileList.currentIndex >= 0 && fileList.currentIndex < rows.length
            ? rows[fileList.currentIndex].path : ""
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
            fileList.currentIndex = index
            Qt.callLater(() => fileList.contentY = Math.max(0, Math.min(y, fileList.contentHeight - fileList.height)))
        } else {
            fileList.currentIndex = -1
            fileList.positionViewAtBeginning()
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
            if (typeof deleteButton.Accessible.announce === "function")
                deleteButton.Accessible.announce(deletePrompt)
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
        if (selectedCount === 0 && fileList.currentIndex >= 0) selectOnly(fileList.currentIndex)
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
        }
    }
    onDeviceIdChanged: {
        clearSelection()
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
            searchField.text = ""
        }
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
            width: 36; height: 36
            stroke: 1.5
            path: notice.icon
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
                x: 12
                anchors.verticalCenter: parent.verticalCenter
                width: 18; height: 18
                path: pane.placeIcon(placeRow.name)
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
                width: 12; height: 12
                path: PhoneFiles.descending ? Icons.chevronDown : Icons.chevronUp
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
            x: 20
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
        Item {
            id: toolbar
            width: parent.width
            height: 56
            readonly property bool picking: pane.selectedCount > 0

            Row {
                id: crumbBar
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.right: tools.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                height: 34
                spacing: 4
                visible: !toolbar.picking && pane.available
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.back
                    label: qsTr("Up one folder")
                    enabled: pane.crumbs.length > 1
                    onClicked: pane.goUp()
                }
                Flickable {
                    anchors.verticalCenter: parent.verticalCenter
                    width: Math.max(0, parent.width - 38)
                    height: parent.height
                    contentWidth: crumbRow.width
                    contentX: Math.max(0, contentWidth - width)
                    clip: true
                    interactive: contentWidth > width
                    boundsBehavior: Flickable.StopAtBounds
                    Row {
                        id: crumbRow
                        height: parent.height
                        spacing: 2
                        Accessible.role: Accessible.List
                        Accessible.name: qsTr("Folder path")
                        Repeater {
                            model: pane.crumbs
                            delegate: Row {
                                id: crumb
                                required property var modelData
                                required property int index
                                readonly property bool last: index === pane.crumbs.length - 1
                                height: crumbRow.height
                                spacing: 2
                                Icon {
                                    visible: crumb.index > 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: 14; height: 14
                                    path: Icons.chevronRight
                                    color: Theme.surfaceContentVariant
                                }
                                Chip {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: crumb.modelData.name.length > 0 ? crumb.modelData.name : pane.deviceName
                                    iconPath: crumb.index === 0 ? Icons.phone : ""
                                    selected: crumb.last
                                    interactive: !crumb.last
                                    onClicked: pane.openFolder(crumb.modelData.path)
                                }
                            }
                        }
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
                    anchors.verticalCenter: parent.verticalCenter
                    width: folderPane.compact ? 150 : 210
                    height: 34
                    radius: Theme.graphite ? Theme.radiusSm : height / 2
                    color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHighest)
                    border.width: searchField.activeFocus ? 2 : (Theme.graphite || Theme.glass ? 1 : 0)
                    border.color: searchField.activeFocus ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
                    opacity: pane.ready ? 1 : 0.5
                    Icon {
                        id: searchIcon
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        width: 15; height: 15
                        path: Icons.search
                        color: Theme.surfaceContentVariant
                    }
                    TextInput {
                        id: searchField
                        objectName: "filesSearch"
                        anchors.left: searchIcon.right
                        anchors.leftMargin: 6
                        anchors.right: clearSearch.visible ? clearSearch.left : parent.right
                        anchors.rightMargin: clearSearch.visible ? 0 : 10
                        anchors.verticalCenter: parent.verticalCenter
                        enabled: pane.ready
                        font.family: Theme.fontUi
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
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: pane.singleRow !== null && PhoneFiles.canWrite
                    tonal: true
                    iconPath: Icons.edit
                    label: qsTr("Rename")
                    enabled: pane.canChange
                    onClicked: pane.startRename()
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
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    tonal: true
                    iconPath: Icons.folder
                    label: qsTr("Save to folder…")
                    enabled: pane.canRead
                    onClicked: {
                        pane.confirmDelete = false
                        saveToFolderPicker.open()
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

        // What the phone has no trash for waits for a yes.
        Rectangle {
            id: untrashableBar
            anchors.top: offlineBar.bottom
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
        Item {
            id: heads
            anchors.top: untrashableBar.bottom
            width: parent.width
            height: visible ? 30 : 0
            visible: pane.ready && pane.rows.length > 0
            readonly property bool wide: width >= 520

            Head {
                x: 56
                width: parent.width - x - (heads.wide ? 260 : 100)
                key: "name"
                label: qsTr("Name")
            }
            Head {
                x: parent.width - 260
                width: 150
                visible: heads.wide
                key: "date"
                label: qsTr("Modified")
            }
            Head {
                x: parent.width - 100
                width: 80
                key: "size"
                label: qsTr("Size")
                align: Text.AlignRight
            }
        }

        Item {
            id: listArea
            anchors.top: heads.bottom
            anchors.bottom: jobBar.top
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
                    Icon {
                        id: kindGlyph
                        x: 14
                        anchors.verticalCenter: parent.verticalCenter
                        width: 20; height: 20
                        path: pane.kindIcon(fileRow.kind)
                        color: fileRow.selected ? Theme.secondaryContainerContent
                            : fileRow.isDir ? Theme.primary : Theme.surfaceContentVariant
                    }
                    Txt {
                        anchors.left: kindGlyph.right
                        anchors.leftMargin: 14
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
                        x: parent.width - 252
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
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        cursorShape: Theme.controlCursor
                        onPressed: fileList.forceActiveFocus(Qt.MouseFocusReason)
                        onClicked: (mouse) => {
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
                    : !pane.available ? qsTr("On the phone, allow All files access (or pick folders) in Settings › Permissions, then turn on Browse this phone's storage in File Explorer for this PC in Settings › Devices.")
                    : PhoneFiles.status === "offline" ? qsTr("Connect %1 to browse its files.").arg(pane.deviceName)
                    : PhoneFiles.status === "off" ? qsTr("On the phone, open Settings › Devices and turn on Browse this phone's storage in File Explorer for this PC. The phone may ask you to allow it.")
                    : PhoneFiles.status === "unsupported" ? qsTr("On the phone, open Settings › Permissions › Photos and videos and allow All files access, or add folders under Selected folders only.")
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
                enabled: pane.canChange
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
                        width: 32; height: 32
                        path: Icons.download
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
        Rectangle {
            id: jobBar
            objectName: "filesJob"
            anchors.bottom: parent.bottom
            width: parent.width
            height: pane.busy ? 52 : 0
            clip: true
            color: Theme.surfaceContainer
            Behavior on height { NumberAnimation { duration: Theme.reduceMotion ? 0 : Theme.fadeNormal; easing.type: Easing.OutCubic } }
            readonly property real progress: PhoneFiles.jobBytes > 0 ? Math.min(1, PhoneFiles.jobBytesDone / PhoneFiles.jobBytes)
                : PhoneFiles.jobFiles > 0 ? Math.min(1, PhoneFiles.jobFilesDone / PhoneFiles.jobFiles) : -1
            readonly property bool stoppable: ["open", "save", "upload", "delete"].indexOf(PhoneFiles.job) >= 0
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
                case "rename": return qsTr("Renaming…")
                case "newFolder": return qsTr("Making the folder…")
                default: return ""
                }
            }
            Divider { anchors.top: parent.top; width: parent.width }
            Txt {
                id: jobText
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: stopButton.visible ? stopButton.left : parent.right
                anchors.rightMargin: 12
                y: 9
                elide: Text.ElideMiddle
                role: "bodySmall"
                text: jobBar.text
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
            Txt {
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
                anchors.left: jobText.left
                anchors.right: jobText.right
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
                    NumberAnimation on x {
                        running: pane.busy && jobBar.progress < 0 && !Theme.reduceMotion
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
        out.push({ key: "hidden", label: qsTr("Show hidden files"), icon: PhoneFiles.showHidden ? Icons.check : Icons.eyeOff })
        out.push({ key: "selectAll", label: qsTr("Select all"), icon: Icons.checkSquare })
        return out
    }
    function rowEntries() {
        const out = []
        if (singleRow)
            out.push({ key: "open", label: singleRow.isDir ? qsTr("Open folder") : qsTr("Open"), icon: Icons.openExternal })
        out.push({ key: "save", label: qsTr("Save to PC"), icon: Icons.download })
        out.push({ key: "saveTo", label: qsTr("Save to folder…"), icon: Icons.folder })
        if (PhoneFiles.canWrite) {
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
    Sheet {
        id: nameSheet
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
