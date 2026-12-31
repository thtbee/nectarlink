// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks whether to save a Wi-Fi network a phone shares (#1781). Its password comes only
// after a yes. Where this PC can't add a network, the password is copied instead.
AskSheet {
    id: sheet
    objectName: "wifiOfferSheet"

    readonly property var offer: {
        try { return JSON.parse(WifiShare.offer || "{}") } catch (e) { return ({}) }
    }
    readonly property bool copying: offer.stage === "copy"
    readonly property bool working: offer.stage === "working"
    // A name keeps its own direction, so it can't move the sentence around it.
    function apart(name) { return "\u2068" + (name || "") + "\u2069" }

    askKey: offer.id || ""
    cardWidth: 460
    dismissable: !working
    onRefused: WifiShare.decline(offer.id)
    onAskKeyChanged: if (askKey.length > 0) notNow.forceActiveFocus(Qt.OtherFocusReason)

    Column {
        width: parent.width
        spacing: 16
        Glides {}
        Avatar {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 56; height: 56
            iconPath: Icons.wifi
            emphasized: true
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "headline"
            wrapMode: Text.Wrap
            verbatim: true
            text: sheet.copying
                ? (Qt.platform.os === "osx" ? qsTr("This Mac can't save it") : qsTr("This PC can't save it"))
                : qsTr("Save this Wi-Fi network?")
        }
        // On a line of its own, whole: its end can be what tells two networks apart.
        Txt {
            objectName: "wifiOfferNetwork"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "title"
            wrapMode: Text.WrapAnywhere
            verbatim: true
            textFormat: Text.PlainText
            text: sheet.offer.network || ""
        }
        Txt {
            objectName: "wifiOfferText"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "body"
            muted: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: sheet.copying
                ? qsTr("Copy the password, then pick the network in Wi-Fi settings.")
                : sheet.offer.open
                ? qsTr("From %1. It has no password, so others nearby may see what you do. This PC won't join it by itself.").arg(sheet.apart(sheet.offer.deviceName))
                : qsTr("From %1. Save it only if you know it: this PC then joins it by itself.").arg(sheet.apart(sheet.offer.deviceName))
        }
        // Once it's saved, this PC asks for it by name, in reach or not.
        Txt {
            objectName: "wifiOfferHidden"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "body"
            muted: true
            wrapMode: Text.Wrap
            visible: Boolean(sheet.offer.hidden)
            text: qsTr("It's hidden, so this PC looks for it by name everywhere.")
        }
        Spinner {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: sheet.working
        }
        Flow {
            width: parent.width
            layoutDirection: Qt.RightToLeft
            spacing: 10
            visible: !sheet.working
            Button {
                objectName: "wifiOfferJoin"
                visible: !sheet.copying
                enabled: sheet.answerReady
                text: qsTr("Save and join")
                onClicked: WifiShare.accept(sheet.offer.id, true)
            }
            Button {
                objectName: "wifiOfferSave"
                variant: "tonal"
                visible: !sheet.copying
                enabled: sheet.answerReady
                text: qsTr("Only save")
                onClicked: WifiShare.accept(sheet.offer.id, false)
            }
            Button {
                objectName: "wifiOfferCopy"
                visible: sheet.copying
                text: qsTr("Copy and open Wi-Fi settings")
                onClicked: WifiShare.copyPassword(sheet.offer.id)
            }
            Button {
                id: notNow
                objectName: "wifiOfferNo"
                variant: "text"
                text: qsTr("Not now")
                onClicked: WifiShare.decline(sheet.offer.id)
            }
        }
    }
}
