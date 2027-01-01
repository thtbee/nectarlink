// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Control: both ways, mouse, keyboard and Deck.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property Component controlExtra

    settingsSection: "control"
    iconPath: page.category("control").icon
    title: page.sectionTitle("control")
    subtitle: page.category("control").subtitle
    groupLabel: page.groupLabelFor("control")
    onePage: page.onePage
    shown: page.sectionShown("control")
    isNew: page.newSections.indexOf("control") >= 0
    chipKind: page.statusOf("control").kind
    chipText: page.statusOf("control").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("control")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            rows: page.featureRows.control
            extra: controlExtra
            onOpenPermissions: page.showSection("permissions")
        }

        // Phones unpaired since that can still answer this PC's administrator
        // prompts: unpairing couldn't take that away without Windows' permission.
        Card {
            id: promptsLeftCard
            objectName: "promptsLeftCard"
            // Follows the devices too: a phone that unpairs itself shows up at once.
            readonly property int count: Qt.platform.os === "windows" && AppController.togglesRevision >= 0
                                         && DeviceList.revision >= 0 && DeviceList.count >= 0
                                         ? AppController.secureDesktopOrphans() : 0
            property bool failed: false
            visible: count > 0
            width: parent.width
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.shield
                title: qsTranslate("SettingsPage", "Unpaired phones can still answer administrator prompts")
                description: promptsLeftCard.failed
                    ? qsTranslate("SettingsPage", "Nothing was removed. Windows has to allow it.")
                    : qsTranslate("SettingsPage", "Windows asks for permission to remove them.")
                Button {
                    objectName: "promptsLeftRemove"
                    size: "sm"
                    variant: "tonal"
                    text: qsTranslate("SettingsPage", "Remove")
                    onClicked: {
                        promptsLeftCard.failed = false
                        AppController.removeSecureDesktopOrphans()
                    }
                }
            }
            Connections {
                target: AppController
                function onSecureDesktopResult(device, result) {
                    if (device === "orphans")
                        promptsLeftCard.failed = result !== "ok"
                }
            }
        }

        // macOS Accessibility permission, required for incoming mouse and keyboard control.
        Card {
            id: macAccessibilityCard
            readonly property bool platformExcluded: !page.onMac
            visible: !platformExcluded
            width: parent.width
            property bool granted: page.onMac ? AppController.accessibilityGranted() : true
            Timer {
                interval: 2000
                repeat: true
                running: page.onMac && page.active && page.sectionShown("control") && !macAccessibilityCard.granted
                onTriggered: macAccessibilityCard.granted = AppController.accessibilityGranted()
            }
            Connections {
                target: page
                function onActiveChanged() {
                    if (page.onMac && page.active)
                        macAccessibilityCard.granted = AppController.accessibilityGranted()
                }
            }
            ListRow {
                objectName: "macAccessibilityRow"
                readonly property bool platformExcluded: !page.onMac
                width: parent.width
                iconPath: StrokeIcons.settingsShield
                // As this macOS calls it: renamed in 27.0 and again in 27.3.
                readonly property string pane: AppController.macInputPane()
                title: qsTranslate("SettingsPage", "Mouse and keyboard permission")
                description: macAccessibilityCard.granted
                    ? qsTranslate("SettingsPage", "Allowed. Other devices can move this Mac's pointer and type here.")
                    : pane === "protection_override"
                    ? qsTranslate("SettingsPage", "Needed so another PC or phone can move this Mac's pointer and type here. In System Settings › Privacy & Security › System & App Protection Override, add NectarLink with + and choose Override System Protections.")
                    : pane === "device_control"
                    ? qsTranslate("SettingsPage", "Needed so another PC or phone can move this Mac's pointer and type here. Turn on NectarLink in System Settings › Privacy & Security › Device Control and Data Access.")
                    : qsTranslate("SettingsPage", "Needed so another PC or phone can move this Mac's pointer and type here. Turn on NectarLink in System Settings › Privacy & Security › Accessibility.")
                Row {
                    spacing: 10
                    Row {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: macAccessibilityCard.granted
                        spacing: 6
                        StatusDot {
                            anchors.verticalCenter: parent.verticalCenter
                            online: true
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            muted: true
                            text: qsTranslate("SettingsPage", "Allowed")
                        }
                    }
                    Button {
                        objectName: "macAccessibilityAllowButton"
                        anchors.verticalCenter: parent.verticalCenter
                        visible: !macAccessibilityCard.granted
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Allow…")
                        onClicked: AppController.openAccessibilitySettings()
                    }
                }
            }
        }

        // OBS Studio, for Deck tiles that run "obs:" commands.
        Card {
            id: obsCard
            width: parent.width
            property bool hasPassword: Preferences.obsHasPassword()
            function saveTyped() {
                Preferences.saveObs(parseInt(obsPortEdit.text), obsPasswordEdit.text, obsPasswordEdit.text.length > 0)
                obsPasswordEdit.text = ""
                obsCard.hasPassword = Preferences.obsHasPassword()
            }
            Column {
                width: parent.width
                spacing: 12
                Glides {}
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.terminal
                    title: qsTranslate("SettingsPage", "OBS Studio")
                    description: qsTranslate("SettingsPage", "For Deck tiles that run obs: commands. Turn on OBS's WebSocket server in Tools › WebSocket Server Settings.")
                }
                Row {
                    spacing: 10
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        role: "bodySmall"
                        muted: true
                        text: qsTranslate("SettingsPage", "Port")
                    }
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 76
                        height: 32
                        radius: Theme.radiusSm
                        color: Theme.surfaceContainerHighest
                        border.width: obsPortEdit.activeFocus ? 2 : 1
                        border.color: obsPortEdit.activeFocus ? Theme.primary : Theme.outlineVariant
                        Field {
                            id: obsPortEdit
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            verticalAlignment: TextInput.AlignVCenter
                            horizontalAlignment: TextInput.AlignHCenter
                            font.family: Theme.fontMono
                            font.pixelSize: Theme.textPx(12)
                            text: String(Preferences.obsPort())
                            validator: IntValidator { bottom: 1024; top: 65535 }
                            Accessible.name: qsTranslate("SettingsPage", "OBS WebSocket port")
                        }
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        role: "bodySmall"
                        muted: true
                        text: qsTranslate("SettingsPage", "Password")
                    }
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 180
                        height: 32
                        radius: Theme.radiusSm
                        color: Theme.surfaceContainerHighest
                        border.width: obsPasswordEdit.activeFocus ? 2 : 1
                        border.color: obsPasswordEdit.activeFocus ? Theme.primary : Theme.outlineVariant
                        Field {
                            id: obsPasswordEdit
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            verticalAlignment: TextInput.AlignVCenter
                            font.pixelSize: Theme.textPx(12)
                            echoMode: TextInput.Password
                            passwordCharacter: "\u2022"
                            Accessible.name: qsTranslate("SettingsPage", "OBS WebSocket password")
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                width: parent.width
                                visible: Theme.hintShown(obsPasswordEdit) && !obsPasswordEdit.activeFocus
                                role: "bodySmall"
                                muted: true
                                text: obsCard.hasPassword ? qsTranslate("SettingsPage", "Saved") : qsTranslate("SettingsPage", "None")
                            }
                        }
                    }
                }
                Txt {
                    objectName: "obsPortProblem"
                    width: parent.width
                    visible: !obsPortEdit.acceptableInput
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    color: Theme.error
                    text: qsTranslate("SettingsPage", "The port is a number from 1024 to 65535.")
                }
                Row {
                    spacing: 8
                    Button {
                        objectName: "obsSave"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Save")
                        enabled: obsPortEdit.acceptableInput
                        onClicked: obsCard.saveTyped()
                    }
                    Button {
                        size: "sm"
                        variant: "tonal"
                        text: qsTranslate("SettingsPage", "Test connection")
                        enabled: obsPortEdit.acceptableInput
                        // It tests what's typed, so that's saved first.
                        onClicked: {
                            obsCard.saveTyped()
                            Preferences.testObs()
                        }
                    }
                    Button {
                        size: "sm"
                        variant: "tonal"
                        visible: obsCard.hasPassword
                        text: qsTranslate("SettingsPage", "Remove password")
                        onClicked: {
                            Preferences.saveObs(Preferences.obsPort(), "", true)
                            obsCard.hasPassword = Preferences.obsHasPassword()
                        }
                    }
                }
            }
        }
    }
}
