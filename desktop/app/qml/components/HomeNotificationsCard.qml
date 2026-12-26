// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Home's notifications card: the phone's latest notifications.
HomeCardFrame {
    id: feed
    required property Item home
    required property HomeLayoutController arrange
    required property Item page
    required property HomeHistorySheet historySheet
    required property NotificationAppSheet appSheet
    required property NotificationImageSheet imagePreviewSheet

    readonly property var state: home.feature("notifications.mirror")
    readonly property int count: NotificationList.count >= 0 ? NotificationList.countFor(home.deviceId) : 0
    // How many show at this size.
    readonly property int limit: arrange.countFor("notifications", size)
    title: feed.count > 0 ? qsTranslate("HomePage", "Notifications · %1").arg(Format.digits(feed.count)) : qsTranslate("HomePage", "Notifications")
    headerActions: [
        Button {
            anchors.verticalCenter: parent.verticalCenter
            variant: AppController.notificationsPaused ? "tonal" : "text"
            size: "sm"
            iconPath: Icons.bell
            text: AppController.notificationsPaused ? qsTranslate("HomePage", "Resume pop-ups") : qsTranslate("HomePage", "Pause pop-ups")
            onClicked: AppController.toggleNotificationsPaused()
        },
        IconButton {
            id: historyButton
            anchors.verticalCenter: parent.verticalCenter
            visible: NotificationList.historyEnabled && NotificationHistory.count > 0
            iconPath: Icons.history
            text: qsTranslate("HomePage", "History")
            label: Preferences.notificationHistoryDays === 1
                ? qsTranslate("HomePage", "Notification history (last 24 hours)")
                : qsTranslate("HomePage", "Notification history (last %n days)", "", Preferences.notificationHistoryDays)
            onClicked: {
                historySheet.historySearch.text = ""
                historySheet.open()
            }
        },
        Button {
            id: clearAll
            anchors.verticalCenter: parent.verticalCenter
            visible: feed.count > 0
            variant: "tonal"
            size: "sm"
            iconPath: Icons.close
            text: qsTranslate("HomePage", "Clear all")
            onClicked: NotificationList.dismissAll(home.deviceId)
        }
    ]

    Column {
        width: parent.width
        spacing: 8
        // Inline undo bar after dismissing a notification or app group.
        NotificationUndoBar {
            width: parent.width
            // On a card here, not straight on the page.
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
        }
        // The phone holds them while it's away (#862): say so, so
        // a quiet feed doesn't look broken.
        Rectangle {
            width: parent.width
            height: heldAway.height + 20
            visible: home.online && home.notifyHeldAway
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            Row {
                id: heldAway
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 24
                spacing: 12
                Icon { anchors.verticalCenter: parent.verticalCenter; size: Theme.iconLg; name: Icons.location; color: Theme.surfaceContentVariant }
                Column {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 36
                    spacing: 2
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        wrapMode: Text.WordWrap
                        text: qsTranslate("HomePage", "Notifications held while %1 is away").arg(home.name)
                    }
                    Txt {
                        width: parent.width
                        visible: text.length > 0
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: home.proximity !== "unknown" ? ""
                            : home.proximityReason === "bt_off" ? qsTranslate("HomePage", "Can't tell: Bluetooth is off on %1").arg(home.name)
                            : home.proximityReason === "no_permission" ? qsTranslate("HomePage", "Can't tell: %1 isn't allowed to find nearby devices").arg(home.name)
                            : home.proximityReason === "pc_no_beacon" ? qsTranslate("HomePage", "Can't tell: this PC isn't sending its Bluetooth signal")
                            : qsTranslate("HomePage", "Can't tell if %1 is near").arg(home.name)
                    }
                }
            }
        }
        // Ticks every minute so "5 min" ages without new events.
        Timer {
            id: feedClock
            property int minutes: 0
            interval: 60000
            repeat: true
            // Window is read off the page: attached to a Timer, it has no window.
            running: feed.count > 0 && page.active
                && page.Window.window !== null
                && page.Window.window.visible
                && page.Window.window.visibility !== Window.Hidden
                && page.Window.window.visibility !== Window.Minimized
            onRunningChanged: if (running) minutes++
            onTriggered: minutes++
        }
        // The page scrolls; this Column lays out every notification cleanly so
        // images, replies, and group expansions always size the Card accurately.
        Column {
            id: list
            width: parent.width
            spacing: 4
            move: Transition {
                enabled: !Theme.reduceMotion && !page.resizing
                NumberAnimation { properties: "y"; duration: 220; easing.type: Easing.OutCubic }
            }
            add: Transition {
                enabled: !Theme.reduceMotion && !page.resizing
                NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200; easing.type: Easing.OutCubic }
            }
            Repeater {
                objectName: "homeNotifications"
                model: NotificationModel {
                    previewDevice: home.deviceId
                    previewLimit: page.visible ? feed.limit : 0
                }
                delegate: NotificationItem {
                    width: list.width
                    clock: feedClock.minutes
                    canOpenApp: home.feature("mirroring.app_windows").state === "available" && app.length > 0
                    onOpenAppRequested: Mirror.startAppFromNotification(deviceId, app, appName.length > 0 ? appName : app, key)
                    onOptionsRequested: appSheet.openFor(app, appName, title, text)
                    onImageClicked: (image) => imagePreviewSheet.openFor(image, title.length > 0 ? title : appName)
                }
            }
        }
        // The full list, with search and a phone filter, lives on its own page.
        Button {
            visible: feed.count > 0
            variant: "text"
            size: "sm"
            text: qsTranslate("HomePage", "See all")
            Accessible.name: qsTranslate("HomePage", "See all notifications")
            onClicked: AppController.currentPage = "notifications"
        }
        // Empty: say why, and what turns it on.
        Txt {
            width: parent.width
            visible: feed.count === 0 && !lockedHint.visible
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: feed.state.state === "available" || feed.state.state === "partial"
                  ? qsTranslate("HomePage", "No notifications")
                  : Iphone.needsBluetooth(feed.state)
                    ? qsTranslate("HomePage", "They come over Bluetooth once that's set up.")
                  : home.lastSeen > 0 || home.online
                    ? qsTranslate("HomePage", "Notifications unavailable")
                    : qsTranslate("HomePage", "Connect %1 to view notifications").arg(home.name)
        }
        LockChip { id: lockedHint; anchors.left: parent.left; visible: feed.count === 0 && label.length > 0; feature: feed.state; deviceId: home.deviceId }
        // Windows hides every app's notifications when they're
        // turned off in Settings; say so instead of staying quiet.
        Rectangle {
            width: parent.width
            height: toastsOff.height + 20
            visible: !Appearance.toastsEnabled && (feed.state.state === "available" || feed.state.state === "partial")
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            Row {
                id: toastsOff
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 24
                spacing: 12
                Icon { anchors.verticalCenter: parent.verticalCenter; size: Theme.iconLg; name: Icons.bell; color: Theme.surfaceContentVariant }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 36 - (turnOn.visible ? turnOn.width + 24 : 0)
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    text: Qt.platform.os === "windows"
                        ? qsTranslate("HomePage", "Windows notifications are off.")
                        : qsTranslate("HomePage", "Desktop notifications are off. Turn them on in your system's notification settings.")
                }
                Button {
                    id: turnOn
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    text: qsTranslate("HomePage", "Turn on")
                    visible: Qt.platform.os === "windows" || Qt.platform.os === "osx"
                    onClicked: Qt.openUrlExternally(Qt.platform.os === "osx"
                        ? "x-apple.systempreferences:com.apple.Notifications-Settings.extension"
                        : "ms-settings:notifications")
                }
            }
        }
    }
}
