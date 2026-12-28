// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Messages: texts and chats, read and reply.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand textsBackupSaver
    required property OnDemand clearOneSheet

    settingsSection: "messages"
    iconPath: page.category("messages").icon
    title: page.sectionTitle("messages")
    subtitle: page.category("messages").subtitle
    groupLabel: page.groupLabelFor("messages")
    onePage: page.onePage
    shown: page.sectionShown("messages")
    isNew: page.newSections.indexOf("messages") >= 0
    chipKind: page.statusOf("messages").kind
    chipText: page.statusOf("messages").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("messages")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            kinds: ["phone", "tablet"]
            rows: page.featureRows.messages
            uses: ["sms", "contacts"]
            onOpenPermissions: page.showSection("permissions")
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                // Mark read on the phone
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.messages
                    title: qsTranslate("SettingsPage", "Sync read state with the phone")
                    newKey: "mark-read-on-phone"
                    description: qsTranslate("SettingsPage", "Reading a conversation here marks it read on the phone, and marking it unread here marks it unread there. Messaging apps such as Google Messages keep their own state too, so their badge may not change.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Sync read state with the phone")
                        checked: Preferences.markReadOnPhone
                        onToggled: (on) => Preferences.markReadOnPhone = on
                    }
                }

                Divider { width: parent.width }

                // Show chat apps in Messages (#865)
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.messages
                    title: qsTranslate("SettingsPage", "Show chat apps in Messages")
                    description: qsTranslate("SettingsPage", "Include conversations from messaging apps like Telegram and WhatsApp alongside SMS. Notifications still appear when off.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Show chat apps in Messages")
                        checked: Preferences.showChatAppsInMessages
                        onToggled: (on) => Preferences.showChatAppsInMessages = on
                    }
                }
            }
        }

        // Texts and calls backup (#755): what each phone's backup holds, and saving it as a file.
        Card {
            width: parent.width
            visible: page.textsBackupPhoneIds.length > 0
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.history
                    objectName: "texts-backup"
                    title: qsTranslate("SettingsPage", "Texts and calls backup")
                    description: Qt.platform.os === "linux"
                        ? qsTranslate("SettingsPage", "New texts, picture messages and calls are copied once a day while the phone is connected, and kept on this PC where only your account's file permissions protect them. Nothing is changed or deleted on the phone. Save as file writes a copy you can keep anywhere.")
                        : qsTranslate("SettingsPage", "New texts, picture messages and calls are copied once a day while the phone is connected, and kept encrypted on this PC. Nothing is changed or deleted on the phone. Save as file writes a copy you can keep anywhere; that file isn't encrypted.")
                }
                Repeater {
                    // By id: the status changes as the backup reads, and rebuilding
                    // the rows would drop a click on a button.
                    model: page.textsBackupPhoneIds ? page.textsBackupPhoneIds.split(",") : []
                    delegate: Column {
                        id: textsDelegate
                        required property string modelData
                        readonly property var phone: page.textsBackupPhones.find((p) => p.id === modelData) || ({})
                        readonly property string lastText: phone.lastBackup > 0
                            ? qsTranslate("SettingsPage", "Last backup %1").arg(new Date(phone.lastBackup).toLocaleString(Qt.locale(), Locale.ShortFormat))
                            : ""
                        width: parent.width
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.phone
                            title: textsDelegate.phone.name
                            description: [textsDelegate.phone.status, textsDelegate.lastText, textsDelegate.phone.note]
                                .filter((t) => t && t.length > 0).join("\n")
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    iconPath: Icons.refresh
                                    text: qsTranslate("SettingsPage", "Back up now")
                                    visible: Boolean(textsDelegate.phone.allowed)
                                    enabled: Boolean(textsDelegate.phone.online) && !textsDelegate.phone.busy
                                    onClicked: TextsBackup.backUpNow(textsDelegate.phone.id)
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "tonal"
                                    size: "sm"
                                    text: qsTranslate("SettingsPage", "Save as file")
                                    visible: Boolean(textsDelegate.phone.exists)
                                    enabled: !textsDelegate.phone.busy
                                    onClicked: {
                                        const picker = textsBackupSaver.load()
                                        picker.deviceId = textsDelegate.phone.id
                                        picker.selectedFile = TextsBackup.suggestedFile(textsDelegate.phone.id,
                                            new Date().toLocaleDateString(Qt.locale(), "yyyy-MM-dd"))
                                        picker.open()
                                    }
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    text: qsTranslate("SettingsPage", "Delete")
                                    visible: Boolean(textsDelegate.phone.exists)
                                    enabled: !textsDelegate.phone.busy
                                    onClicked: {
                                        const id = textsDelegate.phone.id
                                        // Paired, its switch goes off too, or the next backup would copy it all again.
                                        const paired = Boolean(textsDelegate.phone.paired)
                                        clearOneSheet.load().ask(
                                            qsTranslate("SettingsPage", "Delete the backup of %1?").arg(textsDelegate.phone.name),
                                            paired
                                                ? qsTranslate("SettingsPage", "The copy of its texts, picture messages and calls on this PC is deleted for good, and Back up texts and calls is turned off for it. The phone keeps its own, and files you saved stay.")
                                                : qsTranslate("SettingsPage", "The copy of its texts, picture messages and calls on this PC is deleted for good. The phone keeps its own, and files you saved stay."),
                                            () => {
                                                if (paired)
                                                    AppController.setDeviceToggle(id, "backup", false)
                                                TextsBackup.deleteBackup(id)
                                            }, qsTranslate("SettingsPage", "Delete"))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Contacts backup (#1591): when each phone's last ran, and where its file is.
        Card {
            objectName: "contactsBackupCard"
            width: parent.width
            visible: page.contactsBackupPhoneIds.length > 0
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.person
                    objectName: "contacts-backup"
                    title: qsTranslate("SettingsPage", "Contacts backup")
                    description: qsTranslate("SettingsPage", "Contacts are checked once a day while the phone is connected. When they've changed, they're saved as a new vCard file, which other address books can import. The five newest files are kept in Documents, and they aren't encrypted.")
                }
                Repeater {
                    // By id, like the texts and calls backup's rows.
                    model: page.contactsBackupPhoneIds ? page.contactsBackupPhoneIds.split(",") : []
                    delegate: Column {
                        id: contactsDelegate
                        required property string modelData
                        readonly property var phone: page.contactsBackupPhones.find((p) => p.id === modelData) || ({})
                        readonly property string lastText: phone.lastBackup > 0
                            ? qsTranslate("SettingsPage", "Last backup %1").arg(new Date(phone.lastBackup).toLocaleString(Qt.locale(), Locale.ShortFormat))
                            : ""
                        width: parent.width
                        Divider { width: parent.width }
                        ListRow {
                            objectName: "contactsBackup:" + contactsDelegate.modelData
                            width: parent.width
                            iconPath: StrokeIcons.phone
                            title: contactsDelegate.phone.name
                            description: [contactsDelegate.phone.status, contactsDelegate.lastText, contactsDelegate.phone.note]
                                .filter((t) => t && t.length > 0).join("\n")
                            Row {
                                spacing: 8
                                Button {
                                    objectName: "contactsBackupNow:" + contactsDelegate.modelData
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    iconPath: Icons.refresh
                                    text: qsTranslate("SettingsPage", "Back up now")
                                    visible: Boolean(contactsDelegate.phone.allowed)
                                    enabled: Boolean(contactsDelegate.phone.online) && !contactsDelegate.phone.busy
                                    onClicked: ContactsBackup.backUpNow(contactsDelegate.phone.id)
                                }
                                Button {
                                    objectName: "contactsBackupShow:" + contactsDelegate.modelData
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "tonal"
                                    size: "sm"
                                    text: qsTranslate("SettingsPage", "Show in folder")
                                    visible: Boolean(contactsDelegate.phone.exists)
                                    onClicked: ContactsBackup.showFile(contactsDelegate.phone.id)
                                }
                            }
                        }
                    }
                }
            }
        }

        RelatedLink {
            text: qsTranslate("SettingsPage", "Copy one-time codes is in")
            linkText: page.sectionTitle("clipboard")
            onActivated: page.showSection("clipboard")
        }
    }
}
