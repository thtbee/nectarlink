// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Timeline: searchable, paged local history of everything that moved between
// this PC and paired devices (files, folders, clips, links, saved photos,
// voice recordings, and screen mirroring / webcam sessions).
Item {
    id: page
    property bool active: true
    property bool confirmClearAll: false

    onActiveChanged: if (!active) deviceMenu.close()

    visible: active

    Binding {
        target: TimelineModel
        property: "pageActive"
        value: page.active
    }

    Shortcut {
        sequence: "Esc"
        enabled: page.active && !ModalStack.top(page.Window.window) && !deviceMenu.opened && page.confirmClearAll
        onActivated: page.confirmClearAll = false
    }

    readonly property var kindOptions: [
        { key: "", label: qsTr("All"), icon: "" },
        { key: "file", label: qsTr("Files"), icon: Icons.folder },
        { key: "clip", label: qsTr("Clips"), icon: Icons.clipboard },
        { key: "link", label: qsTr("Links"), icon: Icons.globe },
        { key: "photo", label: qsTr("Photos"), icon: Icons.photo },
        { key: "recording", label: qsTr("Recordings"), icon: Icons.mic },
        { key: "session", label: qsTr("Sessions"), icon: Icons.mirror }
    ]

    readonly property string selectedDeviceName: {
        if (TimelineModel.deviceFilter.length === 0)
            return qsTr("All devices")
        // Filtered by a device that's been unpaired since: not "all".
        const row = DeviceList.count > 0 ? DeviceList.rowOf(TimelineModel.deviceFilter) : -1
        return row >= 0 ? DeviceList.deviceNameAt(row) : qsTr("A removed device")
    }

    Connections {
        target: TimelineModel
        function onHasAnyChanged() {
            if (!TimelineModel.hasAny) {
                page.confirmClearAll = false
                deviceMenu.close()
                if (searchInput.text.length > 0)
                    searchInput.text = ""
                if (TimelineModel.searchQuery.length > 0)
                    TimelineModel.searchQuery = ""
                if (TimelineModel.kindFilter.length > 0)
                    TimelineModel.kindFilter = ""
                if (TimelineModel.deviceFilter.length > 0)
                    TimelineModel.deviceFilter = ""
            }
        }
    }

    Connections {
        target: DeviceList
        function onCountChanged() {
            if (DeviceList.count <= 1) {
                deviceMenu.close()
                if (TimelineModel.deviceFilter.length > 0)
                    TimelineModel.deviceFilter = ""
            }
        }
    }

    function dayKey(unixSecs) {
        if (!unixSecs || unixSecs <= 0)
            return ""
        return new Date(unixSecs * 1000).toDateString()
    }

    function timeOfDay(unixSecs) {
        return new Date(unixSecs * 1000).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
    }

    function iconForKind(kind) {
        switch (kind) {
        case "file": return Icons.folder
        case "clip": return Icons.clipboard
        case "link": return Icons.globe
        case "photo": return Icons.photo
        case "recording": return Icons.mic
        case "session": return Icons.mirror
        case "message": return Icons.messages
        default: return Icons.history
        }
    }

    function iconForRow(kind, title) {
        if (kind === "file") {
            const t = (title || "").toLowerCase()
            if (/\.(jpg|jpeg|png|webp|gif|bmp|heic|svg)$/.test(t)) return Icons.photo
            if (/\.(mp4|mkv|mov|webm|avi)$/.test(t)) return Icons.video
            if (/\.(mp3|m4a|wav|flac|ogg|opus|aac)$/.test(t)) return Icons.music
        }
        return iconForKind(kind)
    }

    PageColumn {
        id: headerCol
        visible: TimelineModel.hasAny
        spacing: 12
        Glides {}

        // Search bar + Clear all button
        Item {
            width: parent.width
            height: 40

            Rectangle {
                id: searchBox
                anchors.left: parent.left
                anchors.right: deviceDropdownBtn.visible ? deviceDropdownBtn.left : (clearBtn.visible ? clearBtn.left : parent.right)
                anchors.rightMargin: deviceDropdownBtn.visible || clearBtn.visible ? 10 : 0
                height: 40
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.pageFill(Theme.surfaceContainerHigh)
                border.width: searchInput.activeFocus ? 2 : 1
                border.color: searchInput.activeFocus ? Theme.primary : Theme.outlineVariant

                Icon {
                    id: searchIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    name: Icons.search
                    color: Theme.surfaceContentVariant
                }
                Field {
                    id: searchInput
                    anchors.left: searchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: clearSearchBtn.visible ? clearSearchBtn.left : parent.right
                    anchors.rightMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    text: TimelineModel.searchQuery
                    onTextEdited: TimelineModel.searchQuery = text
                    hint: qsTr("Search timeline…")
                    Accessible.name: qsTr("Search timeline")
                    Keys.onEscapePressed: (event) => {
                        event.accepted = text.length > 0
                        text = ""
                        TimelineModel.searchQuery = ""
                    }
                }
                IconButton {
                    id: clearSearchBtn
                    anchors.right: parent.right
                    anchors.rightMargin: 4
                    anchors.verticalCenter: parent.verticalCenter
                    width: 28; height: 28
                    visible: searchInput.text.length > 0
                    iconPath: Icons.close
                    label: qsTr("Clear search")
                    onClicked: {
                        searchInput.text = ""
                        TimelineModel.searchQuery = ""
                    }
                }
            }

            Rectangle {
                id: deviceDropdownBtn
                visible: DeviceList.count > 1
                anchors.right: clearBtn.visible ? clearBtn.left : parent.right
                anchors.rightMargin: clearBtn.visible ? 10 : 0
                anchors.verticalCenter: parent.verticalCenter
                height: 30
                readonly property real maxAllowedWidth: Math.max(110, headerCol.width * 0.3)
                width: Math.min(maxAllowedWidth, deviceBtnRow.implicitWidth + 22)
                function openMenu(fromKeyboard) {
                    const entries = [{ key: "", label: qsTr("All devices"), icon: Icons.phone, checked: TimelineModel.deviceFilter === "" }]
                    for (let row = 0; row < DeviceList.count; row++) {
                        const id = DeviceList.deviceIdAt(row)
                        const pc = ["desktop", "laptop", "server"].indexOf(String(DeviceList.roleAt(row, "kind"))) >= 0
                        entries.push({ key: id, label: DeviceList.deviceNameAt(row), icon: pc ? Icons.laptop : Icons.phone,
                                       checked: TimelineModel.deviceFilter === id })
                    }
                    deviceMenu.openAt(deviceDropdownBtn, LayoutMirroring.enabled ? width : 0, height + 6, entries, fromKeyboard)
                }
                radius: Theme.pill(height)
                activeFocusOnTab: true
                readonly property bool filtered: TimelineModel.deviceFilter.length > 0
                color: Theme.graphite
                    ? (filtered ? Theme.surfaceContent : "transparent")
                    : (filtered ? Theme.secondaryContainer : Theme.pageFill(Theme.surfaceContainerHigh))
                border.width: Theme.graphite || deviceMenu.opened ? 1 : 0
                border.color: deviceMenu.opened
                    ? Theme.primary
                    : (filtered ? Theme.surfaceContent : Theme.outlineVariant)
                Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

                Accessible.role: Accessible.ComboBox
                Accessible.name: qsTr("Device filter: %1").arg(page.selectedDeviceName)
                Accessible.onPressAction: openMenu(true)
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        openMenu(true)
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
                    visible: Theme.focusVisible(deviceDropdownBtn)
                }

                Row {
                    id: deviceBtnRow
                    anchors.centerIn: parent
                    spacing: 6
                    Icon {
                        anchors.verticalCenter: parent.verticalCenter
                        size: 16
                        name: Icons.phone
                        color: deviceBtnLabel.color
                    }
                    Txt {
                        id: deviceBtnLabel
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.min(implicitWidth, deviceDropdownBtn.maxAllowedWidth - 56)
                        elide: Text.ElideRight
                        role: "label"
                        verbatim: true
                        text: page.selectedDeviceName
                        color: Theme.graphite
                            ? (deviceDropdownBtn.filtered ? Theme.surface : Theme.surfaceContent)
                            : (deviceDropdownBtn.filtered ? Theme.secondaryContainerContent : Theme.surfaceContent)
                    }
                    Icon {
                        anchors.verticalCenter: parent.verticalCenter
                        size: 16
                        name: Icons.chevronDown
                        color: deviceBtnLabel.color
                    }
                }

                HoverHandler { cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: deviceDropdownBtn.openMenu(false) }
            }

            Button {
                id: clearBtn
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: TimelineModel.count > 0
                    && TimelineModel.searchQuery.length === 0
                    && TimelineModel.kindFilter.length === 0
                    && TimelineModel.deviceFilter.length === 0
                variant: "outline"
                size: "sm"
                iconPath: Icons.trash
                text: qsTr("Clear all")
                onClicked: page.confirmClearAll = true
            }
        }

        // What to show, on a second line where a language needs one.
        Item {
            width: parent.width
            height: kinds.height

            // The chips' own fills, under the mark of the one that's picked.
            Item { id: under }
            Marker {
                readonly property Chip chosen: {
                    for (let i = 0; i < kindChips.count; i++) {
                        const chip = kindChips.itemAt(i)
                        if (chip && chip.selected)
                            return chip
                    }
                    return null
                }
                at: chosen ? { key: chosen.modelData.key, x: chosen.x, y: chosen.y, width: chosen.width, height: chosen.height } : null
                radius: chosen ? chosen.radius : 0
                color: chosen ? chosen.selectedFill : "transparent"
                border.width: Theme.glass ? 0 : 1
                border.color: chosen ? chosen.selectedEdge : "transparent"
            }
            Flow {
                id: kinds
                objectName: "timelineKinds"
                width: parent.width
                spacing: 6

                Repeater {
                    id: kindChips
                    model: page.kindOptions
                    delegate: Chip {
                        required property var modelData
                        interactive: true
                        text: modelData.label
                        iconPath: modelData.icon
                        raised: true
                        plates: under
                        selected: TimelineModel.kindFilter === modelData.key
                        onClicked: TimelineModel.kindFilter = modelData.key
                    }
                }
            }
        }

        // Confirmation bar for Clear all
        Rectangle {
            width: parent.width
            height: confirmRow.height + 20
            visible: page.confirmClearAll && TimelineModel.count > 0
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.pageFill(Theme.surfaceContainerHigh)
            border.width: 1
            border.color: Theme.outlineVariant

            Item {
                id: confirmRow
                anchors.left: parent.left
                anchors.leftMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 28
                height: Math.max(confirmLabel.height, confirmBtns.height)

                Txt {
                    id: confirmLabel
                    anchors.left: parent.left
                    anchors.right: confirmBtns.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    text: qsTr("Clear timeline history? Saved files on disk are kept.")
                }
                Row {
                    id: confirmBtns
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 8
                    Button {
                        variant: "text"
                        size: "sm"
                        text: qsTr("Cancel")
                        onClicked: page.confirmClearAll = false
                    }
                    Button {
                        variant: "danger"
                        size: "sm"
                        iconPath: Icons.trash
                        text: qsTr("Clear timeline")
                        armAfterMs: 500
                        onClicked: {
                            page.confirmClearAll = false
                            TimelineModel.clearAll()
                        }
                    }
                }
            }
        }
    }

    // Empty state
    EmptyState {
        anchors.topMargin: TimelineModel.hasAny ? headerCol.y + headerCol.height : 0
        visible: TimelineModel.count === 0
        iconPath: Icons.history
        title: TimelineModel.hasAny
            ? qsTr("No matching items")
            : qsTr("No recent activity")
        body: TimelineModel.hasAny
            ? qsTr("Clear the search or filter.")
            : ""
    }

    // Paged timeline list
    ScrollRail { flick: listView }
    ListGlides { id: glides; view: listView }
    // Another search or filter, and older entries read at the end: those rows
    // are just there. They're looked up first, so it's said again as they come.
    property bool asked: false
    Connections {
        target: TimelineModel
        function onSearchQueryChanged() { page.asked = true }
        function onKindFilterChanged() { page.asked = true }
        function onDeviceFilterChanged() { page.asked = true }
        function onRowsAboutToBeInserted(parent, first, last) { page.fill(first >= TimelineModel.count) }
        function onRowsAboutToBeRemoved() { page.fill(false) }
    }
    function fill(atEnd) {
        if (!asked && !atEnd)
            return
        glides.refill()
        Qt.callLater(() => { page.asked = false })
    }
    ListView {
        id: listView
        anchors.top: headerCol.bottom
        anchors.topMargin: 12
        anchors.bottom: parent.bottom
        width: headerCol.width
        x: headerCol.x
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        reuseItems: true
        cacheBuffer: 640
        spacing: 8
        model: TimelineModel
        visible: TimelineModel.count > 0
        remove: RowLeaves { on: !glides.fresh }

        onContentYChanged: {
            if (TimelineModel.hasMore && contentHeight > height && contentY + height >= contentHeight - 260)
                TimelineModel.loadMore()
        }

        delegate: Column {
            id: rowRoot
            required property int index
            required property string entryId
            required property string kind
            required property string direction
            required property bool incoming
            required property string deviceId
            required property string deviceName
            required property real timestamp
            required property real prevTimestamp
            required property string title
            required property string subtitle
            required property real sizeBytes
            required property int durationSecs
            required property int itemCount
            required property string thumbUrl
            required property bool canOpen
            required property bool canShowInFolder
            required property bool canCopy
            required property bool canSendAgain
            required property string fullText

            readonly property bool showDay: index === 0 || page.dayKey(timestamp) !== page.dayKey(prevTimestamp)
            // A clip whose title shows only part of its text opens up to show all of it (#442).
            property bool expanded: false
            onEntryIdChanged: expanded = false
            // Closing, it's still seen until the card's edge is there.
            property bool textSeen: false
            function look() { textSeen = expanded || edge.running }
            onExpandedChanged: {
                if (expanded)
                    textSeen = true
                else
                    Qt.callLater(rowRoot.look)
            }
            readonly property Glide glide: Glide { item: rowRoot; moves: !glides.fresh }
            ListView.onAdd: if (!glides.fresh) glide.come(0, Theme.rowTravel)
            ListView.onPooled: glide.aside(index < 0)
            // Another entry's row now: what it was isn't where it comes from.
            ListView.onReused: {
                edge.shown()
                glide.anew()
            }

            width: listView.width
            spacing: 6

            Txt {
                visible: rowRoot.showDay
                topPadding: rowRoot.index === 0 ? 2 : 10
                bottomPadding: 2
                role: "label"
                muted: true
                text: rowRoot.showDay ? Format.day(rowRoot.timestamp * 1000) : ""
            }

            Item {
                id: itemCard
                width: parent.width
                height: head.height + (rowRoot.expanded && rowRoot.fullText.length > 0 ? fullTextView.height + 14 : 0)
                onHeightChanged: edge.follow()
                onVisibleChanged: edge.shown()

                // Its lower edge moves down over the whole text, and back up.
                HeightEdge {
                    id: edge
                    item: itemCard
                    onRunningChanged: if (!running) Qt.callLater(rowRoot.look)
                }
                Rectangle {
                    width: parent.width
                    height: edge.value
                    radius: Theme.radiusMd
                    color: Theme.cardColor
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.cardBorder
                }

                // The row itself; a clip's whole text opens up below it.
                Item {
                    id: head
                    width: parent.width
                    height: Math.max(62, textCol.implicitHeight + 24)
                }

                // Leading thumbnail or kind icon
                Item {
                    id: leading
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: head.verticalCenter
                    width: 40; height: 40

                    RoundedImage {
                        id: thumbImg
                        anchors.fill: parent
                        visible: rowRoot.thumbUrl.length > 0 && status === Image.Ready
                        radius: Theme.radiusSm
                        source: rowRoot.thumbUrl
                        sourceSize: Qt.size(80, 80)
                        fillMode: Image.PreserveAspectCrop
                    }

                    Rectangle {
                        anchors.fill: parent
                        visible: !thumbImg.visible
                        radius: Theme.radiusSm
                        color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
                        border.width: Theme.graphite ? 1 : 0
                        border.color: Theme.outlineVariant
                        Icon {
                            anchors.centerIn: parent
                            size: 20
                            name: page.iconForRow(rowRoot.kind, rowRoot.title)
                            color: Theme.primary
                        }
                    }
                }

                // Title & subtitle
                Column {
                    id: textCol
                    anchors.left: leading.right
                    anchors.leftMargin: 12
                    anchors.right: actionsRow.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: head.verticalCenter
                    spacing: 2

                    Row {
                        width: parent.width
                        spacing: 8
                        Txt {
                            width: Math.min(implicitWidth, parent.width - timeText.implicitWidth - 10)
                            role: "body"
                            weight: 600
                            elide: Text.ElideRight
                            text: rowRoot.title
                        }
                        Txt {
                            id: timeText
                            anchors.verticalCenter: parent.verticalCenter
                            role: "caption"
                            muted: true
                            text: page.timeOfDay(rowRoot.timestamp)
                        }
                    }

                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        elide: Text.ElideRight
                        text: rowRoot.subtitle
                    }
                }

                // Actions: Open / Show in folder / Copy / Send again / Remove
                Row {
                    id: actionsRow
                    anchors.right: parent.right
                    anchors.rightMargin: 12
                    anchors.verticalCenter: head.verticalCenter
                    spacing: 6

                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: rowRoot.canOpen
                        variant: "tonal"
                        size: "sm"
                        iconPath: rowRoot.kind === "link" ? Icons.openExternal : ""
                        text: qsTr("Open")
                        onClicked: TimelineModel.openEntry(rowRoot.entryId)
                    }
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: rowRoot.canShowInFolder
                        variant: "text"
                        size: "sm"
                        iconPath: Icons.folder
                        text: qsTr("Show in folder")
                        onClicked: TimelineModel.revealEntry(rowRoot.entryId)
                    }
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: rowRoot.canCopy
                        variant: rowRoot.canOpen ? "text" : "tonal"
                        size: "sm"
                        iconPath: Icons.copy
                        text: qsTr("Copy")
                        onClicked: TimelineModel.copyEntry(rowRoot.entryId)
                    }
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: rowRoot.canSendAgain
                        variant: "text"
                        size: "sm"
                        iconPath: Icons.send
                        text: qsTr("Send again")
                        onClicked: TimelineModel.sendAgain(rowRoot.entryId, "")
                    }
                    IconButton {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: rowRoot.fullText.length > 0
                        width: 30; height: 30
                        iconPath: rowRoot.expanded ? Icons.chevronUp : Icons.chevronDown
                        label: rowRoot.expanded ? qsTr("Show less") : qsTr("Show all")
                        onClicked: rowRoot.expanded = !rowRoot.expanded
                    }
                    IconButton {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 30; height: 30
                        iconPath: Icons.close
                        label: qsTr("Remove from timeline")
                        onClicked: TimelineModel.removeEntry(rowRoot.entryId)
                    }
                }

                // The clip's whole text, selectable so part of it can be copied.
                Item {
                    anchors.top: head.bottom
                    width: parent.width
                    height: Math.max(0, edge.value - head.height)
                    clip: edge.running
                    TextEdit {
                        id: fullTextView
                        visible: rowRoot.textSeen && rowRoot.fullText.length > 0
                        anchors.left: parent.left
                        anchors.leftMargin: 66
                        anchors.right: parent.right
                        anchors.rightMargin: 16
                        text: visible ? rowRoot.fullText : ""
                        readOnly: true
                        selectByMouse: true
                        wrapMode: TextEdit.Wrap
                        textFormat: TextEdit.PlainText
                        font.family: Theme.fontUi
                        font.variableAxes: Theme.fieldAxes
                        font.pixelSize: Theme.textPx(13)
                        renderType: Theme.textRenderType
                        color: Theme.surfaceContent
                        selectionColor: Theme.primary
                        selectedTextColor: Theme.primaryContent
                        HoverHandler { cursorShape: Qt.IBeamCursor }
                    }
                }
            }
        }

        footer: Item {
            width: listView.width
            height: TimelineModel.hasMore ? 56 : 24
            Button {
                anchors.centerIn: parent
                visible: TimelineModel.hasMore
                variant: "tonal"
                size: "sm"
                text: qsTr("Load more")
                onClicked: TimelineModel.loadMore()
            }
        }
    }

    // Which device's entries to show.
    ContextMenu {
        id: deviceMenu
        onChosen: (key) => TimelineModel.deviceFilter = key
    }
}
