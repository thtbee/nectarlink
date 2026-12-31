// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Files list of the folder shown, with what to say when it has nothing
// to show, and where files dropped in land.
Item {
    required property Item pane
    required property Item heads
    required property ContextMenu menu
    required property ListModel rowModel

    property alias fileList: fileList
    function turnTo(way) {
        turn.come((Qt.application.layoutDirection === Qt.RightToLeft ? -way : way) * Theme.pageTravel, 0)
    }
    Glide { id: turn; objectName: "filesTurn"; item: fileList; moves: true }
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
        // The same folder changed: its rows move. Another one is just there.
        property bool livens: false
        remove: RowLeaves { on: fileList.livens }
        currentIndex: -1
        keyNavigationEnabled: false
        activeFocusOnTab: true
        // Keyboard use shows the cursor's ring; a click hides it again.
        property bool keyed: false
        Accessible.role: Accessible.List
        Accessible.name: qsTranslate("PhoneFilesPane", "Files in %1").arg(pane.folderName)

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
            // Alt first: Alt+Up goes up a folder, a plain Up moves the cursor.
            if (event.key === Qt.Key_Backspace
                    || ((event.key === Qt.Key_Up || event.key === Qt.Key_Left) && (event.modifiers & Qt.AltModifier))) {
                pane.goUp()
            } else if (event.key === Qt.Key_Down) {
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
                pane.deleteSelected(event.isAutoRepeat)
            } else if (event.key === Qt.Key_F2) {
                pane.selectCurrentIfNone()
                pane.startRename()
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
            required property string json
            readonly property var entry: JSON.parse(json)
            readonly property string name: entry.name
            readonly property string path: entry.path
            readonly property bool isDir: entry.isDir
            readonly property string kind: entry.kind
            readonly property string sizeText: entry.sizeText
            readonly property real modified: entry.modified
            Glide { id: rowGlide; moves: fileList.livens }
            ListView.onAdd: if (fileList.livens) rowGlide.come(0, Theme.rowTravel)
            readonly property bool selected: pane.isSelected(path)
            readonly property bool cursor: fileList.activeFocus && fileList.keyed && fileList.currentIndex === index
            readonly property bool wantsThumb: !isDir && (kind === "image" || kind === "video")
            property string requestedThumbPath: ""
            property string thumbUrl: ""
            width: fileList.width
            height: 44
            Accessible.role: Accessible.ListItem
            Accessible.name: isDir
                ? qsTranslate("PhoneFilesPane", "%1, folder, modified %2").arg(name).arg(pane.dateText(modified))
                : qsTranslate("PhoneFilesPane", "%1, %2, %3, modified %4").arg(name).arg(pane.kindLabel(kind))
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
                rowGlide.aside(index < 0)
                releaseThumb()
                thumbUrl = ""
                if (rowMouse.dragWanted) pane.releaseDrag()
            }
            ListView.onReused: {
                rowGlide.anew()
                syncThumb()
            }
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
                    ? Theme.pageFill(Theme.secondaryContainer)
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
        // The button says it already.
        feature: pane.available || pane.wayIn.length > 0 ? ({}) : pane.filesFeature
        title: pane.deviceId.length === 0 ? qsTranslate("PhoneFilesPane", "Pair your phone to browse its files")
            : !pane.available ? qsTranslate("PhoneFilesPane", "%1 doesn't share its files with this PC yet").arg(pane.deviceName)
            : PhoneFiles.status === "offline" ? (Iphone.asleep(pane.deviceId) ? Iphone.asleepTitle(pane.deviceName)
                : qsTranslate("PhoneFilesPane", "%1 isn't connected").arg(pane.deviceName))
            : PhoneFiles.status === "off" ? qsTranslate("PhoneFilesPane", "%1 doesn't share its files with this PC").arg(pane.deviceName)
            : PhoneFiles.status === "unsupported" ? qsTranslate("PhoneFilesPane", "Allow file access on %1").arg(pane.deviceName)
            : qsTranslate("PhoneFilesPane", "Couldn't open this folder")
        hint: pane.deviceId.length === 0 ? ""
            : pane.wayIn.length > 0 && !pane.wasAsked ? qsTranslate("MirrorWindow", "Allow it on your phone")
            // Asked: the way there too, for a phone that shows no notifications.
            : !pane.available ? (pane.wasAsked ? qsTranslate("SettingsPage", "Sent. Finish on %1.").arg(pane.deviceName) + "\n\n" : "")
                + qsTranslate("PhoneFilesPane", "On the phone, allow All files access (or pick folders) in Settings › Files and photos, then turn on Browse this phone's storage for this PC in Settings › Your devices.")
            : PhoneFiles.status === "offline" ? (Iphone.asleep(pane.deviceId) ? Iphone.wakeHint(pane.deviceName) : "")
            : PhoneFiles.status === "off" ? qsTranslate("PhoneFilesPane", "On the phone, turn on Browse this phone's storage for this PC in Settings › Your devices.")
            : PhoneFiles.status === "unsupported" ? qsTranslate("PhoneFilesPane", "On the phone, open Settings › Files and photos and allow All files access, or add folders under Selected folders only.")
            : qsTranslate("PhoneFilesPane", "It may have been moved or deleted on the phone.")
        action: pane.deviceId.length === 0 ? ""
            : pane.available ? qsTranslate("PhoneFilesPane", "Try again")
            : pane.wayIn.length > 0 && !pane.wasAsked ? qsTranslate("SettingsPage", "Ask on phone") : ""
        onActed: pane.available ? PhoneFiles.refresh() : pane.askPhone()
    }
    Notice {
        anchors.centerIn: parent
        width: Math.min(parent.width - 48, 400)
        visible: pane.ready && pane.rows.length === 0
        icon: PhoneFiles.query.length > 0 ? Icons.search : Icons.folder
        title: PhoneFiles.query.length > 0 ? qsTranslate("PhoneFilesPane", "No names here have “%1” in them").arg(PhoneFiles.query)
            : PhoneFiles.hidden > 0 ? qsTranslate("PhoneFilesPane", "Only hidden files here")
            : qsTranslate("PhoneFilesPane", "This folder is empty")
        hint: PhoneFiles.query.length === 0 && PhoneFiles.hidden === 0 && pane.canChange
            ? qsTranslate("PhoneFilesPane", "Drop files here to send them to the phone.") : ""
        action: PhoneFiles.query.length === 0 && PhoneFiles.hidden > 0 ? qsTranslate("PhoneFilesPane", "Show hidden files") : ""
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
                text: qsTranslate("PhoneFilesPane", "Drop to send to %1").arg(pane.folderName)
            }
        }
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
            objectName: "filesNoticeAction"
            anchors.horizontalCenter: parent.horizontalCenter
            visible: notice.action.length > 0
            variant: "tonal"
            size: "sm"
            text: notice.action
            onClicked: notice.acted()
        }
    }
}
