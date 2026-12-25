// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Home's LocalSend card: nearby devices running LocalSend, while one is near.
// A paired device that also answers LocalSend isn't listed (it sends through
// NectarLink), but the card still shows to say so.
HomeCardFrame {
    id: localSendFrame
    required property Item page
    required property FileDialog localsendFilePicker

    available: HomeDiscovery.localsendEnabled
        && (page.localsendPeers.length > 0 || HomeDiscovery.localsendPairedHidden > 0)
    restingNote: qsTranslate("HomePage", "Shows while a LocalSend device is near")
    title: page.localsendPeers.length > 0
        ? qsTranslate("HomePage", "LocalSend nearby · %1").arg(Format.digits(page.localsendPeers.length))
        : qsTranslate("HomePage", "LocalSend nearby")
    headerActions: [
        Button {
            anchors.verticalCenter: parent.verticalCenter
            variant: "text"
            size: "sm"
            text: qsTranslate("HomePage", "Refresh")
            onClicked: HomeDiscovery.refreshLocalsend()
        }
    ]
    HomeLocalSendPeers {
        page: localSendFrame.page
        localsendFilePicker: localSendFrame.localsendFilePicker
        width: parent.width
    }
}
