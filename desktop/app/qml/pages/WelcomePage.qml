// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Shown until the core is ready, and in the rare case where it can't start or
// stopped for good, or waits for the keyring that seals the device key (Linux).
// Pairing is the walkthrough's and Home's.
Item {
    id: page

    readonly property string status: AppController.status
    readonly property bool stopped: status === "stopped" || status === "reopening"
    readonly property bool waitsForKeyring: status === "keyring" || status === "keyringGone"

    Glide { item: column }
    Column {
        id: column
        anchors.centerIn: parent
        width: Math.min(460, parent.width - 48)
        spacing: 22
        Glides {}

        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 52; height: 52
            radius: Theme.radiusMd
            color: Theme.graphite ? Theme.surfaceContent : Theme.primary
            PathIcon {
                anchors.centerIn: parent
                size: 26
                path: Icons.mark
                largePath: Icons.markLarge
                color: Theme.graphite ? Theme.surface : Theme.primaryContent
            }
        }
        Column {
            width: parent.width
            spacing: 6
            visible: !page.stopped
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("Welcome to NectarLink")
                role: "displaySmall"
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: page.status === "failed" || page.status === "keyLocked"
                      ? qsTr("NectarLink couldn't start.")
                      : page.waitsForKeyring
                      ? qsTr("NectarLink is waiting for your keyring.")
                      : qsTr("Pair your phone once, and the two find each other from then on.")
            }
        }

        Spinner {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: page.status === "starting"
            width: 28; height: 28
        }

        KeyLockedPanel {
            width: parent.width
            visible: page.status === "keyLocked"
            detail: AppController.error
            onNewKeyRequested: Pairing.makeNewKey()
            onRetryRequested: Pairing.tryKeyAgain()
            onLogsRequested: Qt.openUrlExternally(Diagnostics.logsUrl())
        }

        CoreStoppedPanel {
            width: parent.width
            visible: page.stopped
            reopening: page.status === "reopening"
            outOfResources: AppController.error === "resources"
            onReopenRequested: AppController.reopenApp()
            onLogsRequested: Qt.openUrlExternally(Diagnostics.logsUrl())
        }

        KeyringPanel {
            width: parent.width
            visible: page.waitsForKeyring
            message: AppController.error
            gone: page.status === "keyringGone"
            onRetryRequested: Pairing.tryKeyAgain()
            onNewKeyRequested: Pairing.makeNewKey()
        }

        Column {
            width: parent.width
            spacing: 12
            visible: page.status === "failed"
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "code"
                size: 12
                muted: true
                text: AppController.error
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                variant: "tonal"
                iconPath: Icons.folder
                text: qsTr("Open the logs folder")
                onClicked: Qt.openUrlExternally(Diagnostics.logsUrl())
            }
            // It may be this version after all, and Settings can't be reached from here.
            Button {
                objectName: "welcomeGoBack"
                anchors.horizontalCenter: parent.horizontalCenter
                visible: page.status === "failed" && Updater.goBackTo.length > 0
                variant: "text"
                text: visible ? qsTranslate("SettingsPage", "Go back to %1").arg(Updater.goBackTo) : ""
                onClicked: Updater.askAboutGoingBack()
            }
        }
    }

    Connections {
        target: page.status === "failed" ? Updater : null
        function onGoBackAsked(keeps) {
            goBackSheet.load().keeps = keeps
            goBackSheet.open()
        }
    }
    OnDemand {
        id: goBackSheet
        GoBackSheet {}
    }
}
