// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Files: both ways, folder sync and sending.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand receivedFolderPicker
    required property OnDemand recordingsFolderPicker
    required property OnDemand phonesFolderPicker
    required property OnDemand folderSyncSheet

    settingsSection: "files"
    iconPath: page.category("files").icon
    title: page.sectionTitle("files")
    subtitle: page.category("files").subtitle
    groupLabel: page.groupLabelFor("files")
    onePage: page.onePage
    shown: page.sectionShown("files")
    isNew: page.newSections.indexOf("files") >= 0
    chipKind: page.statusOf("files").kind
    chipText: page.statusOf("files").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("files")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            rows: page.featureRows.files
            uses: ["storage"]
            onOpenPermissions: page.showSection("permissions")
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Glides {}
                Txt { text: qsTranslate("SettingsPage", "Sending and receiving"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.send
                    title: Qt.platform.os === "windows" ? qsTranslate("SettingsPage", "File Explorer Send to")
                        : Qt.platform.os === "osx" ? qsTranslate("SettingsPage", "Finder Send to") : qsTranslate("SettingsPage", "File manager Send to")
                    description: Qt.platform.os === "osx"
                        ? qsTranslate("SettingsPage", "Not on macOS yet.")
                        : qsTranslate("SettingsPage", "Send files from right-click menu.")
                    opacity: Qt.platform.os === "osx" ? 0.5 : 1.0
                    Toggle {
                        label: Qt.platform.os === "windows" ? qsTranslate("SettingsPage", "File Explorer Send to")
                            : Qt.platform.os === "osx" ? qsTranslate("SettingsPage", "Finder Send to") : qsTranslate("SettingsPage", "File manager Send to")
                        enabled: Qt.platform.os !== "osx"
                        checked: Preferences.sendToMenu
                        onToggled: (on) => Preferences.sendToMenu = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    newKey: "screen-edge-drop"
                    iconPath: Icons.file
                    title: qsTranslate("SettingsPage", "Screen-edge file drop")
                    description: Qt.platform.os === "windows"
                        ? qsTranslate("SettingsPage", "Drag files to the edge of the screen and drop them there.")
                        : qsTranslate("SettingsPage", "Windows only.")
                    opacity: Qt.platform.os === "windows" ? 1.0 : 0.5
                    Toggle {
                        label: qsTranslate("SettingsPage", "Screen-edge file drop")
                        enabled: Qt.platform.os === "windows"
                        checked: Preferences.screenEdgeDrop
                        onToggled: (on) => Preferences.screenEdgeDrop = on
                    }
                }
                Divider {
                    width: parent.width
                    visible: Qt.platform.os === "windows" && Preferences.screenEdgeDrop
                }
                ListRow {
                    width: parent.width
                    readonly property bool platformExcluded: Qt.platform.os !== "windows"
                    visible: !platformExcluded && Preferences.screenEdgeDrop
                    title: qsTranslate("SettingsPage", "Drop edge")
                    Segmented {
                        options: [
                            { value: "left", label: qsTranslate("SettingsPage", "Left edge") },
                            { value: "right", label: qsTranslate("SettingsPage", "Right edge") }
                        ]
                        value: Preferences.screenEdgeDropSide
                        onPicked: (val) => Preferences.screenEdgeDropSide = val
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    objectName: "receivedFolderRow"
                    width: parent.width
                    newKey: "received-folder"
                    stackBelow: true
                    iconPath: StrokeIcons.download
                    title: qsTranslate("SettingsPage", "Save received files in")
                    description: Preferences.receivedFolderUnavailable
                        ? qsTranslate("SettingsPage", "The folder you chose isn't available, so files are saved in %1 for now.").arg(Preferences.receivedFolder)
                        : Preferences.receivedFolder
                    Row {
                        spacing: 8
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: !Preferences.receivedFolderIsDefault
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Reset to default")
                            onClicked: Preferences.resetReceivedFolder()
                        }
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Choose folder")
                            Accessible.name: qsTranslate("SettingsPage", "Choose where received files are saved")
                            onClicked: receivedFolderPicker.open()
                        }
                    }
                }
                // Out of the home folder, search tools don't go through the phone (#1835).
                Divider {
                    width: parent.width
                    visible: phonesFolderRow.visible
                }
                ListRow {
                    id: phonesFolderRow
                    objectName: "phonesFolderRow"
                    width: parent.width
                    visible: Qt.platform.os === "linux"
                    stackBelow: true
                    iconPath: StrokeIcons.folder
                    title: qsTranslate("SettingsPage", "Show the phones' folders in")
                    description: Preferences.phonesFolderNeeds !== "" ? Preferences.phonesFolderNeeds
                        : Preferences.phonesFolderUnavailable
                        ? qsTranslate("SettingsPage", "The folder you chose isn't available, so the phones' folders are in %1 for now.").arg(Preferences.phonesFolder)
                        : Preferences.phonesFolderIsDefault
                        ? qsTranslate("SettingsPage", "%1. If search tools keep reading the phone, choose a folder outside your home folder.").arg(Preferences.phonesFolder)
                        : Preferences.phonesFolder
                    Row {
                        spacing: 8
                        Button {
                            objectName: "resetPhonesFolder"
                            anchors.verticalCenter: parent.verticalCenter
                            visible: !Preferences.phonesFolderIsDefault
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Reset to default")
                            onClicked: Preferences.resetPhonesFolder()
                        }
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Choose folder")
                            Accessible.name: qsTranslate("SettingsPage", "Choose where the phones' folders are shown")
                            onClicked: phonesFolderPicker.open()
                        }
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.openExternal
                    title: qsTranslate("SettingsPage", "Open files shared from the phone")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Open files shared from the phone")
                        checked: Preferences.openSharedFiles
                        onToggled: (on) => Preferences.openSharedFiles = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.copy
                    title: qsTranslate("SettingsPage", "Copy received files")
                    description: Format.withKeys(qsTranslate("SettingsPage", "Paste them anywhere with Ctrl+V."))
                    Toggle {
                        label: qsTranslate("SettingsPage", "Copy received files")
                        checked: Preferences.clipboardAutoCopyReceivedFiles
                        onToggled: (on) => Preferences.clipboardAutoCopyReceivedFiles = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.globe
                    title: qsTranslate("SettingsPage", "LocalSend on local network")
                    description: qsTranslate("SettingsPage", "Share with nearby LocalSend devices without pairing.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "LocalSend on local network")
                        checked: HomeDiscovery.localsendEnabled
                        onToggled: (on) => HomeDiscovery.toggleLocalsend(on)
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "Saved from the phone"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    id: recordingsRow
                    width: parent.width
                    stackBelow: true
                    iconPath: StrokeIcons.mic
                    title: qsTranslate("SettingsPage", "Voice recordings")
                    description: Preferences.recordingsFolder
                    Flow {
                        width: recordingsRow.fullRoom
                        spacing: 8
                        Segmented {
                            options: [
                                { value: "m4a", label: "M4A" },
                                { value: "mp3", label: "MP3" },
                                { value: "wav", label: "WAV" },
                                { value: "flac", label: "FLAC" }
                            ]
                            value: Preferences.recordingsFormat
                            onPicked: (value) => Preferences.recordingsFormat = value
                        }
                        Button {
                            visible: !Preferences.recordingsFolderIsDefault
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Reset")
                            onClicked: Preferences.resetRecordingsFolder()
                        }
                        Button {
                            variant: "tonal"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Choose folder")
                            onClicked: recordingsFolderPicker.open()
                        }
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Glides {}
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.folder
                    title: qsTranslate("SettingsPage", "Synced folders")
                    description: qsTranslate("SettingsPage", "Keeps folders on the phone and this PC the same, one way or both ways.")
                    Row {
                        spacing: 8
                        Button {
                            variant: "text"
                            size: "sm"
                            iconPath: Icons.refresh
                            text: qsTranslate("SettingsPage", "Sync now")
                            onClicked: Preferences.syncFoldersNow()
                        }
                        Button {
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.plus
                            text: qsTranslate("SettingsPage", "Add folder")
                            // For the phone selected in the app: a rule needs one.
                            readonly property string phoneId: DeviceList.count > 0
                                ? DeviceList.deviceIdAt(Math.min(Math.max(0, AppController.currentDevice), DeviceList.count - 1)) || ""
                                : ""
                            enabled: phoneId.length > 0
                                onClicked: folderSyncSheet.load().openFor(phoneId)
                        }
                    }
                }
                Repeater {
                    model: SyncModel { rows: page.folderSyncRules.map(r => r.id) }
                    delegate: Column {
                        id: syncRuleDelegate
                        required property string rid
                        readonly property var rule: page.folderSyncRules.find(r => r.id === rid) || ({})
                        // What its last sync left undone, or why it's paused.
                        readonly property var note: page.folderSyncNotes[rule.id] || ({})
                        width: parent.width
                        Divider { width: parent.width }
                        ListRow {
                            objectName: "syncRuleRow:" + syncRuleDelegate.rule.id
                            width: parent.width
                            iconPath: StrokeIcons.folder
                            title: syncRuleDelegate.rule.phoneFolder + (syncRuleDelegate.rule.mode === "two_way" ? " ⇄ " : syncRuleDelegate.rule.mode === "one_way_pc_to_phone" ? " ← " : " → ") + syncRuleDelegate.rule.pcFolder
                            readonly property string baseDescription: syncRuleDelegate.rule.mode === "two_way" && syncRuleDelegate.rule.removeDeleted ? qsTranslate("SettingsPage", "Two-way sync · conflict copies kept · deletions go across")
                                : syncRuleDelegate.rule.mode === "two_way" ? qsTranslate("SettingsPage", "Two-way sync · conflict copies kept")
                                : syncRuleDelegate.rule.mode === "one_way_pc_to_phone" ? qsTranslate("SettingsPage", "One-way · PC to phone")
                                : syncRuleDelegate.rule.removeDeleted ? qsTranslate("SettingsPage", "One-way · phone to PC · removes files deleted on the phone")
                                : qsTranslate("SettingsPage", "One-way · phone to PC")
                            readonly property int ignoreCount: (syncRuleDelegate.rule.ignorePatterns || []).filter(p => String(p).trim().length > 0 && !String(p).trim().startsWith("#")).length
                            readonly property bool includesDotfiles: Boolean(syncRuleDelegate.rule.includeDotfiles)
                            description: baseDescription
                                + (ignoreCount > 0 ? " · " + (ignoreCount === 1 ? qsTranslate("SettingsPage", "1 ignore pattern") : qsTranslate("SettingsPage", "%n ignore patterns", "", ignoreCount)) : "")
                                + (includesDotfiles ? " · " + qsTranslate("SettingsPage", "dotfiles included") : "")
                            reason: syncRuleDelegate.note.text || ""
                            reasonMuted: !syncRuleDelegate.note.warn
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    iconPath: Icons.edit
                                    text: qsTranslate("SettingsPage", "Edit")
                                        onClicked: folderSyncSheet.load().openToEdit(syncRuleDelegate.rule)
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    iconPath: Icons.trash
                                    text: qsTranslate("SettingsPage", "Remove")
                                    onClicked: Preferences.removeFolderSyncRule(syncRuleDelegate.rule.id)
                                }
                                Toggle {
                                    objectName: "syncRuleToggle:" + syncRuleDelegate.rule.id
                                    anchors.verticalCenter: parent.verticalCenter
                                    label: syncRuleDelegate.rule.phoneFolder
                                    checked: Boolean(syncRuleDelegate.rule.enabled)
                                    onToggled: (on) => Preferences.setFolderSyncRuleEnabled(syncRuleDelegate.rule.id, on)
                                }
                            }
                        }
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.history
                    title: qsTranslate("SettingsPage", "Check synced folders every")
                    description: qsTranslate("SettingsPage", "Shorter uses more of the phone's battery.")
                    Segmented {
                        objectName: "folderSyncIntervalSegmented"
                        options: [
                            { value: "5", label: qsTranslate("SettingsPage", "5 s") },
                            { value: "15", label: qsTranslate("SettingsPage", "15 s") },
                            { value: "30", label: qsTranslate("SettingsPage", "30 s") },
                            { value: "60", label: qsTranslate("SettingsPage", "1 min") },
                            { value: "300", label: qsTranslate("SettingsPage", "5 min") },
                            { value: "900", label: qsTranslate("SettingsPage", "15 min") }
                        ]
                        value: String(Preferences.folderSyncIntervalSecs)
                        onPicked: (secs) => Preferences.folderSyncIntervalSecs = Number(secs)
                    }
                }
            }
        }

        Card {
            width: parent.width
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.wifi
                title: qsTranslate("SettingsPage", "Sync on Wi-Fi only")
                description: qsTranslate("SettingsPage", "Folder sync and photo backup don't use the phone's mobile data.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Sync on Wi-Fi only")
                    checked: Preferences.syncWifiOnly
                    onToggled: (on) => Preferences.syncWifiOnly = on
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "This PC's folders on your phones"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.folder
                    title: qsTranslate("SettingsPage", "Your PC in your pocket")
                    description: qsTranslate("SettingsPage", "Let your devices look at and download from Downloads, Documents, Desktop and Pictures. Turn on “See this PC's folders” for each one.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Your PC in your pocket")
                        checked: Preferences.sharePcStorage
                        onToggled: (on) => Preferences.sharePcStorage = on
                    }
                }
            }
        }
    }
}
