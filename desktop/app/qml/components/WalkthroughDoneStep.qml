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
                    ? qsTranslate("WalkthroughPage", "Your phone is ready.")
                    : qsTranslate("WalkthroughPage", "You need the NectarLink app on your phone.")
            },
            {
                icon: Icons.search,
                title: Format.withKeys(qsTranslate("WalkthroughPage", "Command palette (Ctrl+K)")),
                body: Format.withKeys(qsTranslate("WalkthroughPage", "Press Ctrl+K to find features, send files or run actions."))
            },
            {
                icon: Icons.book,
                title: qsTranslate("WalkthroughPage", "Features guide"),
                body: qsTranslate("WalkthroughPage", "What each feature needs and where to find it.")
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
