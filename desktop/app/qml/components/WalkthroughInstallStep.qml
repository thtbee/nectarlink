// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 3: install NectarLink on the phone.
ColumnLayout {
    required property Item walkthrough

    Layout.fillWidth: true
    spacing: 12
    visible: walkthrough.step === 2

    Rectangle {
        Layout.fillWidth: true
        implicitWidth: 520
        implicitHeight: releaseCol.implicitHeight + 28
        radius: Theme.radiusMd
        color: Theme.surfaceContainerLow
        border.width: 1
        border.color: Theme.outlineVariant

        ColumnLayout {
            id: releaseCol
            anchors.fill: parent
            anchors.margins: 14
            spacing: 10

            RowLayout {
                Layout.fillWidth: true
                spacing: 10

                Icon {
                    name: Icons.download
                    size: 20
                    color: Theme.primary
                }

                Txt {
                    Layout.fillWidth: true
                    text: qsTranslate("WalkthroughPage", "Option 1: Download the Android APK (Android 8.0+)")
                    role: "title"
                    wrapMode: Text.WordWrap
                }
            }

            Txt {
                Layout.fillWidth: true
                text: qsTranslate("WalkthroughPage", "Open the latest GitHub Release on your phone or copy the release link.")
                role: "caption"
                color: Theme.surfaceContentVariant
                wrapMode: Text.WordWrap
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8

                Button {
                    text: qsTranslate("WalkthroughPage", "Open release page")
                    iconPath: Icons.openExternal
                    variant: "tonal"
                    size: "sm"
                    Accessible.name: qsTranslate("WalkthroughPage", "Open Android release page in browser")
                    onClicked: Links.open("latestRelease")
                }

                Button {
                    id: copyUrlBtn
                    property bool copied: false
                    text: copied ? qsTranslate("WalkthroughPage", "Copied link") : qsTranslate("WalkthroughPage", "Copy link")
                    iconPath: copied ? Icons.check : Icons.copy
                    variant: "outline"
                    size: "sm"
                    Accessible.name: qsTranslate("WalkthroughPage", "Copy Android release URL")
                    onClicked: {
                        AppController.copyText("https://github.com/thtbee/nectarlink/releases/latest")
                        copied = true
                        resetCopyUrlTimer.restart()
                    }
                    Timer {
                        id: resetCopyUrlTimer
                        interval: 2000
                        onTriggered: copyUrlBtn.copied = false
                    }
                }

                Item { Layout.fillWidth: true }
            }
        }
    }

    Rectangle {
        Layout.fillWidth: true
        implicitWidth: 520
        implicitHeight: adbCol.implicitHeight + 28
        radius: Theme.radiusMd
        color: Theme.surfaceContainerLow
        border.width: 1
        border.color: Theme.outlineVariant

        ColumnLayout {
            id: adbCol
            anchors.fill: parent
            anchors.margins: 14
            spacing: 10

            RowLayout {
                Layout.fillWidth: true
                spacing: 10

                Icon {
                    name: Icons.terminal
                    size: 20
                    color: Theme.primary
                }

                Txt {
                    Layout.fillWidth: true
                    text: qsTranslate("WalkthroughPage", "Option 2: Install over USB with ADB")
                    role: "title"
                    wrapMode: Text.WordWrap
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8

                Rectangle {
                    Layout.fillWidth: true
                    implicitWidth: 320
                    implicitHeight: 34
                    radius: Theme.radiusSm
                    color: Theme.surfaceContainer
                    border.width: 1
                    border.color: Theme.outlineVariant

                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        text: walkthrough.adbCommand
                        role: "code"
                        size: 12
                        elide: Text.ElideRight
                    }
                }

                Button {
                    id: copyAdbBtn
                    property bool copied: false
                    text: copied ? qsTranslate("WalkthroughPage", "Copied") : qsTranslate("WalkthroughPage", "Copy command")
                    iconPath: copied ? Icons.check : Icons.copy
                    variant: "tonal"
                    size: "sm"
                    Accessible.name: qsTranslate("WalkthroughPage", "Copy ADB install command")
                    onClicked: {
                        AppController.copyText(walkthrough.adbCommand)
                        copied = true
                        resetCopyAdbTimer.restart()
                    }
                    Timer {
                        id: resetCopyAdbTimer
                        interval: 2000
                        onTriggered: copyAdbBtn.copied = false
                    }
                }
            }
        }
    }
}
