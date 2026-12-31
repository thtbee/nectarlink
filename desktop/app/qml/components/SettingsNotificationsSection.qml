// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Notifications: both ways, quiet times and battery alerts.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand ownPopupAppsSheet

    settingsSection: "notifications"
    iconPath: page.category("notifications").icon
    title: page.sectionTitle("notifications")
    subtitle: page.category("notifications").subtitle
    groupLabel: page.groupLabelFor("notifications")
    onePage: page.onePage
    shown: page.sectionShown("notifications")
    isNew: page.newSections.indexOf("notifications") >= 0
    chipKind: page.statusOf("notifications").kind
    chipText: page.statusOf("notifications").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("notifications")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            kinds: ["phone", "tablet"]
            rows: page.featureRows.notifications
            uses: ["notification_access"]
            onOpenPermissions: page.showSection("permissions")
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Glides {}
                Txt { text: qsTranslate("SettingsPage", "From your phones"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.bell
                    title: qsTranslate("SettingsPage", "Quiet while this PC is locked")
                    description: qsTranslate("SettingsPage", "Notifications still collect on Home.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Quiet while this PC is locked")
                        checked: Preferences.quietWhenLocked
                        onToggled: (on) => Preferences.quietWhenLocked = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.lock
                    title: qsTranslate("SettingsPage", "Don't receive while this PC is locked")
                    description: qsTranslate("SettingsPage", "After you unlock, Home shows what's still on the phone.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Don't receive while this PC is locked")
                        checked: Preferences.holdWhenLocked
                        onToggled: (on) => Preferences.holdWhenLocked = on
                    }
                }
                Divider { width: parent.width }
                // #1102: Windows' own notification sound, or none.
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.speaker
                    title: qsTranslate("SettingsPage", "Notification sound")
                    description: qsTranslate("SettingsPage", "Calls ring either way.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Notification sound")
                        checked: Preferences.notificationSound
                        onToggled: (on) => Preferences.notificationSound = on
                    }
                }
                Divider { width: parent.width }
                // Discussion #1732: NectarLink's own pop-ups for the apps picked.
                ListRow {
                    id: ownPopupsRow
                    // settings:notifications:own-popups
                    objectName: "own-popups"
                    readonly property bool can: OwnPopups.whyNot.length === 0
                    readonly property bool some: {
                        try { return JSON.parse(NotificationList.apps).some(a => a.ownPopups === true) } catch (e) { return false }
                    }
                    width: parent.width
                    iconPath: StrokeIcons.window
                    newKey: "own-popups"
                    title: qsTranslate("SettingsPage", "Pop-ups that stay")
                    description: qsTranslate("SettingsPage", "For the apps you pick, NectarLink shows a pop-up of its own instead of the system's.")
                    reasonMuted: true
                    reason: OwnPopups.whyNot === "layer"
                        ? qsTranslate("SettingsPage", "This desktop doesn't let an app keep a pop-up in its place, so every app uses the system's.")
                        : OwnPopups.whyNot === "mac"
                            ? qsTranslate("SettingsPage", "macOS doesn't tell NectarLink when Do Not Disturb is on, so every app uses the system's. To make those stay, change NectarLink's alert style in System Settings › Notifications.")
                            : ""
                    dimmed: !can
                    Button {
                        objectName: "chooseOwnPopupApps"
                        visible: ownPopupsRow.can
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Choose apps")
                        onClicked: ownPopupAppsSheet.open()
                    }
                }
                ListRow {
                    objectName: "ownPopupTime"
                    visible: ownPopupsRow.can && ownPopupsRow.some
                    width: parent.width
                    subRow: true
                    title: qsTranslate("SettingsPage", "How long they stay")
                    Segmented {
                        objectName: "ownPopupSeconds"
                        options: [
                            { value: "15", label: qsTranslate("SettingsPage", "15 seconds") },
                            { value: "60", label: qsTranslate("SettingsPage", "1 minute") },
                            { value: "0", label: qsTranslate("SettingsPage", "Until closed") }
                        ]
                        value: String(Preferences.ownPopupSeconds)
                        onPicked: (val) => Preferences.ownPopupSeconds = Number(val)
                    }
                }
                Divider { width: parent.width }
                // #1090: what media here does while a phone notification sounds.
                ListRow {
                    id: notificationMediaRow
                    // settings:notifications:notification-media
                    objectName: "notification-media"
                    width: parent.width
                    iconPath: StrokeIcons.pause
                    newKey: "notification-media"
                    title: qsTranslate("SettingsPage", "Media during notification sounds")
                    description: page.onMac ? qsTranslate("SettingsPage", "On a Mac, NectarLink can lower the volume but can't pause playback.")
                        : qsTranslate("SettingsPage", "What music and videos here do when a notification sounds on your phone. Needs Android 10 or later.")
                    property string searchKeywords: qsTranslate("SettingsPage", "Pause media for notifications")
                    Segmented {
                        maxWidth: Math.max(180, notificationMediaRow.width - 32)
                        options: [
                            { value: "pause", label: qsTranslate("SettingsPage", "Pause") },
                            { value: "lower", label: qsTranslate("SettingsPage", "Lower the volume") },
                            { value: "nothing", label: qsTranslate("SettingsPage", "Nothing") }
                        ].filter(option => !page.onMac || option.value !== "pause")
                        value: page.onMac && Preferences.notificationMedia === "pause" ? "nothing" : Preferences.notificationMedia
                        onPicked: (val) => Preferences.notificationMedia = val
                    }
                }
                // Each phone owns this switch (#862); the PC shows it.
                Repeater {
                    model: page.sectionShown("notifications") ? DeviceList : null
                    delegate: Column {
                        id: awayRow
                        required property string deviceId
                        required property string name
                        required property bool online
                        required property string proximity
                        required property string proximityLevel
                        required property int proximityRssi
                        required property bool awayNotify
                        readonly property bool shown: online && proximity.length > 0
                        readonly property bool canAsk: shown && AppController.canAskProximityOnPhone(deviceId)
                        readonly property bool noSignal: Diagnostics.pcBeacon === "no_adapter" || Diagnostics.pcBeacon === "cant_advertise"
                        // "At the desk": the phone's signal while this is on screen.
                        readonly property bool measuring: shown && page.active && proximityLevel === "desk"
                        // One phone is measured at a time: only the one that is lets go.
                        onMeasuringChanged: {
                            if (measuring) {
                                page.measuredDevice = deviceId
                                AppController.setProximityCalibrating(deviceId)
                            } else {
                                stopMeasuring()
                            }
                        }
                        function stopMeasuring() {
                            if (page.measuredDevice !== deviceId)
                                return
                            page.measuredDevice = ""
                            AppController.setProximityCalibrating("")
                        }
                        Component.onDestruction: stopMeasuring()
                        width: parent.width
                        visible: shown
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.location
                            title: qsTranslate("SettingsPage", "Don't receive while your phone is away")
                            description: [
                                awayRow.awayNotify ? qsTranslate("SettingsPage", "Set on %1: On").arg(awayRow.name) : qsTranslate("SettingsPage", "Set on %1: Off").arg(awayRow.name),
                                awayRow.canAsk ? "" : qsTranslate("SettingsPage", "Change this in NectarLink on %1").arg(awayRow.name),
                                awayRow.measuring && awayRow.proximityRssi > -999 ? qsTranslate("SettingsPage", "Signal from %1 now: %2 dBm").arg(awayRow.name).arg(awayRow.proximityRssi) : "",
                                awayRow.noSignal ? qsTranslate("SettingsPage", "This PC can't send a Bluetooth signal, so your phone can only check that it's on the same network.") : ""
                            ].filter(line => line.length > 0).join("\n")
                            Button {
                                visible: awayRow.canAsk
                                variant: "text"
                                size: "sm"
                                text: qsTranslate("SettingsPage", "Ask on phone")
                                onClicked: AppController.askProximityOnPhone(awayRow.deviceId)
                            }
                        }
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.pause
                    title: qsTranslate("SettingsPage", "Keep pop-ups paused after a restart")
                    newKey: "keep-popups-paused"
                    description: qsTranslate("SettingsPage", "Pause pop-ups on Home stays on until you turn it off.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Keep pop-ups paused after a restart")
                        checked: Preferences.keepPopupsPaused
                        onToggled: (on) => Preferences.keepPopupsPaused = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.moon
                    title: qsTranslate("SettingsPage", "Follow the phone's Do Not Disturb")
                    description: qsTranslate("SettingsPage", "No pop-ups while the phone's Do Not Disturb is on.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Follow the phone's Do Not Disturb")
                        checked: Preferences.syncDnd
                        onToggled: (on) => Preferences.syncDnd = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.bell
                    title: qsTranslate("SettingsPage", "Open texts and calls here")
                    description: qsTranslate("SettingsPage", "Clicking one in Notifications opens Messages or Calls, not the phone's app.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Open texts and calls here")
                        checked: Preferences.openNotificationsInApp
                        onToggled: (on) => Preferences.openNotificationsInApp = on
                    }
                }
                // What the rail's Notifications badge counts (#1104).
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.bell
                    title: qsTranslate("SettingsPage", "Badge counts")
                    newKey: "badge-counts"
                    description: qsTranslate("SettingsPage", "The number on Notifications in the sidebar.")
                    Segmented {
                        options: [
                            { value: "new", label: qsTranslate("SettingsPage", "New since you looked") },
                            { value: "all", label: qsTranslate("SettingsPage", "Everything on the phone") }
                        ]
                        value: Preferences.notificationBadgeAll ? "all" : "new"
                        onPicked: (val) => Preferences.notificationBadgeAll = val === "all"
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.bell
                    title: qsTranslate("SettingsPage", "Badge on the app icon")
                    description: Qt.platform.os === "windows"
                        ? qsTranslate("SettingsPage", "A mark on the taskbar button and tray icon when texts or missed calls are waiting.")
                        : Qt.platform.os === "osx"
                            ? qsTranslate("SettingsPage", "How many texts and missed calls are waiting, on the Dock and menu bar icons.")
                            : qsTranslate("SettingsPage", "How many texts and missed calls are waiting, on the launcher and tray icons where your desktop shows it.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Badge on the app icon")
                        checked: Preferences.appIconBadge
                        onToggled: (on) => Preferences.appIconBadge = on
                    }
                }
                Divider { width: parent.width; visible: Qt.platform.os === "windows" }
                ListRow {
                    width: parent.width
                    readonly property bool platformExcluded: Qt.platform.os !== "windows"
                    visible: !platformExcluded
                    iconPath: StrokeIcons.moon
                    title: qsTranslate("SettingsPage", "Quiet hours")
                    description: qsTranslate("SettingsPage", "Set in Windows when Do Not Disturb turns on by itself.")
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Set a schedule")
                        onClicked: Qt.openUrlExternally("ms-settings:notifications")
                    }
                }
                Repeater {
                    model: SyncModel {
                        rows: { try { return JSON.parse(NotificationList.apps).map(a => Object.assign({ id: a.app }, a)) } catch (e) { return [] } }
                    }
                    delegate: Column {
                        id: appRow
                        required property string json
                        readonly property var modelData: JSON.parse(json)
                        width: parent.width
                        Divider { width: parent.width }
                        NotificationAppRow {
                            id: appEntry
                            width: parent.width
                            app: appRow.modelData.app
                            name: appRow.modelData.name
                            icon: appRow.modelData.icon
                            rule: appRow.modelData.rule
                            onPc: appRow.modelData.onPc === true
                            onRuleChosen: (rule) => NotificationList.setAppRule(appRow.modelData.app, rule)
                            onMenuRequested: (x, y, byKeyboard) => page.openAppMenu(appEntry, x, y, appRow.modelData.app, byKeyboard)
                        }
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "To your phones"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.bell
                    title: qsTranslate("SettingsPage", "Forward PC notifications")
                    // Other apps' notifications are only read on Linux (#604).
                    description: Qt.platform.os === "linux"
                        ? qsTranslate("SettingsPage", "Show other apps' notifications from this PC on your phones.")
                        : qsTranslate("SettingsPage", "Send your automations' alerts to the phone. Other apps' alerts are Linux only for now.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Forward PC notifications")
                        checked: Preferences.forwardPcNotificationsToPhone
                        onToggled: (on) => Preferences.forwardPcNotificationsToPhone = on
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Glides {}
                Txt { text: qsTranslate("SettingsPage", "Phone battery"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.battery
                    title: qsTranslate("SettingsPage", "Battery alerts")
                    // Not tied to a phone's Notifications switch (#1064).
                    description: qsTranslate("SettingsPage", "Notify when phone battery is low or full, even when a phone's notifications are off.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Battery alerts")
                        checked: Preferences.batteryAlerts
                        onToggled: (on) => Preferences.batteryAlerts = on
                    }
                }
                // Sub-rows: the levels to alert at. A phone with its own charging
                // limits on sends them, and those win (#1219).
                Column {
                    id: batteryThresholdBlock
                    visible: Preferences.batteryAlerts
                    width: parent.width
                    spacing: 0

                    Divider { width: parent.width }

                    ListRow {
                        width: parent.width
                        iconPath: StrokeIcons.battery
                        title: qsTranslate("SettingsPage", "Low battery at")
                        Segmented {
                            options: [5, 10, 15, 20, 30].map(v => ({ value: v, label: Format.percent(v) }))
                            value: Preferences.batteryLowThreshold
                            onPicked: (val) => Preferences.batteryLowThreshold = val
                        }
                    }

                    Divider { width: parent.width }

                    ListRow {
                        width: parent.width
                        iconPath: StrokeIcons.bolt
                        title: qsTranslate("SettingsPage", "Full charge target")
                        description: qsTranslate("SettingsPage", "A phone with its own limits uses those.")
                        ChargeTargetPicker {
                            target: Preferences.batteryFullThreshold
                            onPicked: (val) => Preferences.batteryFullThreshold = Number(val)
                        }
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "Phone connection"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    // settings:notifications:disconnect-alerts
                    objectName: "disconnect-alerts"
                    width: parent.width
                    iconPath: StrokeIcons.phone
                    newKey: "disconnect-alerts"
                    title: qsTranslate("SettingsPage", "Disconnect alerts")
                    description: qsTranslate("SettingsPage", "Notify when a connected phone disconnects and doesn't come right back.")
                    Toggle {
                        objectName: "disconnectAlertsToggle"
                        label: qsTranslate("SettingsPage", "Disconnect alerts")
                        checked: Preferences.disconnectAlerts
                        onToggled: (on) => Preferences.disconnectAlerts = on
                    }
                }
            }
        }

        RelatedLink {
            text: qsTranslate("SettingsPage", "Notification history is in")
            linkText: page.sectionTitle("storage")
            onActivated: page.showSection("storage")
        }
    }
}
