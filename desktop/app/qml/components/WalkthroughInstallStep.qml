// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 3: install NectarLink on the phone.
ColumnLayout {
    required property Item walkthrough
    // The guided installer, once asked for.
    property bool overUsb: false
    onVisibleChanged: if (!visible) overUsb = false

    Layout.fillWidth: true
    spacing: 12
    visible: walkthrough.step === 2

    Rectangle {
        Layout.fillWidth: true
        implicitWidth: 520
        implicitHeight: releaseCol.implicitHeight + 28
        radius: Theme.radiusMd
        color: Theme.cardColor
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
                    text: qsTranslate("WalkthroughPage", "Option 1: Download it on the phone (Android 8.0 or later)")
                    role: "title"
                    wrapMode: Text.WordWrap
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 14

                QrCode {
                    id: releaseCode
                    // The download page's address, for the phone's camera.
                    readonly property var code: JSON.parse(Pairing.installQr())
                    Layout.preferredWidth: 116
                    Layout.preferredHeight: 116
                    visible: code.path.length > 0
                    path: code.path
                    modules: code.size
                    Accessible.role: Accessible.Graphic
                    Accessible.name: qsTranslate("WalkthroughPage", "QR code of the download page")
                }

                Txt {
                    Layout.fillWidth: true
                    text: qsTranslate("WalkthroughPage", "Scan this with the phone's camera to open the download page there, then open the .apk file it downloads.")
                    role: "bodySmall"
                    color: Theme.surfaceContentVariant
                    wrapMode: Text.WordWrap
                }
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
                        AppController.copyText(Links.latestRelease)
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
        implicitHeight: usbCol.implicitHeight + 28
        radius: Theme.radiusMd
        color: Theme.cardColor
        border.width: 1
        border.color: Theme.outlineVariant

        ColumnLayout {
            id: usbCol
            anchors.fill: parent
            anchors.margins: 14
            spacing: 10

            RowLayout {
                Layout.fillWidth: true
                spacing: 10

                Icon {
                    name: Icons.usb
                    size: 20
                    color: Theme.primary
                }

                Txt {
                    Layout.fillWidth: true
                    text: qsTranslate("WalkthroughPage", "Option 2: Install it from this PC with a USB cable")
                    role: "title"
                    wrapMode: Text.WordWrap
                }
            }

            Txt {
                Layout.fillWidth: true
                visible: !usbPane.active
                text: qsTranslate("WalkthroughPage", "NectarLink downloads what it needs and guides you step by step.")
                role: "bodySmall"
                color: Theme.surfaceContentVariant
                wrapMode: Text.WordWrap
            }

            Button {
                objectName: "walkthroughUsbInstall"
                visible: !usbPane.active
                text: qsTranslate("WalkthroughPage", "Install over USB")
                iconPath: Icons.usb
                variant: "tonal"
                size: "sm"
                onClicked: overUsb = true
            }
        }
    }

    // Looks for phones and tools only while it's here (see PhoneInstallPane).
    Loader {
        id: usbPane
        objectName: "walkthroughUsbPane"
        Layout.fillWidth: true
        active: overUsb
        visible: active
        sourceComponent: PhoneInstallPane { width: usbPane.width }
    }
}
