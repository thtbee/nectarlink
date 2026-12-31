// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The banner at the foot of the Shelf: drop items here to send,
// what was just sent, and Undo while a send can still be cancelled.
Rectangle {
    id: dropBanner
    required property Window shelfWin
    required property DropArea shelfDropArea
    required property Item deviceDropZones

    width: parent.width
    height: visible ? 48 : 0
    visible: !deviceDropZones.visible && (shelfDropArea.containsDrag || shelfWin.undoPending
        || shelfWin.justDropped || shelfWin.undoCancelled)
    radius: Theme.radiusMd
    clip: true
    color: shelfDropArea.containsDrag || shelfWin.undoPending
        ? Theme.primaryContainer
        : (shelfWin.justDropped ? Theme.secondaryContainer : Theme.surfaceContainerLow)
    border.width: 1
    border.color: shelfDropArea.containsDrag || shelfWin.undoPending ? Theme.primary : Theme.outlineVariant

    Accessible.role: Accessible.StaticText
    Accessible.name: shelfWin.undoPending
        ? undoBannerText.text
        : dropLabel.text

    Glide { comes: true }

    Behavior on color {
        enabled: !Theme.reduceMotion
        ColorAnimation { duration: Theme.fadeFast }
    }

    // Normal drop / confirmation state
    Row {
        anchors.centerIn: parent
        spacing: 8
        visible: !shelfWin.undoPending

        Icon {
            anchors.verticalCenter: parent.verticalCenter
            size: 18
            name: shelfWin.justDropped ? Icons.check : Icons.send
            color: shelfDropArea.containsDrag
                ? Theme.primaryContainerContent
                : (shelfWin.justDropped ? Theme.secondaryContainerContent : Theme.primary)
        }

        Txt {
            id: dropLabel
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, dropBanner.width - 18 - 8 - 24)
            role: "bodySmall"
            weight: 600
            color: shelfDropArea.containsDrag
                ? Theme.primaryContainerContent
                : (shelfWin.justDropped ? Theme.secondaryContainerContent : Theme.surfaceContent)
            text: shelfDropArea.containsDrag
                ? qsTranslate("ShelfWindow", "Release to send to %1").arg(shelfWin.targetPhoneName)
                : (shelfWin.justDropped
                    ? (shelfWin.sentToMultipleDevices
                        ? (shelfWin.sentAnyOfflineDevice
                            ? qsTranslate("ShelfWindow", "Sent; offline devices queued")
                            : qsTranslate("ShelfWindow", "Sent to all devices"))
                        : (shelfWin.sentToOnlineDevice
                            ? qsTranslate("ShelfWindow", "Sent to %1").arg(shelfWin.sendDeviceName)
                            : qsTranslate("ShelfWindow", "Queued for %1").arg(shelfWin.sendDeviceName)))
                    : (shelfWin.undoCancelled
                        ? qsTranslate("ShelfWindow", "Send cancelled")
                        : qsTranslate("ShelfWindow", "Drop items here to send")))
        }
    }

    // 3-second "Sending to <phone>… [Undo]" bar
    Item {
        anchors.fill: parent
        anchors.leftMargin: 12
        anchors.rightMargin: 10
        visible: shelfWin.undoPending

        Row {
            anchors.left: parent.left
            anchors.right: undoBtn.left
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8

            Icon {
                anchors.verticalCenter: parent.verticalCenter
                size: 18
                name: Icons.send
                color: Theme.primaryContainerContent
            }

            Txt {
                id: undoBannerText
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 26
                role: "bodySmall"
                weight: 600
                elide: Text.ElideRight
                color: Theme.primaryContainerContent
                text: shelfWin.pendingLabel.length > 0
                    ? qsTranslate("ShelfWindow", "Sending %1 to %2…").arg(shelfWin.pendingLabel).arg(shelfWin.sendDeviceName)
                    : qsTranslate("ShelfWindow", "Sending to %1…").arg(shelfWin.sendDeviceName)
            }
        }

        Button {
            id: undoBtn
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            variant: "tonal"
            size: "sm"
            text: qsTranslate("ShelfWindow", "Undo")
            onClicked: shelfWin.cancelPendingSend()
        }
    }

    // Countdown progress bar along the bottom edge of the Undo pill
    Rectangle {
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        height: 3
        width: parent.width * Math.max(0, Math.min(1, shelfWin.undoProgress))
        color: Theme.primary
        visible: shelfWin.undoPending
    }
}
