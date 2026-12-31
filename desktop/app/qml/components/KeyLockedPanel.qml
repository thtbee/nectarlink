// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The first-run page while the system can't open this PC's key, usually after
// a Windows password reset: what happened, and the way on.
Column {
    id: panel

    property string os: Qt.platform.os
    // What the system said, for whoever helps.
    property string detail: ""
    // The key is fine: whoever was asked didn't let this version use it. macOS asks again
    // after each update, and trying again is all it takes.
    readonly property bool refused: os === "osx" && detail.indexOf("macOS Keychain") >= 0

    signal newKeyRequested()
    signal retryRequested()
    signal logsRequested()

    spacing: 16

    Glides {}
    Txt {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        role: "body"
        text: panel.os === "windows"
              ? qsTr("Windows can't open this PC's NectarLink key any more. That happens after a password reset, or when NectarLink's folder comes from another PC.")
              : panel.refused
              ? qsTr("macOS didn't let NectarLink use its key in your Keychain. Click Try again, then enter your Mac's password and always allow it.")
              : qsTr("This computer can't open its NectarLink key any more. That happens when NectarLink's folder comes from another computer, or its keychain was replaced.")
    }
    Txt {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        role: "body"
        muted: true
        text: qsTr("Start again with a new key? Your settings stay. Chats from apps, clipboard history, notification history and text backups can't be opened any more. Your phones need to be paired again, and unlocking with a phone set up again.")
    }
    Flow {
        id: actions
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(parent.width, newKey.implicitWidth + retry.implicitWidth + spacing)
        spacing: 8
        Button {
            visible: panel.refused
            text: qsTr("Try again")
            onClicked: panel.retryRequested()
        }
        Button {
            id: newKey
            variant: panel.refused ? "tonal" : "fill"
            text: qsTr("Start with a new key")
            onClicked: panel.newKeyRequested()
        }
        Button {
            id: retry
            visible: !panel.refused
            variant: "tonal"
            text: qsTr("Try again")
            onClicked: panel.retryRequested()
        }
    }
    Button {
        anchors.horizontalCenter: parent.horizontalCenter
        variant: "text"
        iconPath: Icons.folder
        text: qsTranslate("WelcomePage", "Open the logs folder")
        onClicked: panel.logsRequested()
    }
    Txt {
        width: parent.width
        visible: panel.detail !== ""
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        role: "code"
        size: 12
        muted: true
        text: panel.detail
    }
}
