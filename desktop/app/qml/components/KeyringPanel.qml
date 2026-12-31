// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The first-run page while the keyring that has this PC's key is away (Linux):
// what to do, and starting over only where the key may be gone for good.
Column {
    id: panel

    property string message: ""
    // The keyring doesn't have it, or there's no keyring any more.
    property bool gone: false

    signal retryRequested()
    signal newKeyRequested()

    spacing: 16

    Glides {}
    Txt {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        role: "body"
        text: panel.message
    }
    Button {
        anchors.horizontalCenter: parent.horizontalCenter
        text: qsTranslate("KeyLockedPanel", "Try again")
        onClicked: panel.retryRequested()
    }
    Txt {
        width: parent.width
        visible: panel.gone
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        role: "body"
        muted: true
        text: qsTranslate("KeyLockedPanel", "Start again with a new key? Your settings stay. Chats from apps, clipboard history, notification history and text backups can't be opened any more. Your phones need to be paired again, and unlocking with a phone set up again.")
    }
    Button {
        objectName: "newKey"
        anchors.horizontalCenter: parent.horizontalCenter
        visible: panel.gone
        variant: "text"
        text: qsTranslate("KeyLockedPanel", "Start with a new key")
        onClicked: panel.newKeyRequested()
    }
}
