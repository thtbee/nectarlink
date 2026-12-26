// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home's transfers card: files on their way, either way.
HomeCardFrame {
    id: transfersFrame
    required property HomeLayoutController arrange
    required property Item page

    available: TransferList.count > 0
    restingNote: qsTranslate("HomePage", "Shows while files are on their way")
    headerActions: [
        Button {
            anchors.verticalCenter: parent.verticalCenter
            variant: "text"
            size: "sm"
            text: qsTranslate("HomePage", "Timeline")
            onClicked: AppController.currentPage = "timeline"
        },
        Button {
            anchors.verticalCenter: parent.verticalCenter
            visible: TransferList.count > TransferList.active
            variant: "text"
            size: "sm"
            text: qsTranslate("HomePage", "Clear finished")
            onClicked: TransferList.clearFinished()
        }
    ]
    HomeTransferRows {
        page: transfersFrame.page
        width: parent.width
        limit: arrange.countFor("transfers", transfersFrame.size)
    }
}
