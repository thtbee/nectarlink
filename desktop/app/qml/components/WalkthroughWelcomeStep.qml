// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 1: what NectarLink does.
ColumnLayout {
    required property Item walkthrough

    Layout.fillWidth: true
    spacing: 14
    visible: walkthrough.step === 0

    GridLayout {
        Layout.fillWidth: true
        columns: width >= 480 ? 2 : 1
        columnSpacing: 12
        rowSpacing: 12

        Repeater {
            model: [
                {
                    icon: Icons.bell,
                    title: qsTranslate("WalkthroughPage", "Notifications and calls"),
                    body: qsTranslate("WalkthroughPage", "Reply to notifications, read SMS threads, and answer calls from your PC.")
                },
                {
                    icon: Icons.send,
                    title: qsTranslate("WalkthroughPage", "Clipboard and Send files"),
                    body: qsTranslate("WalkthroughPage", "Copy text or images once, or drop files and folders to send them over your own Wi-Fi.")
                },
                {
                    icon: Icons.mirror,
                    title: qsTranslate("WalkthroughPage", "Mirroring, Camera, and Audio"),
                    body: qsTranslate("WalkthroughPage", "Stream your phone screen, use your phone as a webcam, or route PC audio.")
                },
                {
                    icon: Icons.lock,
                    title: qsTranslate("WalkthroughPage", "Between your own devices"),
                    body: qsTranslate("WalkthroughPage", "Your files and messages aren't stored in a cloud, and there's no account to make.")
                }
            ]

            delegate: Rectangle {
                required property var modelData
                Layout.fillWidth: true
                implicitWidth: 260
                implicitHeight: tileCol.implicitHeight + 24
                radius: Theme.radiusMd
                color: Theme.cardColor
                border.width: 1
                border.color: Theme.outlineVariant

                RowLayout {
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 12

                    Rectangle {
                        Layout.preferredWidth: 34
                        Layout.preferredHeight: 34
                        implicitWidth: 34
                        implicitHeight: 34
                        Layout.alignment: Qt.AlignTop
                        radius: 10
                        color: Theme.primaryContainer

                        Icon {
                            anchors.centerIn: parent
                            name: modelData.icon
                            size: 20
                            color: Theme.primaryContainerContent
                        }
                    }

                    ColumnLayout {
                        id: tileCol
                        Layout.fillWidth: true
                        spacing: 3

                        Txt {
                            Layout.fillWidth: true
                            text: modelData.title
                            role: "title"
                            wrapMode: Text.WordWrap
                        }

                        Txt {
                            Layout.fillWidth: true
                            text: modelData.body
                            role: "caption"
                            color: Theme.surfaceContentVariant
                            wrapMode: Text.WordWrap
                        }
                    }
                }
            }
        }
    }

    Rectangle {
        Layout.fillWidth: true
        implicitWidth: 520
        implicitHeight: 40
        radius: Theme.radiusSm
        color: walkthrough.hasPairedDevice
            ? Qt.rgba(Theme.success.r, Theme.success.g, Theme.success.b, 0.12)
            : Theme.cardColor
        border.width: 1
        border.color: walkthrough.hasPairedDevice
            ? Qt.rgba(Theme.success.r, Theme.success.g, Theme.success.b, 0.35)
            : Theme.outlineVariant

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            spacing: 10

            Icon {
                name: walkthrough.hasPairedDevice ? Icons.check : Icons.phone
                size: 18
                color: Theme.primary
            }

            Txt {
                Layout.fillWidth: true
                text: walkthrough.hasPairedDevice
                    ? qsTranslate("WalkthroughPage", "Paired with %1.").arg(walkthrough.activeDeviceName || qsTranslate("WalkthroughPage", "your phone"))
                    : qsTranslate("WalkthroughPage", "No phone paired yet. You can pair in Step 4 or skip setup anytime.")
                role: "caption"
                color: Theme.surfaceContent
                elide: Text.ElideRight
            }
        }
    }
}
