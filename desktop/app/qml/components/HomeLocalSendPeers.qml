// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// The nearby LocalSend devices with a Send button each, or why there are none.
// Paired devices aren't listed: they send through NectarLink, and a line says so.
Column {
    required property Item page
    required property FileDialog localsendFilePicker

    spacing: 10
    Txt {
        width: parent.width
        visible: page.localsendPeers.length === 0 || !HomeDiscovery.localsendReceiving
        role: "bodySmall"
        muted: true
        wrapMode: Text.WordWrap
        text: HomeDiscovery.localsendReceiving
            ? qsTranslate("HomePage", "Listening for LocalSend devices on your Wi‑Fi network.")
            : qsTranslate("HomePage", "LocalSend port 53317 is busy on this PC (another LocalSend app may be running).")
    }
    Txt {
        objectName: "localsendPairedNote"
        width: parent.width
        visible: HomeDiscovery.localsendPairedHidden > 0
        role: "bodySmall"
        muted: true
        wrapMode: Text.WordWrap
        text: qsTranslate("HomePage", "Your paired devices send through NectarLink and aren't listed here.")
    }
    Repeater {
        model: page.localsendPeers
        delegate: Item {
            id: peerRow
            required property var modelData
            required property int index
            width: parent.width
            height: Math.max(36, peerInfoCol.height + 8)

            Row {
                anchors.fill: parent
                spacing: 12
                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 32; height: 32
                    radius: Theme.graphite ? Theme.radiusSm : 16
                    color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.outlineVariant
                    Icon {
                        anchors.centerIn: parent
                        size: 20
                        name: peerRow.modelData.deviceType === "mobile" || peerRow.modelData.deviceType === "tablet"
                            ? Icons.phone : Icons.laptop
                        color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                    }
                }
                Column {
                    id: peerInfoCol
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 32 - sendPeerBtn.width - 24
                    spacing: 2
                    Txt {
                        width: parent.width
                        role: "title"
                        size: 14
                        elide: Text.ElideRight
                        text: peerRow.modelData.alias || qsTranslate("HomePage", "Nearby device")
                    }
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        elide: Text.ElideRight
                        text: [peerRow.modelData.deviceModel, peerRow.modelData.ip]
                            .filter(s => s && s.length > 0)
                            .join(" · ")
                    }
                }
                 Button {
                    id: sendPeerBtn
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.send
                    text: qsTranslate("HomePage", "Send files")
                    objectName: "localsendSendButton"
                    function pick(id) {
                        localsendFilePicker.targetDeviceId = id
                        page.pickers.open(localsendFilePicker, "localsend", localsendFilePicker.drawnByQt)
                    }
                    onClicked: {
                        const id = peerRow.modelData.id
                        if (peerRow.modelData.protocol !== "http") {
                            pick(id)
                            return
                        }
                        page.unencryptedAsk.ask(peerRow.modelData.alias || qsTranslate("HomePage", "Nearby device"), () => {
                            HomeDiscovery.allowUnencryptedLocalsend(id)
                            pick(id)
                        })
                    }
                }
            }
        }
    }
}
