// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
                title: qsTranslate("WalkthroughPage", "Private connection, encrypted end to end"),
                body: qsTranslate("WalkthroughPage", "Only the devices you pair can read what goes between them.")
            },
            {
                icon: Icons.shield,
                title: qsTranslate("WalkthroughPage", "Each device keeps its own key"),
                body: Qt.platform.os === "windows"
                    ? qsTranslate("WalkthroughPage", "Windows protects this PC's key, and Android the phone's. They never leave the device.")
                    : Qt.platform.os === "osx"
                        ? qsTranslate("WalkthroughPage", "The login Keychain protects this Mac's key, and Android the phone's. They never leave the device.")
                        : qsTranslate("WalkthroughPage", "This PC's key is in a file only your account can read. Android protects the phone's.")
            },
            {
                icon: Icons.wifi,
                title: qsTranslate("WalkthroughPage", "Local network by default"),
                // The Mac app doesn't check for updates.
                body: Qt.platform.os === "osx" ? "" : qsTranslate("WalkthroughPage", "Pairing and transfers stay on your network unless you turn on Connect over mobile data. NectarLink checks for updates online. You can turn that off in Settings.")
            }
        ]

        delegate: Rectangle {
            required property var modelData
            Layout.fillWidth: true
            implicitWidth: 520
            implicitHeight: privacyRow.implicitHeight + 24
            radius: Theme.radiusMd
            color: Theme.cardColor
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
                        visible: text.length > 0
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
