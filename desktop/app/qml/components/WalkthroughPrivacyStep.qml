// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 2: the privacy promise.
ColumnLayout {
    required property Item walkthrough

    Layout.fillWidth: true
    spacing: 12
    visible: walkthrough.step === 1

    Repeater {
        model: [
            {
                icon: Icons.lock,
                title: qsTranslate("WalkthroughPage", "End-to-end encrypted over QUIC"),
                body: qsTranslate("WalkthroughPage", "All traffic between your phone and PC uses TLS 1.3 with device certificates pinned during pairing.")
            },
            {
                icon: Icons.shield,
                title: Qt.platform.os === "linux"
                    ? qsTranslate("WalkthroughPage", "Device keys stay on your devices")
                    : qsTranslate("WalkthroughPage", "Hardware-backed device keys"),
                body: Qt.platform.os === "windows"
                    ? qsTranslate("WalkthroughPage", "Device keys are protected by Windows DPAPI and the Android Keystore.")
                    : Qt.platform.os === "osx"
                        ? qsTranslate("WalkthroughPage", "Device keys are protected by the login Keychain and the Android Keystore.")
                        : qsTranslate("WalkthroughPage", "This PC's key is in a file only your account can read. The phone's is protected by the Android Keystore.")
            },
            {
                icon: Icons.wifi,
                title: qsTranslate("WalkthroughPage", "Local network by default"),
                body: qsTranslate("WalkthroughPage", "Pairing and transfers stay on your local network unless you turn on \"Connect over mobile data\", and automatic update checks can be turned off in Settings.")
            }
        ]

        delegate: Rectangle {
            required property var modelData
            Layout.fillWidth: true
            implicitWidth: 520
            implicitHeight: privacyRow.implicitHeight + 24
            radius: Theme.radiusMd
            color: Theme.surfaceContainerLow
            border.width: 1
            border.color: Theme.outlineVariant

            RowLayout {
                id: privacyRow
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
