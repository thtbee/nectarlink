// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 4: pair the phone and this PC.
ColumnLayout {
    required property Item walkthrough

    Layout.fillWidth: true
    spacing: 14
    visible: walkthrough.step === 3

    Rectangle {
        Layout.fillWidth: true
        implicitWidth: 520
        implicitHeight: 42
        radius: Theme.radiusSm
        visible: walkthrough.hasPairedDevice
        color: Qt.rgba(Theme.success.r, Theme.success.g, Theme.success.b, 0.14)
        border.width: 1
        border.color: Qt.rgba(Theme.success.r, Theme.success.g, Theme.success.b, 0.40)

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            spacing: 10

            Icon {
                name: Icons.check
                size: 18
                color: Theme.primary
            }

            Txt {
                Layout.fillWidth: true
                text: qsTranslate("WalkthroughPage", "Paired with %1. You can continue to the next step.")
                    .arg(walkthrough.activeDeviceName || qsTranslate("WalkthroughPage", "your phone"))
                role: "caption"
                color: Theme.surfaceContent
                elide: Text.ElideRight
            }
        }
    }

    PairingPanel {
        Layout.fillWidth: true
        implicitWidth: 520
        cancellable: false
        compact: true
        running: walkthrough.visible && walkthrough.step === 3
    }
}
