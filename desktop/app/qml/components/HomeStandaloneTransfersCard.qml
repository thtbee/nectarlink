// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The transfers on Home while no device is paired.
Card {
    color: Theme.homeCardColor
    visible: DeviceList.count === 0 && TransferList.count > 0
    Column {
        width: parent.width
        spacing: 8
        Item {
            width: parent.width
            height: Math.max(standaloneTransfersHeader.height, standaloneClearTransfers.height)
            Txt {
                id: standaloneTransfersHeader
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                role: "label"
                muted: true
                text: qsTranslate("HomePage", "Transfers")
            }
            Button {
                id: standaloneClearTransfers
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: TransferList.count > TransferList.active
                variant: "text"
                size: "sm"
                text: qsTranslate("HomePage", "Clear finished")
                onClicked: TransferList.clearFinished()
            }
        }
        Column {
            id: standaloneTransferList
            width: parent.width
            Glides {}
            Repeater {
                model: TransferList
                delegate: TransferItem { width: standaloneTransferList.width }
            }
        }
    }
}
