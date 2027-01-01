// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Notifications: active phone notifications across paired phones, newest first,
// grouped by app with search, phone filter, inline reply, copy, and dismiss.
Item {
    id: page
    property bool active: true
    property string deviceId: ""
    property string deviceName: ""
    property string deviceFilter: ""
    property bool externalDeviceBar: false
    property bool confirmClearAll: false
    // Overridable in QML tests; uses the Rust NotificationList singleton in the app.
    property var notificationModel: NotificationList

    readonly property int visibleRowCount: NotificationList.visibleCount
    readonly property bool hasDismissible: NotificationList.hasDismissible
    onHasDismissibleChanged: if (!hasDismissible) confirmClearAll = false

    signal pairRequested

    visible: active

    // Lowercased like the model's own search, so both agree on what matches.
    readonly property string searchQuery: searchInput.text.trim().toLowerCase()
    readonly property bool hasActiveFilter: searchQuery.length > 0 || deviceFilter.length > 0
    readonly property bool hasAnyNotifications: NotificationList.count > 0

    readonly property string selectedDeviceName: {
        if (deviceFilter.length === 0)
            return qsTr("All phones")
        const row = DeviceList.count > 0 && DeviceList.revision >= 0 ? DeviceList.rowOf(deviceFilter) : -1
        return row >= 0 ? DeviceList.deviceNameAt(row) : ""
    }

    // Target device for capability checks when no notifications are showing.
    readonly property string statusDeviceId: {
        if (deviceFilter.length > 0)
            return deviceFilter
        if (deviceId.length > 0)
            return deviceId
        return DeviceList.count > 0 && DeviceList.revision >= 0 ? DeviceList.deviceIdAt(0) : ""
    }

    readonly property var notificationsFeature: {
        if (AppController.capsRevision < 0 || statusDeviceId.length === 0)
            return ({})
        return AppController.featureState(statusDeviceId, "notifications.mirror") || ({})
    }

    // Paired, and none of the phones looked at is connected.
    readonly property bool phoneOffline: {
        if (DeviceList.count === 0 || DeviceList.revision < 0)
            return false
        for (let i = 0; i < DeviceList.count; i++) {
            if ((page.deviceFilter.length === 0 || DeviceList.deviceIdAt(i) === page.deviceFilter) && DeviceList.roleAt(i, "online"))
                return false
        }
        return true
    }
    // An iPhone's come with limits.
    readonly property bool notificationsAvailable: notificationsFeature.state === "available" || notificationsFeature.state === "partial"
    readonly property bool needsBluetooth: Iphone.needsBluetooth(notificationsFeature)
    readonly property bool needsNotificationAccess: notificationsFeature.state === "locked"
        && notificationsFeature.action === "grantPermission"
        && notificationsFeature.target === "notification_access"
    readonly property bool notificationsToggleOff: notificationsFeature.state === "locked"
        && notificationsFeature.action === "enableToggle"

    function canOpenAppFor(devId, app) {
        if (!app || app.length === 0 || !devId || devId.length === 0 || AppController.capsRevision < 0)
            return false
        const st = AppController.featureState(devId, "mirroring.app_windows")
        return Boolean(st && st.state === "available")
    }

    function focusItemAndReveal(target) {
        if (!target)
            return
        target.forceActiveFocus(Qt.TabFocusReason)
        notificationList.positionViewAtIndex(target.index, ListView.Contain)
    }

    // Replies being written, by "<device>|<key>": a row scrolled far away is
    // let go of, and gets its text back when it's made again.
    property var replyDrafts: ({})

    function moveFocus(index, delta) {
        const next = Math.max(0, Math.min(visibleRowCount - 1, index + delta))
        // In view first: a row further away isn't made yet.
        notificationList.positionViewAtIndex(next, ListView.Contain)
        focusItemAndReveal(notificationList.itemAt(next))
    }

    function focusAfterDismiss(index) {
        // Resolve the neighbour before the model removes the current row.
        const target = notificationList.itemAt(index + 1) || notificationList.itemAt(index - 1)
        if (target)
            Qt.callLater(() => focusItemAndReveal(target))
        else
            searchInput.forceActiveFocus(Qt.TabFocusReason)
    }

    function openGuidance() {
        AppController.currentPage = "guide"
        AppController.openGuideDoc("notifications")
    }

    // The tray menu's Clear phone notifications (#1885): the same question as the
    // button here, about every phone.
    readonly property bool clearAsked: page.active && AppController.clearNotificationsAsked
    onClearAskedChanged: if (clearAsked) Qt.callLater(page.askToClearAll)
    Component.onCompleted: {
        if (clearAsked)
            Qt.callLater(page.askToClearAll)
        if (replyAsked.length > 0)
            Qt.callLater(page.openAskedReply)
    }

    function askToClearAll() {
        if (!page.clearAsked)
            return
        AppController.clearNotificationsAsked = false
        page.deviceFilter = ""
        searchInput.text = ""
        page.confirmClearAll = page.hasDismissible
        if (page.confirmClearAll)
            Qt.callLater(() => cancelClearButton.forceActiveFocus(Qt.TabFocusReason))
    }

    // Reply in a desktop widget: that notification, with its reply field ready.
    readonly property string replyAsked: page.active ? AppController.replyAsked : ""
    onReplyAskedChanged: if (replyAsked.length > 0) Qt.callLater(page.openAskedReply)

    function openAskedReply() {
        if (page.replyAsked.length === 0)
            return
        const at = page.replyAsked.indexOf("|")
        replyOpens.device = page.replyAsked.slice(0, at)
        replyOpens.key = page.replyAsked.slice(at + 1)
        replyOpens.looks = 0
        AppController.replyAsked = ""
        page.deviceFilter = ""
        searchInput.text = ""
        replyOpens.restart()
    }

    // The list comes back whole a moment after its filters go. One that's gone
    // from the phone by now isn't waited for long.
    Timer {
        id: replyOpens
        property string device: ""
        property string key: ""
        property int looks: 0
        interval: 50
        onTriggered: {
            const row = NotificationList.rowOf(device, key)
            if (row >= 0)
                notificationList.positionViewAtIndex(row, ListView.Contain)
            const item = row >= 0 ? notificationList.itemAt(row) : null
            if (item)
                item.focusReply()
            else if (++looks < 20)
                restart()
        }
    }

    onDeviceFilterChanged: {
        confirmClearAll = false
        rowGlides.refill()
    }
    onSearchQueryChanged: {
        confirmClearAll = false
        rowGlides.refill()
    }

    Binding {
        target: NotificationList
        property: "deviceFilter"
        value: page.deviceFilter
    }

    Connections {
        target: DeviceList
        function onCountChanged() {
            if (DeviceList.count <= 1 && page.deviceFilter.length > 0)
                page.deviceFilter = ""
            else if (page.deviceFilter.length > 0 && DeviceList.rowOf(page.deviceFilter) < 0)
                page.deviceFilter = ""
        }
    }

    // Keep the same rows during page switches, including replies in progress.
    Binding {
        target: NotificationList
        property: "search"
        value: page.searchQuery
    }

    Shortcut {
        sequences: [StandardKey.Find]
        enabled: page.active && searchBox.visible
        onActivated: searchInput.forceActiveFocus()
    }
    Shortcut {
        sequence: "Esc"
        enabled: page.active && !appSheet.opened && !imagePreviewSheet.opened
            && !ModalStack.top(page.Window.window) && (page.confirmClearAll || searchInput.text.length > 0)
        onActivated: {
            if (page.confirmClearAll)
                page.confirmClearAll = false
            else if (searchInput.text.length > 0)
                searchInput.text = ""
        }
    }

    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized

    Timer {
        id: feedClock
        property int minutes: 0
        interval: 60000
        repeat: true
        running: page.active && page.windowShown && page.visibleRowCount > 0
        onRunningChanged: if (running) minutes++
        onTriggered: minutes++
    }

    // ---- Top header, search, phone filter, confirmation, and undo ----
    PageColumn {
        id: headerCol
        spacing: 12
        Glides {}

        // Search, then the page actions. The title bar names the page.
        Item {
            width: parent.width
            height: Math.max(40, headerActions.implicitHeight)
            // The children's own conditions, not their `visible`, which follows this row's.
            visible: DeviceList.count > 0 || page.hasAnyNotifications || searchInput.text.length > 0

            Row {
                id: headerActions
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8

                Button {
                    id: pauseButton
                    objectName: "pauseButton"
                    visible: DeviceList.count > 0 || page.hasAnyNotifications
                    variant: AppController.notificationsPaused ? "tonal" : "text"
                    size: "sm"
                    iconPath: Icons.bell
                    text: AppController.notificationsPaused ? qsTr("Resume pop-ups") : qsTr("Pause pop-ups")
                    Accessible.name: text
                    onClicked: AppController.toggleNotificationsPaused()
                }

                Button {
                    id: clearAllButton
                    objectName: "clearAllButton"
                    // Clear all ignores the search, so it waits until the search is cleared.
                    visible: page.hasDismissible && page.searchQuery.length === 0
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.close
                    text: qsTr("Clear all")
                    Accessible.name: qsTr("Clear all notifications")
                    onClicked: page.confirmClearAll = true
                }
            }

            Rectangle {
                id: searchBox
                anchors.left: parent.left
                anchors.right: headerActions.left
                anchors.rightMargin: headerActions.width > 0 ? 12 : 0
                anchors.verticalCenter: parent.verticalCenter
                height: 40
                visible: page.hasAnyNotifications || searchInput.text.length > 0
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.surfaceContainerHigh))
                border.width: searchInput.activeFocus ? 2 : 1
                border.color: searchInput.activeFocus ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)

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
                    objectName: "searchInput"
                    anchors.left: searchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: clearSearchBtn.visible ? clearSearchBtn.left : parent.right
                    anchors.rightMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    Accessible.role: Accessible.EditableText
                    Accessible.name: qsTr("Search notifications")
                    Keys.onEscapePressed: (event) => {
                        event.accepted = text.length > 0
                        text = ""
                    }
                }
                Txt {
                    anchors.left: searchInput.left
                    anchors.verticalCenter: parent.verticalCenter
                    visible: Theme.hintShown(searchInput)
                    role: "body"
                    muted: true
                    text: qsTr("Search notifications")
                }
                IconButton {
                    id: clearSearchBtn
                    objectName: "clearSearchButton"
                    anchors.right: parent.right
                    anchors.rightMargin: 4
                    anchors.verticalCenter: parent.verticalCenter
                    width: 28; height: 28
                    visible: searchInput.text.length > 0
                    iconPath: Icons.close
                    label: qsTr("Clear search")
                    onClicked: searchInput.text = ""
                }
            }
        }

        // Phone filter chips when more than one device is paired (unless hosted in the shell bar).
        Flow {
            id: phoneFilterRow
            objectName: "phoneFilterRow"
            width: parent.width
            spacing: 8
            visible: !page.externalDeviceBar && DeviceList.count > 1

            Chip {
                objectName: "allPhonesChip"
                interactive: true
                text: qsTr("All phones")
                raised: true
                selected: page.deviceFilter === ""
                onClicked: page.deviceFilter = ""
            }

            Repeater {
                model: DeviceList.count > 1 ? DeviceList : null
                delegate: Chip {
                    required property string deviceId
                    required property string name
                    required property string kind
                    interactive: true
                    text: name
                    iconPath: kind === "tablet" || kind === "phone" ? Icons.phone : Icons.laptop
                    raised: true
                    verbatim: true
                    selected: page.deviceFilter === deviceId
                    onClicked: page.deviceFilter = deviceId
                }
            }
        }

        // Short confirmation bar for Clear all
        Rectangle {
            id: confirmClearBar
            objectName: "confirmClearBar"
            width: parent.width
            height: confirmRow.height + 20
            visible: page.confirmClearAll && page.hasDismissible && page.searchQuery.length === 0
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.surfaceContainerHigh))
            border.width: 1
            border.color: Theme.glass ? Theme.cardBorder : Theme.outlineVariant

            Item {
                id: confirmRow
                anchors.left: parent.left
                anchors.leftMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 28
                height: Math.max(confirmLabel.implicitHeight, confirmBtns.implicitHeight)

                Txt {
                    id: confirmLabel
                    anchors.left: parent.left
                    anchors.right: confirmBtns.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    text: page.deviceFilter.length > 0
                        ? qsTr("Clear all notifications from %1? They will also be cleared on the phone.").arg(page.selectedDeviceName)
                        : (DeviceList.count > 1
                            ? qsTr("Clear all notifications? They will also be cleared on your phones.")
                            : qsTr("Clear all notifications? They will also be cleared on your phone."))
                }
                Row {
                    id: confirmBtns
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 8
                    Button {
                        id: cancelClearButton
                        objectName: "cancelClearButton"
                        variant: "text"
                        size: "sm"
                        text: qsTr("Cancel")
                        Accessible.name: qsTr("Cancel clearing notifications")
                        onClicked: page.confirmClearAll = false
                    }
                    Button {
                        id: confirmClearButton
                        objectName: "confirmClearButton"
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.close
                        text: qsTr("Clear all")
                        Accessible.name: qsTr("Confirm clear all notifications")
                        onClicked: {
                            page.confirmClearAll = false
                            NotificationList.dismissAll(page.deviceFilter)
                        }
                    }
                }
            }
        }

        NotificationUndoBar {
            width: parent.width
        }

        // Desktop notifications off notice
        Rectangle {
            width: parent.width
            height: toastsOffRow.height + 20
            visible: !Appearance.toastsEnabled && page.notificationsAvailable
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.surfaceContainerHigh))
            border.width: Theme.graphite || Theme.glass ? 1 : 0
            border.color: Theme.glass ? Theme.cardBorder : Theme.outlineVariant
            Row {
                id: toastsOffRow
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 24
                spacing: 12
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: Theme.iconLg
                    name: Icons.bell
                    color: Theme.surfaceContentVariant
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 36 - (turnOnToastsBtn.visible ? turnOnToastsBtn.width + 24 : 0)
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    text: Qt.platform.os === "windows"
                        ? qsTr("Windows notifications are off.")
                        : qsTr("Desktop notifications are off. Turn them on in your system's notification settings.")
                }
                Button {
                    id: turnOnToastsBtn
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Turn on")
                    Accessible.name: Qt.platform.os === "osx"
                        ? qsTr("Open the Mac's notification settings")
                        : qsTr("Turn on Windows notifications")
                    visible: Qt.platform.os === "windows" || Qt.platform.os === "osx"
                    onClicked: Qt.openUrlExternally(Qt.platform.os === "osx"
                        ? "x-apple.systempreferences:com.apple.Notifications-Settings.extension"
                        : "ms-settings:notifications")
                }
            }
        }
    }

    // ---- Empty state ----
    Item {
        anchors.top: headerCol.bottom
        anchors.topMargin: 12
        anchors.bottom: parent.bottom
        width: parent.width
        visible: page.visibleRowCount === 0

        EmptyState {
            id: emptyState
            objectName: "emptyState"
            iconPath: Icons.bell
            readonly property bool notHere: !page.hasAnyNotifications && Iphone.out(page.notificationsFeature)
            title: page.hasAnyNotifications && page.hasActiveFilter
                ? qsTr("No matching notifications")
                : notHere ? Iphone.title(page.notificationsFeature)
                : page.needsBluetooth ? qsTr("Your iPhone's notifications, here too")
                : page.needsNotificationAccess
                    ? qsTr("Notification access is off")
                    : page.notificationsToggleOff
                        ? qsTr("Notifications are turned off")
                        : qsTr("No notifications yet")
            body: page.hasAnyNotifications && page.hasActiveFilter
                ? ""
                : notHere ? qsTr("NectarLink can't show an iPhone's notifications on this PC yet.")
                : DeviceList.count === 0
                    ? qsTr("Pair a phone to see them here.")
                    : page.needsBluetooth
                        ? qsTr("They come over Bluetooth, with no app open on the iPhone. This is a preview.")
                    : page.needsNotificationAccess
                        ? qsTr("Turn on Notification access in NectarLink on your phone.")
                        : page.notificationsToggleOff
                            ? qsTr("Turn on Notifications for this phone in Settings.")
                            : page.notificationsAvailable
                                ? ""
                                : qsTr("Connect your phone to see them here.")
            offline: !page.hasAnyNotifications && !notHere && !Iphone.asleep(page.statusDeviceId) && !page.needsBluetooth && !page.notificationsAvailable && page.phoneOffline

            LockChip {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: !page.hasAnyNotifications && !emptyState.notHere && DeviceList.count > 0 && label.length > 0
                maxWidth: 360
                feature: page.notificationsFeature
                deviceId: page.statusDeviceId
            }

            Button {
                id: clearFiltersButton
                objectName: "clearFiltersButton"
                anchors.horizontalCenter: parent.horizontalCenter
                visible: page.hasAnyNotifications && page.hasActiveFilter
                variant: "tonal"
                size: "sm"
                text: qsTr("Clear filters")
                Accessible.name: qsTr("Clear search and phone filters")
                onClicked: {
                    searchInput.text = ""
                    page.deviceFilter = ""
                }
            }

            Button {
                id: pairPhoneButton
                objectName: "pairPhoneButton"
                anchors.horizontalCenter: parent.horizontalCenter
                visible: !page.hasAnyNotifications && DeviceList.count === 0
                size: "sm"
                iconPath: Icons.plus
                text: qsTr("Pair a phone")
                Accessible.name: qsTr("Pair a phone")
                onClicked: page.pairRequested()
            }

            Button {
                id: guidanceButton
                objectName: "guidanceButton"
                anchors.horizontalCenter: parent.horizontalCenter
                visible: !page.hasAnyNotifications && page.needsNotificationAccess
                variant: "tonal"
                size: "sm"
                iconPath: Icons.book
                text: qsTr("How to turn on")
                Accessible.name: qsTr("Open notification access guide")
                onClicked: page.openGuidance()
            }

            Button {
                id: deviceSettingsButton
                objectName: "deviceSettingsButton"
                anchors.horizontalCenter: parent.horizontalCenter
                visible: !page.hasAnyNotifications && page.notificationsToggleOff
                variant: "tonal"
                size: "sm"
                iconPath: Icons.settings
                text: qsTr("Open device settings")
                Accessible.name: qsTr("Open device settings")
                onClicked: AppController.triggerHighlight("settings:notifications")
            }
        }
    }

    // ---- Notifications list ----
    // Only the rows in view are made: a phone can hold a thousand.
    ScrollRail { flick: notificationList }
    ListGlides { id: rowGlides; objectName: "rowGlides"; view: notificationList }
    // The last ones are seen going too.
    onVisibleRowCountChanged: {
        if (visibleRowCount > 0 || !notificationList.shown || rowGlides.fresh) {
            lastLeaves.stop()
            cardLeaves.stop()
            card.opacity = 1
            notificationList.shown = visibleRowCount > 0
        } else {
            lastLeaves.restart()
            cardLeaves.restart()
        }
    }
    NumberAnimation {
        id: cardLeaves
        target: card
        property: "opacity"
        to: 0
        duration: Theme.leaveTime
        easing.type: Easing.InQuad
    }
    Timer {
        id: lastLeaves
        interval: Theme.leaveTime
        onTriggered: notificationList.shown = page.visibleRowCount > 0
    }
    ListView {
        id: notificationList
        objectName: "notificationsRepeater"
        anchors.top: headerCol.bottom
        anchors.topMargin: 12
        anchors.bottom: parent.bottom
        width: headerCol.width
        x: headerCol.x
        boundsBehavior: Flickable.StopAtBounds
        // On their way down from under what opens above, they uncover it.
        clip: !(rowGlides.offset < 0 && atYBeginning)
        property bool shown: false
        Component.onCompleted: shown = page.visibleRowCount > 0
        visible: shown
        // Going, they take no more clicks from what's under them.
        enabled: page.visibleRowCount > 0
        spacing: 4
        cacheBuffer: 800
        model: page.notificationModel
        Accessible.role: Accessible.List
        Accessible.name: qsTr("Notifications")

        // The row at `index`, made now if it's near; null when it's far off.
        function itemAt(index) {
            forceLayout()
            return itemAtIndex(index)
        }

        header: Item { width: 1; height: 8 }
        footer: Item { width: 1; height: 8 + Theme.contentPadding }

        // The card the rows sit on, scrolling with them.
        Card {
            id: card
            objectName: "listCard"
            parent: notificationList.contentItem
            z: -1
            y: notificationList.originY
            width: notificationList.width
            height: Math.max(0, notificationList.contentHeight - Theme.contentPadding)
            grows: !rowGlides.fresh
            transform: Translate { y: rowGlides.offset }
        }

        remove: RowLeaves { on: !rowGlides.fresh }

        delegate: NotificationItem {
            id: row
            required property int index
            readonly property Glide glide: Glide { item: row; moves: !rowGlides.fresh }
            // A group that opens has the rest of it come one after the other.
            ListView.onAdd: if (!rowGlides.fresh) glide.come(0, Theme.rowTravel, isGroupChild ? Theme.stagger(groupIndex - 1) : 0)
            readonly property string draftKey: deviceId + "|" + key
            x: 8
            width: ListView.view ? ListView.view.width - 16 : 0
            clock: feedClock.minutes
            showDeviceName: DeviceList.count > 1
            listNavigation: true
            canOpenApp: page.canOpenAppFor(deviceId, app)
            onOpenAppRequested: Mirror.startAppFromNotification(deviceId, app, appName.length > 0 ? appName : app, key)
            onOptionsRequested: appSheet.openFor(app, appName, title, text)
            onImageClicked: (image) => imagePreviewSheet.openFor(image, title.length > 0 ? title : appName)
            onNavigateRequested: (delta) => page.moveFocus(index, delta)
            onDismissedByKey: page.focusAfterDismiss(index)
            // A reply being written is noted at each letter: a row that moves up is made
            // anew while the old one is still on its way out.
            property bool notesReply: false
            function noteReply() {
                if (!notesReply)
                    return
                if (replying)
                    page.replyDrafts[draftKey] = { text: replyText, title: replyTitle }
                else
                    delete page.replyDrafts[draftKey]
            }
            onReplyTextChanged: noteReply()
            onReplyingChanged: noteReply()
            Component.onCompleted: {
                const draft = page.replyDrafts[draftKey]
                if (draft !== undefined) {
                    replyTitle = draft.title
                    replying = true
                    replyText = draft.text
                    replyChanged = title !== draft.title
                }
                notesReply = true
            }
        }
    }

    NotificationAppSheet { id: appSheet }
    NotificationImageSheet { id: imagePreviewSheet; objectName: "notificationImageSheet" }
}
