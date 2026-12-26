// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// In place of the pages once the core has stopped for good (core_stop.rs):
// what happened, and the way on. While `reopening` there's nothing to do.
Column {
    id: panel

    // Windows had no resources left, rather than another error.
    property bool outOfResources: false
    property bool reopening: false

    signal reopenRequested()
    signal logsRequested()

    spacing: 16

    Txt {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        role: "displaySmall"
        text: panel.reopening ? qsTr("Reopening NectarLink") : qsTr("NectarLink stopped")
        Accessible.role: Accessible.AlertMessage
        Accessible.name: text
    }
    Txt {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        role: "body"
        text: panel.outOfResources
              ? qsTr("Windows ran out of system resources, and the connection to your phones stopped.")
              : qsTr("The connection to your phones stopped and can't start again by itself.")
    }
    Txt {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        role: "body"
        muted: true
        text: panel.reopening
              ? qsTr("Your settings are saved. Your phones reconnect on their own.")
              : panel.outOfResources
              ? qsTr("Reopen NectarLink, and your phones reconnect on their own. If it keeps happening, restart the PC.")
              : qsTr("Reopen NectarLink, and your phones reconnect on their own.")
    }
    Spinner {
        anchors.horizontalCenter: parent.horizontalCenter
        visible: panel.reopening
        width: 28; height: 28
    }
    Button {
        anchors.horizontalCenter: parent.horizontalCenter
        visible: !panel.reopening
        text: qsTr("Reopen")
        onClicked: panel.reopenRequested()
    }
    Button {
        anchors.horizontalCenter: parent.horizontalCenter
        visible: !panel.reopening
        variant: "text"
        iconPath: Icons.folder
        text: qsTranslate("WelcomePage", "Open the logs folder")
        onClicked: panel.logsRequested()
    }
}
