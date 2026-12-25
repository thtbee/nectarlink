// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// The Files toolbar: the path bar (or a field to type a path), search, sort
// and more, or what can be done with the picked files.
Item {
    id: toolbar
    required property Item pane
    required property Item folderPane
    required property ListView fileList
    required property ContextMenu menu
    required property FileDialog addFilesPicker

    property alias crumbArea: crumbArea
    property alias pathField: pathField
    property alias searchBox: searchBox
    property alias searchField: searchField
    property alias deleteButton: deleteButton
    width: parent.width
    height: 56
    readonly property bool picking: pane.selectedCount > 0
    // Delete asked: only the question's own buttons show, so nothing overlaps
    // and Delete isn't under the pointer that asked.
    readonly property bool asking: picking && pane.confirmDelete

    // What the actions for the picked files need, and which fit beside the
    // count. The ones that don't are under More.
    readonly property real actionRoom: width - 24 - closePicked.width - 8 - Math.min(pickedCount.implicitWidth, 120) - 12
    readonly property real actionsWidth: {
        const room = (item) => item.wanted ? item.implicitWidth + pickedActions.spacing : 0
        return room(renameButton) + room(deleteButton) + room(saveButton) + pickedMore.implicitWidth
    }
    readonly property bool openFits: actionsWidth + openButton.implicitWidth + pickedActions.spacing <= actionRoom
    readonly property bool moveFits: actionsWidth + (openButton.wanted ? openButton.implicitWidth + pickedActions.spacing : 0)
        + moveButton.implicitWidth + pickedActions.spacing <= actionRoom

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
            label: qsTranslate("PhoneFilesPane", "Up one folder")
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
                Accessible.name: qsTranslate("PhoneFilesPane", "Folder path")
                Chip {
                    id: foldChip
                    raised: true
                    objectName: "filesPathFold"
                    anchors.verticalCenter: parent.verticalCenter
                    // Narrowed to nothing when unused, so it's measured the same.
                    width: crumbArea.folded ? implicitWidth : 0
                    clip: true
                    enabled: crumbArea.folded
                    Accessible.ignored: !crumbArea.folded
                    text: "…"
                    description: qsTranslate("PhoneFilesPane", "Folders before this one")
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
                            raised: true
                            verbatim: true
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
                color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.surfaceContainerHighest))
                border.width: 2
                border.color: pane.pathMessage.length > 0 ? Theme.error : Theme.primary
            }
            Field {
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
                Accessible.name: qsTranslate("PhoneFilesPane", "Path on the phone")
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
                    text: qsTranslate("PhoneFilesPane", "A path on the phone, like /DCIM/Camera")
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
                label: qsTranslate("PhoneFilesPane", "Copy path")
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
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.surfaceContainerHighest))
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
                Accessible.name: qsTranslate("PhoneFilesPane", "Search this folder")
                onClicked: searchBox.open()
            }
            Field {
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
                Accessible.name: qsTranslate("PhoneFilesPane", "Search this folder")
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
                    text: qsTranslate("PhoneFilesPane", "Search this folder")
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
                label: qsTranslate("PhoneFilesPane", "Clear search")
                onClicked: searchField.text = ""
            }
        }
        IconButton {
            id: sortButton
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.listBullets
            label: qsTranslate("PhoneFilesPane", "Sort")
            enabled: pane.ready
            onClicked: menu.openAt(sortButton, 0, sortButton.height + 4, pane.sortEntries())
        }
        IconButton {
            id: moreButton
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.more
            label: qsTranslate("PhoneFilesPane", "More")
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
            text: qsTranslate("PhoneFilesPane", "Add files")
            enabled: pane.canChange
            onClicked: addFilesPicker.open()
        }
    }

    // What's picked, and what can be done with it.
    Row {
        id: pickedInfo
        objectName: "filesPickedInfo"
        readonly property real room: toolbar.width - 24 - pickedActions.width - 12
        anchors.left: parent.left
        anchors.leftMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        spacing: 8
        visible: toolbar.picking
        IconButton {
            id: closePicked
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.close
            label: qsTranslate("PhoneFilesPane", "Cancel selection")
            onClicked: pane.clearSelection()
        }
        Txt {
            id: pickedCount
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, Math.max(0, pickedInfo.room - closePicked.width - pickedInfo.spacing))
            elide: Text.ElideRight
            role: "title"
            size: 15
            text: qsTranslate("PhoneFilesPane", "%n selected", "", pane.selectedCount)
        }
        Button {
            id: selectAllButton
            objectName: "filesSelectAll"
            anchors.verticalCenter: parent.verticalCenter
            visible: !toolbar.asking && !folderPane.compact && pane.selectedCount < pane.rows.length
                && closePicked.width + pickedCount.implicitWidth + implicitWidth + 2 * pickedInfo.spacing <= pickedInfo.room
            variant: "text"
            size: "sm"
            text: qsTranslate("PhoneFilesPane", "Select all")
            onClicked: pane.selectAll()
        }
    }
    // What can be done with what's picked: one height for all, as in
    // Photos, and the rest (Save to folder, Copy path) under More.
    Row {
        id: pickedActions
        objectName: "filesPickedActions"
        anchors.right: parent.right
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        spacing: 6
        visible: toolbar.picking

        Button {
            id: openButton
            readonly property bool wanted: pane.singleRow !== null && !pane.singleRow.isDir
            anchors.verticalCenter: parent.verticalCenter
            visible: wanted && toolbar.openFits && !toolbar.asking
            variant: "tonal"
            size: "sm"
            iconPath: Icons.openExternal
            text: qsTranslate("PhoneFilesPane", "Open")
            enabled: pane.canRead
            onClicked: pane.openRow(pane.singleRow)
        }
        ToolbarIconButton {
            id: renameButton
            readonly property bool wanted: pane.singleRow !== null && PhoneFiles.canWrite
            anchors.verticalCenter: parent.verticalCenter
            visible: wanted && !toolbar.asking
            iconPath: Icons.edit
            label: qsTranslate("PhoneFilesPane", "Rename")
            enabled: pane.canChange
            onClicked: pane.startRename()
        }
        Button {
            id: moveButton
            objectName: "filesMove"
            anchors.verticalCenter: parent.verticalCenter
            visible: PhoneFiles.canWrite && !folderPane.compact && toolbar.moveFits && !toolbar.asking
            variant: "tonal"
            size: "sm"
            iconPath: Icons.folder
            text: qsTranslate("PhoneFilesPane", "Move to…")
            Accessible.description: qsTranslate("PhoneFilesPane", "Move to another folder on the phone")
            enabled: pane.canChange
            onClicked: pane.startMove()
        }
        Button {
            objectName: "filesDeleteCancel"
            anchors.verticalCenter: parent.verticalCenter
            visible: toolbar.asking
            variant: "text"
            size: "sm"
            text: qsTranslate("PhoneFilesPane", "Cancel")
            onClicked: pane.confirmDelete = false
        }
        // Enter or Space held on Delete asks once and doesn't answer itself.
        Item {
            id: heldKeys
            Keys.onPressed: (event) => event.accepted = event.isAutoRepeat
        }
        Button {
            id: deleteButton
            objectName: "filesDelete"
            readonly property bool wanted: PhoneFiles.canWrite
            anchors.verticalCenter: parent.verticalCenter
            visible: wanted
            Keys.forwardTo: [heldKeys]
            variant: !pane.confirmDelete ? "tonal" : (pane.allMedia ? "fill" : "danger")
            size: "sm"
            iconPath: Icons.trash
            text: pane.confirmDelete
                ? (pane.allMedia ? qsTranslate("PhoneFilesPane", "Move to the phone's trash?") : qsTranslate("PhoneFilesPane", "Delete for good?"))
                : qsTranslate("PhoneFilesPane", "Delete")
            Accessible.name: pane.confirmDelete ? text : qsTranslate("PhoneFilesPane", "Delete")
            Accessible.description: pane.confirmDelete ? pane.deletePrompt : ""
            enabled: pane.canChange
            onClicked: pane.deleteSelected()
        }
        Button {
            id: saveButton
            objectName: "filesSave"
            readonly property bool wanted: true
            anchors.verticalCenter: parent.verticalCenter
            visible: !toolbar.asking
            variant: "fill"
            size: "sm"
            iconPath: Icons.download
            text: qsTranslate("PhoneFilesPane", "Save to PC")
            enabled: pane.canRead
            onClicked: pane.saveSelected("")
        }
        ToolbarIconButton {
            id: pickedMore
            objectName: "filesPickedMore"
            anchors.verticalCenter: parent.verticalCenter
            visible: !toolbar.asking
            iconPath: Icons.more
            label: qsTranslate("PhoneFilesPane", "More")
            onClicked: {
                pane.confirmDelete = false
                menu.openAt(pickedMore, 0, pickedMore.height + 4, pane.rowEntries(), false)
            }
        }
    }

    Divider { anchors.bottom: parent.bottom; width: parent.width }
}
