// SPDX-License-Identifier: GPL-3.0-or-later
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

    property int visibleRowCount: 0
    property bool hasDismissible: false

    signal pairRequested

    visible: active

    // Lowercased like the model's own search, so both agree on what matches.
    readonly property string searchQuery: searchInput.text.trim().toLowerCase()
    readonly property bool hasActiveFilter: searchQuery.length > 0 || deviceFilter.length > 0
    readonly property bool hasAnyNotifications: NotificationList.count > 0 || listRepeater.count > 0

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

    readonly property bool notificationsAvailable: notificationsFeature.state === "available"
    readonly property bool needsNotificationAccess: notificationsFeature.state === "locked"
        && notificationsFeature.action === "grantPermission"
        && notificationsFeature.target === "notification_access"
    readonly property bool notificationsToggleOff: notificationsFeature.state === "locked"
        && notificationsFeature.action === "enableToggle"

    // The model does the search itself (see the Binding below), so matches
    // inside collapsed groups show as their own rows. This repeats the check
    // for models that don't search.
    function matchesNotification(devId, devName, appName, title, text, sub) {
        if (deviceFilter.length > 0 && devId !== deviceFilter)
            return false
        if (searchQuery.length === 0)
            return true
        const hay = [appName, title, text, sub, devName]
            .filter(s => s && s.length > 0)
            .join(" ")
            .toLowerCase()
        return hay.indexOf(searchQuery) >= 0
    }

    function canOpenAppFor(devId, app) {
        if (!app || app.length === 0 || !devId || devId.length === 0 || AppController.capsRevision < 0)
            return false
        const st = AppController.featureState(devId, "mirroring.app_windows")
        return Boolean(st && st.state === "available")
    }

    function recountVisible() {
        let rows = 0
        let dismissible = false
        for (let i = 0; i < listRepeater.count; i++) {
            const it = listRepeater.itemAt(i)
            if (!it || !it.matchesFilter)
                continue
            rows += 1
            if (it.canDismiss)
                dismissible = true
        }
        visibleRowCount = rows
        hasDismissible = dismissible
        if (!dismissible && confirmClearAll)
            confirmClearAll = false
    }

    function visibleNotificationItems() {
        const items = []
        for (let i = 0; i < listRepeater.count; i++) {
            const it = listRepeater.itemAt(i)
            if (it && it.matchesFilter)
                items.push(it)
        }
        return items
    }

    function focusItemAndReveal(target) {
        if (!target)
            return
        target.forceActiveFocus(Qt.TabFocusReason)
        const pos = target.mapToItem(pageFlick.contentItem, 0, 0)
        if (pos.y < pageFlick.contentY) {
            pageFlick.contentY = Math.max(0, pos.y - 12)
        } else if (pos.y + target.height > pageFlick.contentY + pageFlick.height) {
            const maxY = Math.max(0, pageFlick.contentHeight - pageFlick.height)
            pageFlick.contentY = Math.min(maxY, pos.y + target.height - pageFlick.height + 12)
        }
    }

    function moveFocus(fromItem, delta) {
        const items = visibleNotificationItems()
        if (items.length === 0)
            return
        const idx = items.indexOf(fromItem)
        const nextIdx = idx < 0
            ? (delta > 0 ? 0 : items.length - 1)
            : Math.max(0, Math.min(items.length - 1, idx + delta))
        focusItemAndReveal(items[nextIdx])
    }

    function focusAfterDismiss(dismissedItem) {
        const items = visibleNotificationItems()
        const idx = items.indexOf(dismissedItem)
        const nextTarget = idx >= 0 && idx + 1 < items.length
            ? items[idx + 1]
            : (idx > 0 ? items[idx - 1] : null)
        if (nextTarget)
            Qt.callLater(() => focusItemAndReveal(nextTarget))
    }

    function openGuidance() {
        AppController.currentPage = "guide"
        AppController.openGuideDoc("notifications")
    }

    onDeviceFilterChanged: {
        confirmClearAll = false
        recountVisible()
    }
    onSearchQueryChanged: {
        confirmClearAll = false
        recountVisible()
    }

    Connections {
        target: NotificationList
        function onCountChanged() { page.recountVisible() }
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

    Component.onCompleted: recountVisible()

    // While the page is open, the list searches every notification, older
    // ones in collapsed groups included. Restores "" when the page closes.
    Binding {
        target: NotificationList
        property: "search"
        value: page.searchQuery
        when: page.active
    }

    Shortcut {
        sequences: [StandardKey.Find]
        enabled: page.active && searchBox.visible
        onActivated: searchInput.forceActiveFocus()
    }
    Shortcut {
        sequence: "Esc"
        enabled: page.active && !appSheet.opened && !imagePreviewSheet.opened && (page.confirmClearAll || searchInput.text.length > 0)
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
    Column {
        id: headerCol
        width: Math.min(860, parent.width - Theme.contentPadding * 2)
        x: Math.max(Theme.contentPadding, Math.round((parent.width - width) / 2))
        y: Theme.contentPadding
        spacing: 12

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
                color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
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
                TextInput {
                    id: searchInput
                    objectName: "searchInput"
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
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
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
            visible: !AppController.toastsEnabled && page.notificationsAvailable
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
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

        Column {
            id: emptyState
            objectName: "emptyState"
            anchors.centerIn: parent
            width: Math.min(420, parent.width - Theme.contentPadding * 2)
            spacing: 10

            Rectangle {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 48; height: 48; radius: 24
                color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
                border.width: Theme.graphite || Theme.glass ? 1 : 0
                border.color: Theme.glass ? Theme.cardBorder : Theme.outlineVariant
                Icon {
                    anchors.centerIn: parent
                    size: 24
                    name: Icons.bell
                    color: Theme.surfaceContentVariant
                }
            }

            Txt {
                id: emptyTitle
                objectName: "emptyTitle"
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                role: "title"
                text: page.hasAnyNotifications && page.hasActiveFilter
                    ? qsTr("No matching notifications")
                    : page.needsNotificationAccess
                        ? qsTr("Notification access is off")
                        : page.notificationsToggleOff
                            ? qsTr("Notifications are turned off")
                            : qsTr("No notifications yet")
            }

            Txt {
                id: emptyBody
                objectName: "emptyBody"
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: page.hasAnyNotifications && page.hasActiveFilter
                    ? qsTr("Clear the search or filter to see your notifications.")
                    : DeviceList.count === 0
                        ? qsTr("Pair your phone to view and dismiss notifications here.")
                        : page.needsNotificationAccess
                            ? qsTr("Turn on Notification access in NectarLink on your phone to see alerts here.")
                            : page.notificationsToggleOff
                                ? qsTr("Turn on Notifications for this phone in Settings.")
                                : page.notificationsAvailable
                                    ? (DeviceList.count > 1
                                        ? qsTr("New alerts from your phones appear here as they arrive.")
                                        : qsTr("New alerts from your phone appear here as they arrive."))
                                    : qsTr("Connect your phone to view notifications here.")
            }

            LockChip {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: !page.hasAnyNotifications && DeviceList.count > 0 && label.length > 0
                feature: page.notificationsFeature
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
    ScrollRail { flick: pageFlick }
    Flickable {
        id: pageFlick
        anchors.top: headerCol.bottom
        anchors.topMargin: 12
        anchors.bottom: parent.bottom
        width: parent.width
        contentHeight: listCard.height + Theme.contentPadding
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        visible: page.visibleRowCount > 0

        Card {
            id: listCard
            width: headerCol.width
            x: headerCol.x
            padding: 8

            Column {
                id: listColumn
                objectName: "notificationsList"
                width: parent.width
                spacing: 4
                Accessible.role: Accessible.List
                Accessible.name: qsTr("Notifications")

                move: Transition {
                    enabled: !Theme.reduceMotion
                    NumberAnimation { properties: "y"; duration: 220; easing.type: Easing.OutCubic }
                }
                add: Transition {
                    enabled: !Theme.reduceMotion
                    NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200; easing.type: Easing.OutCubic }
                }

                Repeater {
                    id: listRepeater
                    objectName: "notificationsRepeater"
                    model: page.notificationModel
                    onCountChanged: page.recountVisible()
                    onItemAdded: page.recountVisible()
                    onItemRemoved: page.recountVisible()

                    delegate: NotificationItem {
                        id: noteDelegate
                        readonly property bool matchesFilter: page.matchesNotification(
                            deviceId, deviceName, appName, title, text, sub
                        )
                        width: listColumn.width
                        clock: feedClock.minutes
                        showDeviceName: DeviceList.count > 1
                        listNavigation: true
                        visible: matchesFilter
                        height: visible ? implicitHeight : 0
                        canOpenApp: page.canOpenAppFor(deviceId, app)
                        onMatchesFilterChanged: page.recountVisible()
                        onGroupCountChanged: page.recountVisible()
                        onGroupExpandedChanged: page.recountVisible()
                        onCanDismissChanged: page.recountVisible()
                        onOpenAppRequested: Mirror.startAppFromNotification(deviceId, app, appName.length > 0 ? appName : app, key)
                        onOptionsRequested: appSheet.openFor(app, appName, title, text)
                        onImageClicked: (url) => imagePreviewSheet.openFor(url, title.length > 0 ? title : appName)
                        onNavigateRequested: (delta) => page.moveFocus(noteDelegate, delta)
                        onDismissedByKey: page.focusAfterDismiss(noteDelegate)
                    }
                }
            }
        }
    }

    NotificationAppSheet { id: appSheet }
    NotificationImageSheet { id: imagePreviewSheet }

    Rectangle {
        anchors.fill: parent
        anchors.margins: 10
        radius: Theme.radiusLg
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: opacity > 0
        opacity: AppController.highlightTarget.startsWith("notifications:") ? 1.0 : 0.0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    }
}
