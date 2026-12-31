// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Storage and privacy: history, caches and what leaves this PC.
SettingsSection {
    required property Item page
    required property OnDemand clearOneSheet
    required property OnDemand clearEverythingSheet

    settingsSection: "storage"
    iconPath: page.category("storage").icon
    title: page.sectionTitle("storage")
    subtitle: page.category("storage").subtitle
    groupLabel: page.groupLabelFor("storage")
    onePage: page.onePage
    shown: page.sectionShown("storage")
    isNew: page.newSections.indexOf("storage") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("storage")

    // Empty at each start (#1810). Turning it on asks, as it deletes from then on; it
    // begins with every kind, and with none left it's off again.
    readonly property var startEmptyKinds: Preferences.startEmpty.split(",").filter((kind) => kind.length > 0)
    function pickStartEmpty(on) {
        if (!on) {
            Preferences.startEmpty = ""
            return
        }
        clearOneSheet.load().ask(
            qsTranslate("SettingsPage", "Start empty each time?"),
            qsTranslate("SettingsPage", "From the next start on, NectarLink deletes this PC's clipboard history, transfer history, chats, notification history and Timeline whenever it starts, also after a restart or a crash. This can't be undone. Pinned clips, files and what hasn't been sent yet stay, and your other devices keep their copies."),
            () => Preferences.startEmpty = "clipboard,transfers,chats,notifications,timeline",
            qsTranslate("SettingsPage", "Turn on"))
    }
    function flipStartEmpty(kind) {
        Preferences.startEmpty = (startEmptyKinds.indexOf(kind) >= 0
            ? startEmptyKinds.filter((k) => k !== kind) : startEmptyKinds.concat([kind])).join(",")
    }

    Card {
        width: parent.width
        Column {
            width: parent.width

            Glides {}
            ListRow {
                width: parent.width
                visible: Preferences.hideFromScreenCaptureSupported
                iconPath: StrokeIcons.eyeOff
                title: qsTranslate("SettingsPage", "Hide from screen sharing")
                description: qsTranslate("SettingsPage", "Keep NectarLink's windows, mirrored screens and pop-ups out of screen shares and screenshots.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Hide from screen sharing")
                    checked: Preferences.hideFromScreenCapture
                    onToggled: (on) => Preferences.hideFromScreenCapture = on
                }
            }
            Divider {
                width: parent.width
                visible: Preferences.hideFromScreenCaptureSupported
            }
            // The one call home that isn't asked for each time (#534).
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.shield
                title: qsTranslate("SettingsPage", "Send a daily count")
                newKey: "daily-count"
                description: qsTranslate("SettingsPage", "Once a day: the app's version, the platform and model, how often each feature worked or failed, and a random ID made only for this count. Nothing personal.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Send a daily count")
                    checked: Preferences.dailyCount
                    onToggled: (on) => Preferences.dailyCount = on
                }
            }
            Divider { width: parent.width }
            // Linux, where a keyring runs: it can seal this PC's own data. Elsewhere
            // the system always does.
            ListRow {
                id: keyRow
                objectName: "keyPlace"
                readonly property bool on: Diagnostics.keyPlace === "keyring" || Diagnostics.keyPlace === "afterRestart"
                width: parent.width
                visible: Diagnostics.keyPlace.length > 0
                iconPath: StrokeIcons.lock
                title: qsTranslate("SettingsPage", "This PC's key")
                description: Diagnostics.keyPlace === "keyring"
                    ? qsTranslate("SettingsPage", "Your keyring encrypts it. NectarLink waits at each start until the keyring is unlocked.")
                    : Diagnostics.keyPlace === "afterRestart"
                    ? qsTranslate("SettingsPage", "Your keyring encrypts it after this PC restarts, once the keyring is unlocked.")
                    : Diagnostics.keyPlace === "leaving"
                    ? qsTranslate("SettingsPage", "It leaves your keyring the next time NectarLink starts.")
                    : qsTranslate("SettingsPage", "Encrypts it with your keyring, which you then unlock at each start, even with automatic sign-in. NectarLink 0.1.7 can't open it.")
                Toggle {
                    objectName: "keyringSwitch"
                    label: qsTranslate("SettingsPage", "Encrypt this PC's key with your keyring")
                    checked: keyRow.on
                    // The keyring may ask for its password first.
                    confirmTimeout: 0
                    onToggled: (on) => Diagnostics.keepKeyInKeyring(on)
                }
            }
            Divider {
                width: parent.width
                visible: Diagnostics.keyPlace.length > 0
            }

            // Row 1: Clipboard history | Notification history
            Item {
                id: historyPairRow
                width: parent.width
                readonly property bool splitCols: width >= 460
                readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                implicitHeight: splitCols
                    ? Math.max(clipHistRow.implicitHeight, notifHistRow.implicitHeight)
                    : (clipHistRow.implicitHeight + 1 + notifHistRow.implicitHeight)

                ListRow {
                    id: clipHistRow
                    // Side by side, the first on the right in a right-to-left language.
                    x: historyPairRow.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                    y: historyPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                    width: historyPairRow.colWidth
                    iconPath: StrokeIcons.clipboard
                    title: qsTranslate("SettingsPage", "Clipboard history")
                    description: {
                        const count = Number(page.retentionSummary.clipboardItems || 0)
                        const size = Format.bytes(page.retentionSummary.clipboardBytes)
                        const clips = count === 1 ? qsTranslate("SettingsPage", "1 clip") : qsTranslate("SettingsPage", "%n clips", "", count)
                        const seconds = Number(page.clipboardPolicy.seconds)
                        if (seconds === 0)
                            return qsTranslate("SettingsPage", "%1 · %2 · kept until deleted").arg(clips).arg(size)
                        const kept = seconds === 3600 ? qsTranslate("SettingsPage", "kept 1 hour")
                            : seconds === 86400 ? qsTranslate("SettingsPage", "kept 1 day")
                            : seconds === 2592000 ? qsTranslate("SettingsPage", "kept 30 days")
                            : seconds > 0 && seconds !== 604800 ? qsTranslate("SettingsPage", "kept %n days", "", Math.max(2, Math.round(seconds / 86400)))
                            : qsTranslate("SettingsPage", "kept 7 days")
                        return qsTranslate("SettingsPage", "%1 · %2 · %3").arg(clips).arg(size).arg(kept)
                    }
                    Row {
                        spacing: 8
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Number(page.retentionSummary.clipboardItems || 0) > 0
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Clear")
                            onClicked: clearOneSheet.load().ask(
                                qsTranslate("SettingsPage", "Clear clipboard history?"),
                                qsTranslate("SettingsPage", "Deletes the clips kept on this PC. Pinned clips and what's on the clipboard now stay."),
                                () => {
                                    ClipboardOverlays.clearUnpinnedClipboardHistory()
                                    Diagnostics.refreshDataRetention()
                                })
                        }
                        Toggle {
                            anchors.verticalCenter: parent.verticalCenter
                            label: qsTranslate("SettingsPage", "Clipboard history")
                            checked: Preferences.clipboardHistory
                            onToggled: (on) => {
                                Preferences.clipboardHistory = on
                                Diagnostics.refreshDataRetention()
                            }
                        }
                    }
                }

                Rectangle {
                    visible: historyPairRow.splitCols
                    x: Math.floor(parent.width / 2)
                    y: 8
                    width: 1
                    height: Math.max(24, parent.height - 16)
                    color: Theme.outlineVariant
                }

                Divider {
                    visible: !historyPairRow.splitCols
                    y: clipHistRow.implicitHeight
                    width: parent.width
                }

                ListRow {
                    id: notifHistRow
                    x: historyPairRow.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                    y: historyPairRow.splitCols
                        ? Math.round((parent.height - height) / 2)
                        : (clipHistRow.implicitHeight + 1)
                    width: historyPairRow.colWidth
                    iconPath: StrokeIcons.bell
                    title: qsTranslate("SettingsPage", "Notification history")
                    description: {
                        const count = Number(page.retentionSummary.notificationHistory || 0)
                        const size = Format.bytes(page.retentionSummary.notificationImageBytes)
                        return (count === 1 ? qsTranslate("SettingsPage", "1 notification") : qsTranslate("SettingsPage", "%n notifications", "", count)) + " · " + size
                    }
                    Row {
                        spacing: 8
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Number(page.retentionSummary.notificationHistory || 0) > 0
                                     || Number(page.retentionSummary.notificationImageBytes || 0) > 0
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Clear")
                            onClicked: clearOneSheet.load().ask(
                                qsTranslate("SettingsPage", "Clear notification history?"),
                                qsTranslate("SettingsPage", "Deletes the notifications kept after they went away. Ones still showing stay."),
                                () => Diagnostics.clearNotificationHistory())
                        }
                        Toggle {
                            anchors.verticalCenter: parent.verticalCenter
                            label: qsTranslate("SettingsPage", "Notification history")
                            checked: NotificationList.historyEnabled
                            onToggled: (on) => {
                                NotificationList.setHistoryEnabled(on)
                                Diagnostics.refreshDataRetention()
                            }
                        }
                    }
                }
            }

            // How long it's kept (#442).
            Divider { width: parent.width; visible: NotificationList.historyEnabled }
            ListRow {
                width: parent.width
                visible: NotificationList.historyEnabled
                iconPath: StrokeIcons.history
                title: qsTranslate("SettingsPage", "Keep notification history for")
                newKey: "notification-history"
                description: qsTranslate("SettingsPage", "For notifications that went away.")
                Segmented {
                    options: [
                        { value: "1", label: qsTranslate("SettingsPage", "1 day") },
                        { value: "3", label: qsTranslate("SettingsPage", "3 days") },
                        { value: "7", label: qsTranslate("SettingsPage", "1 week") },
                        { value: "30", label: qsTranslate("SettingsPage", "30 days") }
                    ]
                    value: String(Preferences.notificationHistoryDays)
                    onPicked: (days) => {
                        Preferences.notificationHistoryDays = Number(days)
                        Diagnostics.refreshDataRetention()
                    }
                }
            }

            Divider { width: parent.width }
            // 2. Cross-device timeline
            ListRow {
                id: timelineRow
                width: parent.width
                stackBelow: true
                iconPath: StrokeIcons.history
                title: qsTranslate("SettingsPage", "Timeline")
                description: {
                    const count = Number(page.retentionSummary.timelineItems || 0)
                    return count === 1
                        ? qsTranslate("SettingsPage", "1 item stored (max 5,000).")
                        : qsTranslate("SettingsPage", "%n items stored (max 5,000).", "", count)
                }
                Flow {
                    width: timelineRow.fullRoom
                    spacing: 8
                    Button {
                        visible: Number(page.retentionSummary.timelineItems || 0) > 0
                        variant: "text"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Clear")
                        onClicked: clearOneSheet.load().ask(
                            qsTranslate("SettingsPage", "Clear the Timeline?"),
                            qsTranslate("SettingsPage", "Deletes the Timeline's entries on this PC. Files stay where they were saved."),
                            () => {
                                TimelineModel.clearAll()
                                Diagnostics.refreshDataRetention()
                            })
                    }
                    Button {
                        variant: "text"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Open")
                        onClicked: AppController.currentPage = "timeline"
                    }
                    Segmented {
                        options: [
                            { value: "30", label: qsTranslate("SettingsPage", "30 days") },
                            { value: "90", label: qsTranslate("SettingsPage", "90 days") },
                            { value: "365", label: qsTranslate("SettingsPage", "1 year") },
                            { value: "0", label: qsTranslate("SettingsPage", "All") }
                        ]
                        value: String(Preferences.timelineRetentionDays)
                        onPicked: (value) => {
                            Preferences.timelineRetentionDays = Number(value)
                            Diagnostics.refreshDataRetention()
                        }
                    }
                }
            }
            Divider { width: parent.width }
            // Chat notes' own age limit (#1195).
            ListRow {
                width: parent.width
                objectName: "chatRetention"
                iconPath: StrokeIcons.messages
                title: qsTranslate("SettingsPage", "Delete chat notes after")
                description: qsTranslate("SettingsPage", "Only on this PC. The Timeline's limit still applies.")
                Segmented {
                    options: [
                        { value: "0", label: qsTranslate("SettingsPage", "Off") },
                        { value: "1", label: qsTranslate("SettingsPage", "1 day") },
                        { value: "7", label: qsTranslate("SettingsPage", "1 week") },
                        { value: "30", label: qsTranslate("SettingsPage", "30 days") }
                    ]
                    value: String(Preferences.chatRetentionDays)
                    onPicked: (days) => page.pickChatRetention(days)
                }
            }
            Divider { width: parent.width }
            // 3. Cached messages & conversations
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.messages
                title: qsTranslate("SettingsPage", "Cached messages")
                description: {
                    const chatThreads = Number(page.retentionSummary.chatThreads || 0)
                    const smsThreads = Number(page.retentionSummary.cachedSmsThreads || 0)
                    const convs = chatThreads + smsThreads
                    const totalMsgs = Number(page.retentionSummary.chatMessages || 0)
                                      + Number(page.retentionSummary.cachedSmsMessages || 0)
                    const size = Format.bytes(page.retentionSummary.messageAttachmentBytes)
                    const convPart = convs === 1 ? qsTranslate("SettingsPage", "1 chat") : qsTranslate("SettingsPage", "%n chats", "", convs)
                    const msgPart = totalMsgs === 1 ? qsTranslate("SettingsPage", "1 message") : qsTranslate("SettingsPage", "%n messages", "", totalMsgs)
                    return qsTranslate("SettingsPage", "%1 · %2 · %3 · kept 90 days")
                        .arg(convPart)
                        .arg(msgPart)
                        .arg(size)
                }
                Button {
                    variant: "text"
                    size: "sm"
                    visible: Number(page.retentionSummary.chatThreads || 0) > 0
                             || Number(page.retentionSummary.cachedSmsThreads || 0) > 0
                             || Number(page.retentionSummary.chatMessages || 0) > 0
                             || Number(page.retentionSummary.cachedSmsMessages || 0) > 0
                             || Number(page.retentionSummary.messageAttachmentBytes || 0) > 0
                    text: qsTranslate("SettingsPage", "Clear")
                    onClicked: clearOneSheet.load().ask(
                        qsTranslate("SettingsPage", "Clear the messages kept on this PC?"),
                        qsTranslate("SettingsPage", "Text messages can be read from the phone again. Chats from apps can't: they were collected from notifications."),
                        () => Diagnostics.clearMessageCache())
                }
            }
            Divider { width: parent.width }
            // 4. Photo thumbnails & Transfer history side-by-side
            Item {
                id: cachePairRow
                width: parent.width
                readonly property bool splitCols: width >= 460
                readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                implicitHeight: splitCols
                    ? Math.max(photoCacheRow.implicitHeight, transferHistRow.implicitHeight)
                    : (photoCacheRow.implicitHeight + 1 + transferHistRow.implicitHeight)

                ListRow {
                    id: photoCacheRow
                    // Side by side, the first on the right in a right-to-left language.
                    x: cachePairRow.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                    y: cachePairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                    width: cachePairRow.colWidth
                    iconPath: Icons.photo
                    title: qsTranslate("SettingsPage", "Photo thumbnails")
                    description: {
                        const files = Number(page.retentionSummary.photoThumbFiles || 0)
                        const size = Format.bytes(page.retentionSummary.photoThumbBytes)
                        return qsTranslate("SettingsPage", "%n cached · %1 · kept 30 days", "", files).arg(size)
                    }
                    Button {
                        variant: "text"
                        size: "sm"
                        visible: Number(page.retentionSummary.photoThumbFiles || 0) > 0
                        text: qsTranslate("SettingsPage", "Clear")
                        onClicked: Diagnostics.clearPhotoThumbnails()
                    }
                }

                Rectangle {
                    visible: cachePairRow.splitCols
                    x: Math.floor(parent.width / 2)
                    y: 8
                    width: 1
                    height: Math.max(24, parent.height - 16)
                    color: Theme.outlineVariant
                }

                Divider {
                    visible: !cachePairRow.splitCols
                    y: photoCacheRow.implicitHeight
                    width: parent.width
                }

                ListRow {
                    id: transferHistRow
                    x: cachePairRow.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                    y: cachePairRow.splitCols
                        ? Math.round((parent.height - height) / 2)
                        : (photoCacheRow.implicitHeight + 1)
                    width: cachePairRow.colWidth
                    iconPath: StrokeIcons.send
                    title: qsTranslate("SettingsPage", "Transfer history")
                    description: {
                        const records = Number(page.retentionSummary.receivedFileRecords || 0)
                        return records === 1 ? qsTranslate("SettingsPage", "1 record · kept with timeline")
                            : qsTranslate("SettingsPage", "%n records · kept with timeline", "", records)
                    }
                    Button {
                        variant: "text"
                        size: "sm"
                        visible: Number(page.retentionSummary.receivedFileRecords || 0) > 0
                        text: qsTranslate("SettingsPage", "Clear")
                        onClicked: clearOneSheet.load().ask(
                            qsTranslate("SettingsPage", "Clear transfer history?"),
                            qsTranslate("SettingsPage", "Deletes the list of past transfers. The files stay where they were saved."),
                            () => Diagnostics.clearReceivedFileHistory())
                    }
                }
            }

            // What's opened in the phone's folder in File Explorer stays downloaded (#1866).
            Divider {
                width: parent.width
                visible: phoneCopiesRow.visible
            }
            ListRow {
                id: phoneCopiesRow
                objectName: "phoneCopies"
                readonly property int files: Number(page.retentionSummary.phoneCopies || 0)
                width: parent.width
                visible: Qt.platform.os === "windows"
                iconPath: StrokeIcons.folder
                title: qsTranslate("SettingsPage", "Phone files opened on this PC")
                description: {
                    const size = Format.bytes(page.retentionSummary.phoneCopyBytes)
                    return files === 0 ? qsTranslate("SettingsPage", "Files you open in the phone's folder keep a copy here.")
                        : files === 1 ? qsTranslate("SettingsPage", "1 file · %1 · also on the phone").arg(size)
                        : qsTranslate("SettingsPage", "%n files · %1 · also on the phone", "", files).arg(size)
                }
                Button {
                    objectName: "freePhoneCopies"
                    variant: "text"
                    size: "sm"
                    visible: phoneCopiesRow.files > 0
                    text: qsTranslate("SettingsPage", "Free up space")
                    Accessible.description: qsTranslate("SettingsPage", "The files stay on the phone and download again when you open them.")
                    onClicked: Diagnostics.freePhoneCopies()
                }
            }

            Divider { width: parent.width }
            ListRow {
                width: parent.width
                iconPath: Icons.photo
                title: qsTranslate("SettingsPage", "Clear photo thumbnails when disconnected")
                Toggle {
                    label: qsTranslate("SettingsPage", "Clear photo thumbnails when disconnected")
                    checked: Preferences.clearPhotoThumbnailsOnDisconnect
                    onToggled: (on) => Preferences.clearPhotoThumbnailsOnDisconnect = on
                }
            }

            Divider { width: parent.width }
            ListRow {
                width: parent.width
                objectName: "startEmpty"
                iconPath: StrokeIcons.trash
                title: qsTranslate("SettingsPage", "Start empty")
                newKey: "start-empty"
                description: qsTranslate("SettingsPage", "Clear this PC's history each time NectarLink starts.")
                Toggle {
                    objectName: "startEmptySwitch"
                    label: qsTranslate("SettingsPage", "Start empty")
                    checked: Preferences.startEmpty.length > 0
                    // It asks first.
                    confirmTimeout: 0
                    onToggled: (on) => pickStartEmpty(on)
                }
            }
            ListRow {
                id: startEmptyRow
                objectName: "startEmptyKinds"
                width: parent.width
                visible: Preferences.startEmpty.length > 0
                subRow: true
                stackBelow: true
                title: qsTranslate("SettingsPage", "What to clear")
                description: qsTranslate("SettingsPage", "Pinned clips, files and what hasn't been sent yet stay.")
                Flow {
                    width: startEmptyRow.fullRoom
                    spacing: 8
                    Repeater {
                        model: [
                            { key: "clipboard", label: qsTranslate("SettingsPage", "Clipboard history") },
                            { key: "transfers", label: qsTranslate("SettingsPage", "Transfer history") },
                            { key: "chats", label: qsTranslate("SettingsPage", "Chats") },
                            { key: "notifications", label: qsTranslate("SettingsPage", "Notification history") },
                            { key: "timeline", label: qsTranslate("SettingsPage", "Timeline") }
                        ]
                        delegate: Chip {
                            required property var modelData
                            objectName: "startEmpty:" + modelData.key
                            interactive: true
                            text: modelData.label
                            selected: startEmptyKinds.indexOf(modelData.key) >= 0
                            Accessible.role: Accessible.CheckBox
                            Accessible.checkable: true
                            Accessible.checked: selected
                            onClicked: flipStartEmpty(modelData.key)
                        }
                    }
                }
            }

            Divider { width: parent.width }
            // 5. Clear everything
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.trash
                title: qsTranslate("SettingsPage", "Clear all local history and caches")
                Button {
                    variant: "outline"
                    size: "sm"
                    iconPath: Icons.trash
                    text: qsTranslate("SettingsPage", "Clear everything…")
                    onClicked: clearEverythingSheet.open()
                }
            }
        }
    }
}
