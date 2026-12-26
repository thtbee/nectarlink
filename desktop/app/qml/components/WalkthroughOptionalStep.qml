// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 6: optional setup.
ColumnLayout {
    required property Item walkthrough

    Layout.fillWidth: true
    spacing: 12
    visible: walkthrough.step === 5

    // 1. Windows notifications
    Rectangle {
        Layout.fillWidth: true
        implicitWidth: 520
        implicitHeight: toastRow.implicitHeight + 24
        radius: Theme.radiusMd
        color: Theme.cardColor
        border.width: 1
        border.color: Theme.outlineVariant

        RowLayout {
            id: toastRow
            anchors.fill: parent
            anchors.margins: 12
            spacing: 12

            Rectangle {
                Layout.preferredWidth: 34
                Layout.preferredHeight: 34
                implicitWidth: 34
                implicitHeight: 34
                radius: 10
                color: Theme.primaryContainer

                Icon {
                    anchors.centerIn: parent
                    name: Icons.bell
                    size: 20
                    color: Theme.primaryContainerContent
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                Txt {
                    Layout.fillWidth: true
                    text: Qt.platform.os === "windows" ? qsTranslate("WalkthroughPage", "Windows notifications") : qsTranslate("WalkthroughPage", "Desktop notifications")
                    role: "title"
                }

                Txt {
                    Layout.fillWidth: true
                    text: Qt.platform.os === "osx"
                        ? qsTranslate("WalkthroughPage", "macOS asks the first time NectarLink shows one. Change it any time in System Settings › Notifications.")
                        : Appearance.toastsEnabled
                        ? (Qt.platform.os === "linux"
                            ? qsTranslate("WalkthroughPage", "Enabled in desktop notification settings.")
                            : qsTranslate("WalkthroughPage", "Enabled in Windows Settings."))
                        : (Qt.platform.os === "linux"
                            ? qsTranslate("WalkthroughPage", "Notifications are muted or Do Not Disturb is active.")
                            : qsTranslate("WalkthroughPage", "Notifications are off for NectarLink in Windows Settings."))
                    role: "caption"
                    color: Theme.surfaceContentVariant
                    wrapMode: Text.WordWrap
                }
            }

            RowLayout {
                spacing: 8

                Button {
                    text: qsTranslate("WalkthroughPage", "Windows Settings")
                    variant: "tonal"
                    size: "sm"
                    visible: !Appearance.toastsEnabled && Qt.platform.os === "windows"
                    Accessible.name: qsTranslate("WalkthroughPage", "Open Windows notification settings")
                    onClicked: Qt.openUrlExternally("ms-settings:notifications")
                }

                Button {
                    text: qsTranslate("WalkthroughPage", "Recheck")
                    iconPath: Icons.refresh
                    variant: "text"
                    size: "sm"
                    Accessible.name: qsTranslate("WalkthroughPage", "Recheck notification status")
                    onClicked: Appearance.refreshToastsEnabled()
                }
            }
        }
    }

    // 2. Start with Windows
    Rectangle {
        Layout.fillWidth: true
        implicitWidth: 520
        implicitHeight: startupRow.implicitHeight + 24
        radius: Theme.radiusMd
        color: Theme.cardColor
        border.width: 1
        border.color: Theme.outlineVariant

        RowLayout {
            id: startupRow
            anchors.fill: parent
            anchors.margins: 12
            spacing: 12

            Rectangle {
                Layout.preferredWidth: 34
                Layout.preferredHeight: 34
                implicitWidth: 34
                implicitHeight: 34
                radius: 10
                color: Theme.primaryContainer

                Icon {
                    anchors.centerIn: parent
                    name: Icons.power
                    size: 20
                    color: Theme.primaryContainerContent
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                Txt {
                    Layout.fillWidth: true
                    text: Qt.platform.os === "windows" ? qsTranslate("WalkthroughPage", "Start with Windows") : qsTranslate("WalkthroughPage", "Start at login")
                    role: "title"
                }

                Txt {
                    Layout.fillWidth: true
                    text: Qt.platform.os === "osx"
                        ? qsTranslate("WalkthroughPage", "Keep NectarLink ready in the menu bar when you log in.")
                        : qsTranslate("WalkthroughPage", "Keep NectarLink ready in the system tray when you sign in.")
                    role: "caption"
                    color: Theme.surfaceContentVariant
                    wrapMode: Text.WordWrap
                }
            }

            Toggle {
                id: startSwitch
                label: Qt.platform.os === "windows" ? qsTranslate("WalkthroughPage", "Start with Windows") : qsTranslate("WalkthroughPage", "Start at login")
                checked: Preferences.startWithWindows
                onToggled: next => Preferences.startWithWindows = next
                // The system refused it: the setting is back, the switch says why.
                Connections {
                    target: Preferences
                    function onSwitchFailed(key, reason) {
                        if (key === "startWithWindows")
                            startSwitch.reject(reason)
                    }
                }
            }
        }
    }

    // 3. Firewall and network check
    Rectangle {
        Layout.fillWidth: true
        implicitWidth: 520
        implicitHeight: firewallCol.implicitHeight + 24
        radius: Theme.radiusMd
        color: Theme.cardColor
        border.width: 1
        border.color: Theme.outlineVariant

        ColumnLayout {
            id: firewallCol
            anchors.fill: parent
            anchors.margins: 12
            spacing: 10

            RowLayout {
                Layout.fillWidth: true
                spacing: 12

                Rectangle {
                    Layout.preferredWidth: 34
                    Layout.preferredHeight: 34
                    implicitWidth: 34
                    implicitHeight: 34
                    radius: 10
                    color: Theme.primaryContainer

                    Icon {
                        anchors.centerIn: parent
                        name: Icons.bolt
                        size: 20
                        color: Theme.primaryContainerContent
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2

                    Txt {
                        Layout.fillWidth: true
                        text: Qt.platform.os === "osx"
                            ? qsTranslate("WalkthroughPage", "Network check")
                            : qsTranslate("WalkthroughPage", "Firewall and network check")
                        role: "title"
                    }

                    Txt {
                        Layout.fillWidth: true
                        text: walkthrough.doctorSummaryLabel
                        role: "caption"
                        color: Theme.surfaceContentVariant
                        wrapMode: Text.WordWrap
                    }
                }

                Button {
                    text: Diagnostics.doctorBusy ? qsTranslate("WalkthroughPage", "Checking…") : qsTranslate("WalkthroughPage", "Connection Doctor")
                    iconPath: Icons.bolt
                    variant: "tonal"
                    size: "sm"
                    enabled: !Diagnostics.doctorBusy
                    Accessible.name: qsTranslate("WalkthroughPage", "Run firewall and network check")
                    onClicked: Diagnostics.runDoctor()
                }
            }
        }
    }
}
