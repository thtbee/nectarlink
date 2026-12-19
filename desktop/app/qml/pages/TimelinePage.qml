// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Timeline: searchable, paged local history of everything that moved between
// this PC and paired devices (files, folders, clips, links, saved photos,
// voice recordings, and screen mirroring / webcam sessions).
Item {
    id: page
    property bool active: true
    property bool confirmClearAll: false
    property bool deviceMenuOpen: false

    onActiveChanged: if (!active) deviceMenuOpen = false

    visible: active

    // Unloaded a while after it's left (PageHost): the search and filters
    // live in TimelineModel, and the host puts the list's scroll back.
    readonly property var scrollViews: [listView]

    Binding {
        target: TimelineModel
        property: "pageActive"
        value: page.active
    }

    Shortcut {
        sequence: "Esc"
        enabled: page.active && !ModalStack.top(page.Window.window) && (page.deviceMenuOpen || page.confirmClearAll)
        onActivated: {
            if (page.deviceMenuOpen)
                page.deviceMenuOpen = false
            else if (page.confirmClearAll)
                page.confirmClearAll = false
        }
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
                page.deviceMenuOpen = false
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
                page.deviceMenuOpen = false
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

    function dayLabel(unixSecs) {
        const date = new Date(unixSecs * 1000)
        const today = new Date()
        const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1)
        if (date.toDateString() === today.toDateString())
            return qsTr("Today")
        if (date.toDateString() === yesterday.toDateString())
            return qsTr("Yesterday")
        const locale = Qt.locale()
        if (date.getFullYear() !== today.getFullYear())
            return date.toLocaleDateString(locale, Locale.LongFormat)
        const pattern = locale.dateFormat(Locale.LongFormat)
            .replace(/\s*yyyy\s*(?:'年'|年)\s*|[,\s]+yyyy\b|\byyyy[,\s]+/g, "")
        return date.toLocaleDateString(locale, pattern)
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

    Column {
        id: headerCol
        visible: TimelineModel.hasAny
        width: Math.min(860, parent.width - Theme.contentPadding * 2)
        x: Math.max(Theme.contentPadding, (parent.width - width) / 2)
        y: Theme.contentPadding
        spacing: 12

        // Search bar + Clear all button
        Item {
            width: parent.width
            height: 40

            Rectangle {
                id: searchBox
                anchors.left: parent.left
                anchors.right: clearBtn.visible ? clearBtn.left : parent.right
                anchors.rightMargin: clearBtn.visible ? 10 : 0
                height: 40
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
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
                TextInput {
                    id: searchInput
                    anchors.left: searchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: clearSearchBtn.visible ? clearSearchBtn.left : parent.right
                    anchors.rightMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    clip: true
                    text: TimelineModel.searchQuery
                    onTextEdited: TimelineModel.searchQuery = text
                    Accessible.name: qsTr("Search timeline")
                    Keys.onEscapePressed: (event) => {
                        event.accepted = text.length > 0
                        text = ""
                        TimelineModel.searchQuery = ""
                    }
                }
                Txt {
                    anchors.left: searchInput.left
                    anchors.verticalCenter: parent.verticalCenter
                    visible: Theme.hintShown(searchInput)
                    role: "body"
                    muted: true
                    text: qsTr("Search timeline…")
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

        // Single-line filter bar: kind chips on the left, compact device dropdown on the right
        Item {
            id: filterBar
            width: parent.width
            height: 30

            Row {
                id: kindRow
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6

                Repeater {
                    model: page.kindOptions
                    delegate: Chip {
                        required property var modelData
                        interactive: true
                        text: modelData.label
                        iconPath: modelData.icon
                        selected: TimelineModel.kindFilter === modelData.key
                        onClicked: {
                            page.deviceMenuOpen = false
                            TimelineModel.kindFilter = modelData.key
                        }
                    }
                }
            }

            Rectangle {
                id: deviceDropdownBtn
                visible: DeviceList.count > 1
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                height: 30
                readonly property real maxAllowedWidth: Math.max(110, filterBar.width - kindRow.width - 12)
                width: Math.min(maxAllowedWidth, deviceBtnRow.implicitWidth + 22)
                radius: Theme.pill(height)
                activeFocusOnTab: true
                readonly property bool filtered: TimelineModel.deviceFilter.length > 0
                color: Theme.graphite
                    ? (filtered ? Theme.surfaceContent : "transparent")
                    : (filtered ? Theme.secondaryContainer : Theme.surfaceContainerHigh)
                border.width: Theme.graphite || page.deviceMenuOpen ? 1 : 0
                border.color: page.deviceMenuOpen
                    ? Theme.primary
                    : (filtered ? Theme.surfaceContent : Theme.outlineVariant)
                Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

                Accessible.role: Accessible.ComboBox
                Accessible.name: qsTr("Device filter: %1").arg(page.selectedDeviceName)
                Accessible.onPressAction: page.deviceMenuOpen = !page.deviceMenuOpen
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        page.deviceMenuOpen = !page.deviceMenuOpen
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
                TapHandler { onTapped: page.deviceMenuOpen = !page.deviceMenuOpen }
            }
        }

        // Confirmation bar for Clear all
        Rectangle {
            width: parent.width
            height: confirmRow.height + 20
            visible: page.confirmClearAll && TimelineModel.count > 0
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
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
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.trash
                        text: qsTr("Clear timeline")
                        onClicked: {
                            page.confirmClearAll = false
                            page.deviceMenuOpen = false
                            TimelineModel.clearAll()
                        }
                    }
                }
            }
        }
    }

    // Empty state
    Column {
        anchors.centerIn: parent
        anchors.verticalCenterOffset: TimelineModel.hasAny ? 30 : 0
        width: Math.min(420, parent.width - 48)
        spacing: 10
        visible: TimelineModel.count === 0

        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 48; height: 48; radius: 24
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            Icon {
                anchors.centerIn: parent
                size: 24
                name: Icons.history
                color: Theme.surfaceContentVariant
            }
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "title"
            text: TimelineModel.hasAny
                  ? qsTr("No matching items")
                  : qsTr("No recent activity")
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: TimelineModel.hasAny
                  ? qsTr("Clear the search or filter.")
                  : qsTr("Shared files, clips, links, and photos appear here.")
        }
    }

    // Paged timeline list
    ScrollRail { flick: listView }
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

            width: listView.width
            spacing: 6

            Txt {
                visible: rowRoot.showDay
                topPadding: rowRoot.index === 0 ? 2 : 10
                bottomPadding: 2
                role: "label"
                muted: true
                text: rowRoot.showDay ? page.dayLabel(rowRoot.timestamp) : ""
            }

            Rectangle {
                id: itemCard
                width: parent.width
                height: head.height + (fullTextView.visible ? fullTextView.height + 14 : 0)
                radius: Theme.radiusMd
                color: Theme.cardColor
                border.width: Theme.graphite ? 1 : 0
                border.color: Theme.cardBorder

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
                TextEdit {
                    id: fullTextView
                    visible: rowRoot.expanded && rowRoot.fullText.length > 0
                    anchors.top: head.bottom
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

    // Device filter dropdown menu overlay
    Item {
        id: deviceMenuBackdrop
        anchors.fill: parent
        z: 49
        visible: page.deviceMenuOpen && TimelineModel.hasAny && DeviceList.count > 1
        TapHandler { onTapped: page.deviceMenuOpen = false }
    }

    Rectangle {
        id: deviceMenuCard
        z: 50
        visible: page.deviceMenuOpen && TimelineModel.hasAny && DeviceList.count > 1
        width: Math.max(deviceDropdownBtn.width, 200)
        height: deviceMenuCol.height + 10
        // Under the device button, at the header's end (its left end in a
        // right-to-left language).
        x: LayoutMirroring.enabled ? headerCol.x : headerCol.x + headerCol.width - width
        y: headerCol.y + filterBar.y + filterBar.height + 6
        radius: Theme.radiusMd
        color: Theme.graphite ? Theme.surface : Theme.surfaceContainerHighest
        border.width: 1
        border.color: Theme.outlineVariant

        Column {
            id: deviceMenuCol
            anchors.left: parent.left
            anchors.leftMargin: 5
            y: 5
            width: parent.width - 10
            spacing: 2

            Rectangle {
                id: allDevItem
                width: parent.width
                height: 32
                radius: Theme.radiusSm
                activeFocusOnTab: true
                color: allDevHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                border.width: Theme.focusVisible(allDevItem) ? 2 : 0
                border.color: Theme.primary
                Accessible.role: Accessible.MenuItem
                Accessible.name: qsTr("All devices")
                Accessible.onPressAction: {
                    TimelineModel.deviceFilter = ""
                    page.deviceMenuOpen = false
                }
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        TimelineModel.deviceFilter = ""
                        page.deviceMenuOpen = false
                        event.accepted = true
                    }
                }

                Row {
                    anchors.left: parent.left
                    anchors.leftMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 8
                    Icon {
                        anchors.verticalCenter: parent.verticalCenter
                        size: 16
                        name: Icons.phone
                        color: TimelineModel.deviceFilter === "" ? Theme.primary : Theme.surfaceContentVariant
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: deviceMenuCol.width - 56
                        elide: Text.ElideRight
                        role: "bodySmall"
                        weight: TimelineModel.deviceFilter === "" ? 600 : 400
                        text: qsTr("All devices")
                    }
                }
                Icon {
                    visible: TimelineModel.deviceFilter === ""
                    anchors.right: parent.right
                    anchors.rightMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    size: 16
                    name: Icons.check
                    color: Theme.primary
                }
                HoverHandler { id: allDevHover; cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    onTapped: {
                        TimelineModel.deviceFilter = ""
                        page.deviceMenuOpen = false
                    }
                }
            }

            Repeater {
                model: DeviceList.count > 1 ? DeviceList : null
                delegate: Rectangle {
                    id: devOptItem
                    required property string deviceId
                    required property string name
                    required property string kind
                    readonly property bool isCurrent: TimelineModel.deviceFilter === deviceId
                    width: deviceMenuCol.width
                    height: 32
                    radius: Theme.radiusSm
                    activeFocusOnTab: true
                    color: devOptHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                    border.width: Theme.focusVisible(devOptItem) ? 2 : 0
                    border.color: Theme.primary
                    Accessible.role: Accessible.MenuItem
                    Accessible.name: name
                    Accessible.onPressAction: {
                        TimelineModel.deviceFilter = deviceId
                        page.deviceMenuOpen = false
                    }
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            TimelineModel.deviceFilter = deviceId
                            page.deviceMenuOpen = false
                            event.accepted = true
                        }
                    }

                    Row {
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 8
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: 16
                            name: kind === "desktop" || kind === "laptop" || kind === "server" ? Icons.laptop : Icons.phone
                            color: isCurrent ? Theme.primary : Theme.surfaceContentVariant
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: deviceMenuCol.width - 56
                            elide: Text.ElideRight
                            role: "bodySmall"
                            weight: isCurrent ? 600 : 400
                            text: name
                        }
                    }
                    Icon {
                        visible: isCurrent
                        anchors.right: parent.right
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        size: 16
                        name: Icons.check
                        color: Theme.primary
                    }
                    HoverHandler { id: devOptHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler {
                        onTapped: {
                            TimelineModel.deviceFilter = deviceId
                            page.deviceMenuOpen = false
                        }
                    }
                }
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: 10
        radius: Theme.radiusLg
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: opacity > 0
        opacity: AppController.highlightTarget === "timeline:main" ? 1.0 : 0.0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    }
}
