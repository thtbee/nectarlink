// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Gives a phone one of this PC's Wi-Fi networks (#1781): pick or type it, agree, and wait
// for the answer there. The list stays on this PC.
Sheet {
    id: sheet
    objectName: "wifiShareSheet"
    cardWidth: 480

    readonly property var share: {
        try { return JSON.parse(WifiShare.share || "{}") } catch (e) { return ({}) }
    }
    readonly property string stage: share.stage || ""
    readonly property string device: apart(share.deviceName)
    readonly property string network: apart(share.network)
    readonly property string whatItGets: qsTr("%1 gets its name and password, and keeps them even if you unpair it.").arg(device)
    readonly property bool busy: stage === "reading" || stage === "sending" || stage === "waiting"
    function apart(name) { return "\u2068" + (name || "") + "\u2069" }

    // Waiting for an answer, only Cancel takes it back, not a stray click.
    dismissable: !busy
    onStageChanged: {
        if (stage.length > 0) {
            opened = true
        } else {
            opened = false
            password.text = ""
        }
        if (stage === "type") {
            nameField.text = share.network || ""
            const first = nameField.text.length > 0 ? password : nameField
            first.forceActiveFocus(Qt.OtherFocusReason)
        } else {
            password.text = ""
            show.on = false
        }
    }
    onOpenedChanged: if (!opened && stage.length > 0) WifiShare.close()

    function sendTyped() { WifiShare.shareTyped(nameField.text, password.text) }

    Column {
        width: parent.width
        spacing: 12

        Glides {}
        Txt {
            objectName: "wifiShareTitle"
            width: parent.width
            role: "headline"
            wrapMode: Text.Wrap
            verbatim: true
            textFormat: Text.PlainText
            text: sheet.stage === "list" ? qsTr("Share which network?")
                : sheet.stage === "type" ? qsTr("Type the network")
                : sheet.stage === "confirm" || sheet.stage === "reading" ? qsTr("Share %1 with %2?").arg(sheet.network).arg(sheet.device)
                : sheet.stage === "sending" || sheet.stage === "waiting" ? qsTr("Answer on %1").arg(sheet.device)
                : sheet.share.title || ""
        }
        Txt {
            objectName: "wifiShareText"
            width: parent.width
            role: "body"
            muted: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            visible: text.length > 0
            text: sheet.stage === "list" ? qsTr("%1 doesn't see this list.").arg(sheet.device)
                : sheet.stage === "type" ? sheet.whatItGets
                : sheet.stage === "confirm" ? sheet.whatItGets
                    + (Qt.platform.os === "windows" ? " " + qsTr("Windows asks you first. NectarLink reads only this password.") : "")
                : sheet.stage === "sending" || sheet.stage === "waiting" ? qsTr("The password is sent once someone says yes there.")
                : sheet.share.note || ""
        }

        // This PC's saved networks, the one it's on first.
        ListView {
            id: list
            objectName: "wifiShareList"
            width: parent.width
            height: Math.min(contentHeight, 320)
            visible: sheet.stage === "list" && !sheet.share.loading
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: sheet.stage === "list" ? sheet.share.networks || [] : []
            ScrollRail { flick: list; parent: list }
            delegate: ListRow {
                id: networkRow
                required property var modelData
                width: ListView.view.width
                title: modelData.name
                description: modelData.note
                dimmed: !modelData.shareable
                Button {
                    size: "sm"
                    variant: "tonal"
                    visible: networkRow.modelData.shareable
                    text: qsTr("Share")
                    Accessible.name: qsTr("Share %1").arg(sheet.apart(networkRow.modelData.name))
                    onClicked: WifiShare.pick(networkRow.modelData.id)
                }
            }
        }

        // Typing one.
        Rectangle {
            width: parent.width
            height: 40
            radius: Theme.radiusMd
            visible: sheet.stage === "type"
            color: Theme.surfaceContainerHighest
            border.width: nameField.activeFocus ? 2 : 1
            border.color: nameField.activeFocus ? Theme.primary : Theme.outlineVariant
            Field {
                id: nameField
                objectName: "wifiShareName"
                anchors.fill: parent
                anchors.margins: 10
                maximumLength: 32
                hint: qsTr("Network name")
                onAccepted: password.forceActiveFocus(Qt.TabFocusReason)
            }
        }
        Rectangle {
            width: parent.width
            height: 40
            radius: Theme.radiusMd
            visible: sheet.stage === "type"
            color: Theme.surfaceContainerHighest
            border.width: password.activeFocus ? 2 : 1
            border.color: password.activeFocus ? Theme.primary : Theme.outlineVariant
            Field {
                id: password
                objectName: "wifiSharePassword"
                anchors.left: parent.left
                anchors.right: show.left
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                anchors.margins: 10
                maximumLength: 63
                echoMode: show.on ? TextInput.Normal : TextInput.Password
                inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
                hint: qsTr("Password")
                onAccepted: sheet.sendTyped()
            }
            Button {
                id: show
                property bool on: false
                anchors.right: parent.right
                anchors.rightMargin: 4
                anchors.verticalCenter: parent.verticalCenter
                size: "sm"
                variant: "text"
                text: on ? qsTr("Hide") : qsTr("Show")
                Accessible.name: on ? qsTr("Hide the password") : qsTr("Show the password")
                onClicked: on = !on
            }
        }
        Txt {
            objectName: "wifiShareProblem"
            width: parent.width
            role: "bodySmall"
            wrapMode: Text.Wrap
            color: Theme.error
            visible: sheet.stage === "type" && text.length > 0
            text: sheet.share.problem || ""
        }

        Spinner {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: sheet.busy || (sheet.stage === "list" && Boolean(sheet.share.loading))
        }

        Flow {
            width: parent.width
            layoutDirection: Qt.RightToLeft
            spacing: 8
            Button {
                objectName: "wifiShareGo"
                visible: sheet.stage === "confirm" || sheet.stage === "type"
                enabled: sheet.stage === "confirm" || (nameField.text.length > 0 && password.text.length > 0)
                text: qsTr("Share")
                onClicked: sheet.stage === "confirm" ? WifiShare.sharePicked() : sheet.sendTyped()
            }
            Button {
                objectName: "wifiShareType"
                visible: sheet.stage === "list"
                variant: "tonal"
                text: qsTr("Another network")
                onClicked: WifiShare.typeOne()
            }
            Button {
                objectName: "wifiShareClose"
                variant: sheet.stage === "ended" ? "fill" : "text"
                text: sheet.stage === "ended" ? qsTr("Done") : qsTr("Cancel")
                onClicked: WifiShare.close()
            }
        }
    }
}
