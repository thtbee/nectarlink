// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Photos: recent photos and backup.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand photoBackupFolderPicker

    settingsSection: "photos"
    iconPath: page.category("photos").icon
    title: page.sectionTitle("photos")
    subtitle: page.category("photos").subtitle
    groupLabel: page.groupLabelFor("photos")
    onePage: page.onePage
    shown: page.sectionShown("photos")
    isNew: page.newSections.indexOf("photos") >= 0
    chipKind: page.statusOf("photos").kind
    chipText: page.statusOf("photos").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("photos")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            kinds: ["phone", "tablet"]
            rows: page.featureRows.photos
            uses: ["photos"]
            onOpenPermissions: page.showSection("permissions")
        }

        // Only an iPhone takes its photos as HEIC and makes a JPEG as large of one.
        Card {
            objectName: "iphonePhotosCard"
            width: parent.width
            visible: settingsLogic.devices.some(d => d.os === Iphone.os && !Iphone.out(AppController.capsRevision >= 0
                ? AppController.featureState(d.id, "files.recent_photos") : null))
            ListRow {
                width: parent.width
                iconPath: Icons.photo
                title: qsTranslate("SettingsPage", "Save iPhone photos as JPEG")
                description: qsTranslate("SettingsPage", "An iPhone takes photos as HEIC, which many Windows apps don't open. The iPhone makes a JPEG of the same size when you save one here. Moving keeps the original.")
                Toggle {
                    objectName: "iphonePhotosAsJpeg"
                    label: qsTranslate("SettingsPage", "Save iPhone photos as JPEG")
                    checked: Preferences.iphonePhotosAsJpeg
                    onToggled: (on) => Preferences.iphonePhotosAsJpeg = on
                }
            }
        }

        // Photo backup: every album, by year and month, never deleting.
        Card {
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: Icons.photo
                    title: qsTranslate("SettingsPage", "Photo backup")
                    description: qsTranslate("SettingsPage", "Copies new photos from every album into a folder on this PC, by year and month. Nothing is deleted, here or on the phone. Needs only the phone's photos permission.")
                }
                Repeater {
                    // By id: the status changes with every file copied, and rebuilding
                    // the rows would drop a click on a switch.
                    model: page.backupPhoneIds ? page.backupPhoneIds.split(",") : []
                    delegate: Column {
                        id: backupDelegate
                        required property string modelData
                        readonly property var phone: page.backupPhones.find((p) => p.id === modelData) || ({})
                        width: parent.width
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.phone
                            title: backupDelegate.phone.name
                            description: backupDelegate.phone.status
                            Toggle {
                                label: qsTranslate("SettingsPage", "Back up photos from %1").arg(backupDelegate.phone.name)
                                checked: Boolean(backupDelegate.phone.enabled)
                                onToggled: (on) => PhotoBackup.setEnabled(backupDelegate.phone.id, on)
                            }
                        }
                        ListRow {
                            width: parent.width
                            visible: Boolean(backupDelegate.phone.enabled)
                            iconPath: StrokeIcons.folder
                            title: backupDelegate.phone.folder
                            description: qsTranslate("SettingsPage", "Backup folder")
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    text: qsTranslate("SettingsPage", "Open")
                                    onClicked: PhotoBackup.openFolder(backupDelegate.phone.id)
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "tonal"
                                    size: "sm"
                                    text: qsTranslate("SettingsPage", "Choose folder")
                                    onClicked: {
                                            const picker = photoBackupFolderPicker.load()
                                            picker.deviceId = backupDelegate.phone.id
                                            picker.open()
                                    }
                                }
                            }
                        }
                        ListRow {
                            objectName: "backUpAgainRow:" + backupDelegate.modelData
                            width: parent.width
                            visible: Boolean(backupDelegate.phone.enabled) && backupDelegate.phone.done > 0
                            iconPath: StrokeIcons.history
                            title: qsTranslate("SettingsPage", "Back up everything again")
                            description: qsTranslate("SettingsPage", "For a folder you moved or emptied. What's still in it isn't copied twice.")
                            Button {
                                variant: "text"
                                size: "sm"
                                text: qsTranslate("SettingsPage", "Start again")
                                enabled: Boolean(backupDelegate.phone.online)
                                onClicked: PhotoBackup.backUpAgain(backupDelegate.phone.id)
                            }
                        }
                        ListRow {
                            width: parent.width
                            visible: Boolean(backupDelegate.phone.enabled)
                            iconPath: StrokeIcons.video
                            title: qsTranslate("SettingsPage", "Include videos")
                            description: qsTranslate("SettingsPage", "Videos can be large. Copied one at a time, so a lost connection costs at most one file.")
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    iconPath: Icons.refresh
                                    text: qsTranslate("SettingsPage", "Back up now")
                                    enabled: Boolean(backupDelegate.phone.online)
                                    onClicked: PhotoBackup.backUpNow(backupDelegate.phone.id)
                                }
                                Toggle {
                                    anchors.verticalCenter: parent.verticalCenter
                                    label: qsTranslate("SettingsPage", "Include videos")
                                    checked: Boolean(backupDelegate.phone.videos)
                                    onToggled: (on) => PhotoBackup.setVideos(backupDelegate.phone.id, on)
                                }
                            }
                        }
                    }
                }
            }
        }

        RelatedLink {
            text: qsTranslate("SettingsPage", "Sync on Wi-Fi only is in")
            linkText: page.sectionTitle("files")
            onActivated: page.showSection("files")
        }
    }
}
