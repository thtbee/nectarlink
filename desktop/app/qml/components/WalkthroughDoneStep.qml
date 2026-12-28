// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 7: you are set.
ColumnLayout {
    required property Item walkthrough

    Layout.fillWidth: true
    spacing: 12
    visible: walkthrough.step === 6

    Repeater {
        model: [
            {
                icon: Icons.phone,
                title: walkthrough.hasPairedDevice
                    ? qsTranslate("WalkthroughPage", "Paired with %1").arg(walkthrough.activeDeviceName || qsTranslate("WalkthroughPage", "your phone"))
                    : qsTranslate("WalkthroughPage", "Pair a phone anytime from Home"),
                body: walkthrough.hasPairedDevice
                    ? qsTranslate("WalkthroughPage", "Your phone is linked and ready on your local network.")
                    : qsTranslate("WalkthroughPage", "Open the NectarLink Android app whenever you are ready to scan the QR code.")
            },
            {
                icon: Icons.search,
                title: Format.withKeys(qsTranslate("WalkthroughPage", "Command Palette (Ctrl+K)")),
                body: Format.withKeys(qsTranslate("WalkthroughPage", "Press Ctrl+K from anywhere in the app to jump to features, send files, or run actions."))
            },
            {
                icon: Icons.book,
                title: qsTranslate("WalkthroughPage", "Features guide"),
                body: qsTranslate("WalkthroughPage", "Browse every feature in NectarLink, see what permissions it needs, and jump straight to it.")
            }
        ]

        delegate: Rectangle {
            required property var modelData
            Layout.fillWidth: true
            implicitWidth: 520
            implicitHeight: doneRow.implicitHeight + 24
            radius: Theme.radiusMd
            color: Theme.cardColor
            border.width: 1
            border.color: Theme.outlineVariant

            RowLayout {
                id: doneRow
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
                    spacing: 2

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
