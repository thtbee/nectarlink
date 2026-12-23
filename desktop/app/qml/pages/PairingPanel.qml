// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Pairing a phone: a QR code to scan (refreshed automatically), nearby
// pairing with a 6-digit code check, and the outcome. While `running`, this
// PC is in pairing mode.
Item {
    id: panel
    property bool running: false
    // Show "Cancel" (in a dialog) or not (first run).
    property bool cancellable: true
    property bool compact: false
    signal finished
    signal cancelled

    property bool showNearby: false
    readonly property string state_: Pairing.state

    implicitHeight: content.implicitHeight

    onRunningChanged: {
        showNearby = false
        // Nearby phones show up fast only while this is on screen.
        Pairing.setNearbyShown(running)
        if (running && state_ !== "comparing" && state_ !== "confirmed" && state_ !== "connecting")
            Pairing.start()
        else if (!running)
            stopHosting()
    }
    Component.onCompleted: {
        Pairing.setNearbyShown(running)
        if (running && state_ !== "comparing" && state_ !== "confirmed" && state_ !== "connecting")
            Pairing.start()
        takeAsk()
        armAnswer()
    }
    Component.onDestruction: {
        Pairing.setNearbyShown(false)
        stopHosting()
    }

    // Left with its code still showing: the PC stops waiting to be paired.
    function stopHosting() {
        if (state_ === "hosting")
            Pairing.cancel()
    }

    // On the nearby list a code is what the user came for.
    function takeAsk() {
        if (Pairing.asking && showNearby)
            Pairing.compareAsk()
    }
    onShowNearbyChanged: takeAsk()
    Connections {
        target: Pairing
        function onAskingChanged() { panel.takeAsk() }
    }

    // "Codes match" waits a moment after the code comes up, so a click meant
    // for what was there before can't answer it.
    property bool answerReady: false
    readonly property bool comparing: state_ === "comparing"
    onComparingChanged: {
        answerReady = false
        armAnswer()
    }
    function armAnswer() {
        if (comparing)
            answerDelay.restart()
        else
            answerDelay.stop()
    }
    Timer { id: answerDelay; interval: 1000; onTriggered: panel.answerReady = true }

    // Leave the success message up briefly, then close.
    Timer {
        interval: 2000
        running: panel.state_ === "paired" && panel.running
        onTriggered: panel.finished()
    }

    // Seconds left on the current code, for the "refreshes in" hint.
    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized
    property int secondsLeft: 0
    Timer {
        interval: 1000
        repeat: true
        triggeredOnStart: true
        running: panel.running && panel.visible && panel.windowShown && panel.state_ === "hosting"
        onTriggered: panel.secondsLeft = Math.max(0, Math.round((Pairing.expiresAt - Date.now()) / 1000))
    }

    // While a code shows, whether a phone could get in at all: from the phone
    // a closed firewall looks like nothing is there.
    readonly property bool hosting: running && state_ === "hosting"
    // Nobody joined for a while: worth saying what might be in the way.
    property bool waitedLong: false
    onHostingChanged: waitedLong = false
    readonly property string inTheWay: Pairing.blocker.length > 0 ? Pairing.blocker
        : waitedLong && Pairing.vpn.length > 0 ? "vpn" : ""
    Timer {
        interval: 20000
        repeat: true
        triggeredOnStart: true
        running: panel.hosting && panel.visible && panel.windowShown
        onTriggered: Pairing.checkReach()
    }
    Timer {
        interval: 60000
        running: panel.hosting && !panel.waitedLong
        onTriggered: panel.waitedLong = true
    }

    Column {
        id: content
        width: parent.width
        spacing: panel.compact ? 10 : 14

        // ---- Header ----
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "displaySmall"
            size: 24
            wrapMode: Text.WordWrap
            visible: !panel.compact || panel.state_ === "comparing" || panel.state_ === "paired" || panel.state_ === "failed" || panel.showNearby
            text: {
                switch (panel.state_) {
                case "comparing": return qsTr("Check the code")
                case "paired": return qsTr("Paired")
                case "failed": return qsTr("Pairing didn't work")
                default: return panel.showNearby ? qsTr("Pair nearby") : qsTr("Scan with your phone")
                }
            }
        }

        // ---- A device that asks to pair ----
        Rectangle {
            objectName: "pairingAsk"
            width: parent.width
            height: askText.implicitHeight + askButtons.height + 34
            radius: Theme.radiusMd
            color: Theme.tileColor
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            visible: Pairing.asking && !panel.showNearby
            Accessible.role: Accessible.AlertMessage
            Accessible.name: askText.text
            Txt {
                id: askText
                anchors.left: parent.left; anchors.leftMargin: 14
                anchors.right: parent.right; anchors.rightMargin: 14
                anchors.top: parent.top; anchors.topMargin: 12
                role: "title"
                wrapMode: Text.WordWrap
                textFormat: Text.PlainText
                text: qsTr("%1 wants to pair").arg(Pairing.askName.length > 0 ? Pairing.askName : qsTr("Another device"))
            }
            Row {
                id: askButtons
                anchors.right: parent.right; anchors.rightMargin: 10
                anchors.bottom: parent.bottom; anchors.bottomMargin: 10
                spacing: 8
                Button { variant: "text"; size: "sm"; text: qsTr("Ignore"); onClicked: Pairing.ignoreAsk() }
                Button { variant: "fill"; size: "sm"; text: qsTr("Compare codes"); onClicked: Pairing.compareAsk() }
            }
        }

        // ---- What keeps phones out ----
        Rectangle {
            objectName: "pairingBlocker"
            width: parent.width
            height: blockerColumn.implicitHeight + 24
            radius: Theme.radiusMd
            color: Theme.tileColor
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            visible: panel.hosting && panel.inTheWay.length > 0
            Accessible.role: Accessible.AlertMessage
            Accessible.name: blockerText.text
            Column {
                id: blockerColumn
                anchors.left: parent.left; anchors.leftMargin: 14
                anchors.right: parent.right; anchors.rightMargin: 14
                anchors.top: parent.top; anchors.topMargin: 12
                spacing: 8
                Txt {
                    id: blockerText
                    width: parent.width
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    textFormat: Text.PlainText
                    text: {
                        switch (panel.inTheWay) {
                        case "firewall": return qsTr("This PC's firewall may keep your phone from connecting. Allow NectarLink, then scan the code.")
                        case "public": return qsTranslate("Doctor", "On public networks Windows keeps other devices from finding this PC. If it's your home or work network, set it to Private.")
                        case "network": return qsTr("This PC isn't on a network. Connect it to the same Wi-Fi or router as your phone.")
                        case "vpn": return qsTr("Phone can't connect? A VPN is on (%1). Turn it off while you pair.").arg(Pairing.vpn)
                        default: return ""
                        }
                    }
                }
                Button {
                    objectName: "pairingAllow"
                    anchors.right: parent.right
                    visible: panel.inTheWay === "firewall"
                    enabled: !Pairing.reachBusy
                    variant: "fill"
                    size: "sm"
                    text: qsTr("Allow")
                    onClicked: Pairing.allowInFirewall()
                }
                Button {
                    objectName: "pairingNetworkSettings"
                    anchors.right: parent.right
                    visible: panel.inTheWay === "public"
                    variant: "fill"
                    size: "sm"
                    text: qsTranslate("DoctorSheet", "Open settings")
                    onClicked: Diagnostics.doctorFix("network-settings")
                }
            }
        }

        // ---- QR code ----
        Column {
            width: parent.width
            spacing: 12
            visible: !panel.compact && (panel.state_ === "hosting" || panel.state_ === "starting" || panel.state_ === "idle") && !panel.showNearby

            Item {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 216; height: 216
                QrCode {
                    anchors.fill: parent
                    visible: panel.state_ === "hosting"
                    path: Pairing.qrPath
                    modules: Pairing.qrSize
                    Accessible.role: Accessible.Graphic
                    Accessible.name: qsTr("Pairing QR code")
                }
                Spinner {
                    anchors.centerIn: parent
                    visible: panel.state_ !== "hosting"
                    width: 28; height: 28
                }
            }
            // One under the other: in a row they don't fit in most languages.
            Column {
                objectName: "pairingSteps"
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 6
                Repeater {
                    model: [qsTr("Install NectarLink"), qsTr("Tap “Pair a PC”"), qsTr("Scan this code")]
                    delegate: Row {
                        required property int index
                        required property string modelData
                        spacing: 8
                        Rectangle {
                            width: 20; height: 20; radius: Theme.graphite ? Theme.radiusXs : 10
                            color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                            border.width: Theme.graphite ? 1 : 0
                            border.color: Theme.outlineVariant
                            Txt { anchors.centerIn: parent; text: index + 1; role: "caption"; weight: 700 }
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.min(implicitWidth, panel.width - 28)
                            wrapMode: Text.WordWrap
                            text: modelData
                            role: "bodySmall"
                            muted: true
                        }
                    }
                }
            }
            Txt {
                anchors.horizontalCenter: parent.horizontalCenter
                role: "caption"
                muted: true
                visible: panel.state_ === "hosting"
                text: qsTr("Code refreshes in %1:%2 · Works on this network")
                      .arg(Math.floor(panel.secondsLeft / 60)).arg(("0" + panel.secondsLeft % 60).slice(-2))
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                variant: "tonal"
                size: "sm"
                iconPath: Icons.wifi
                text: qsTr("Pair nearby instead")
                onClicked: panel.showNearby = true
            }
            // For phones where installing from a browser is blocked, or simply easier.
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                variant: "text"
                size: "sm"
                iconPath: Icons.usb
                width: Math.min(implicitWidth, parent.width)
                wraps: true
                text: qsTr("No app on the phone yet? Install it over USB")
                onClicked: AppController.triggerHighlight("settings:install_phone")
            }
        }

        // ---- Compact horizontal QR layout (used in Walkthrough Step 4) ----
        Row {
            width: parent.width
            spacing: 24
            visible: panel.compact && (panel.state_ === "hosting" || panel.state_ === "starting" || panel.state_ === "idle") && !panel.showNearby

            Item {
                width: 164; height: 164
                anchors.verticalCenter: parent.verticalCenter
                QrCode {
                    anchors.fill: parent
                    visible: panel.state_ === "hosting"
                    path: Pairing.qrPath
                    modules: Pairing.qrSize
                    Accessible.role: Accessible.Graphic
                    Accessible.name: qsTr("Pairing QR code")
                }
                Spinner {
                    anchors.centerIn: parent
                    visible: panel.state_ !== "hosting"
                    width: 28; height: 28
                }
            }

            Column {
                width: Math.max(180, parent.width - 188)
                anchors.verticalCenter: parent.verticalCenter
                spacing: 10

                Txt {
                    width: parent.width
                    role: "title"
                    text: qsTr("Scan with your phone")
                }

                Column {
                    width: parent.width
                    spacing: 6
                    Repeater {
                        model: [qsTr("Open NectarLink on your phone"), qsTr("Tap “Pair a PC”"), qsTr("Scan this QR code")]
                        delegate: Row {
                            required property int index
                            required property string modelData
                            spacing: 8
                            Rectangle {
                                width: 20; height: 20; radius: Theme.graphite ? Theme.radiusXs : 10
                                color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                                border.width: Theme.graphite ? 1 : 0
                                border.color: Theme.outlineVariant
                                Txt { anchors.centerIn: parent; text: index + 1; role: "caption"; weight: 700 }
                            }
                            Txt { anchors.verticalCenter: parent.verticalCenter; text: modelData; role: "bodySmall"; muted: true }
                        }
                    }
                }

                Txt {
                    width: parent.width
                    wrapMode: Text.WordWrap
                    role: "caption"
                    muted: true
                    visible: panel.state_ === "hosting"
                    text: qsTr("Code refreshes in %1:%2 · Works on this network")
                          .arg(Math.floor(panel.secondsLeft / 60)).arg(("0" + panel.secondsLeft % 60).slice(-2))
                }

                Button {
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.wifi
                    text: qsTr("Pair nearby instead")
                    onClicked: panel.showNearby = true
                }
            }
        }

        // ---- Nearby devices ----
        Column {
            width: parent.width
            spacing: 10
            visible: panel.showNearby && (panel.state_ === "hosting" || panel.state_ === "starting")

            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("On your phone, open NectarLink, tap “Pair a PC”, then “Pair nearby instead”. It shows up here. To pair another PC, open this on that PC too.")
            }
            Repeater {
                model: Pairing.nearby
                delegate: Rectangle {
                    required property var modelData
                    width: parent.width
                    height: 56
                    radius: Theme.radiusMd
                    color: Theme.tileColor
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.outlineVariant
                    Avatar {
                        id: deviceIcon
                        anchors.left: parent.left; anchors.leftMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        iconPath: Icons.phone
                    }
                    Txt {
                        anchors.left: deviceIcon.right; anchors.leftMargin: 12
                        anchors.right: pairButton.left; anchors.rightMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        text: modelData.name
                        role: "title"
                    }
                    Button {
                        id: pairButton
                        anchors.right: parent.right; anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        size: "sm"
                        text: qsTr("Pair")
                        onClicked: Pairing.pairNearby(modelData.id)
                    }
                }
            }
            Row {
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 8
                visible: Pairing.nearby.length === 0
                Spinner { width: 16; height: 16; anchors.verticalCenter: parent.verticalCenter }
                Txt { text: qsTr("Looking for devices…"); role: "bodySmall"; muted: true }
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                variant: "text"
                size: "sm"
                text: qsTr("Show the QR code")
                onClicked: panel.showNearby = false
            }
        }

        // ---- Working ----
        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 10
            visible: panel.state_ === "connecting" || panel.state_ === "confirmed"
            Spinner { width: 18; height: 18; anchors.verticalCenter: parent.verticalCenter }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                role: "body"
                text: panel.state_ === "connecting"
                      ? qsTr("Connecting to %1…").arg(Pairing.peerName)
                      : qsTr("Waiting for %1…").arg(Pairing.peerName)
            }
        }

        // ---- Code check ----
        Column {
            width: parent.width
            spacing: 16
            visible: panel.state_ === "comparing" || panel.state_ === "confirmed"
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("Make sure %1 shows the same code on its own screen. This keeps anyone else from pairing in between.")
                      .arg(Pairing.peerName.length > 0 ? Pairing.peerName : qsTr("your phone"))
            }
            CodeDigits { anchors.horizontalCenter: parent.horizontalCenter; code: Pairing.code }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                visible: panel.comparing && Pairing.peerKind.length > 0
                text: Pairing.peerKind === "pc"
                    ? qsTr("It says it's a PC. Once paired, it can send files and links here and share the clipboard.")
                    : qsTr("It says it's a phone or tablet. Once paired, it can send files and links here, share the clipboard, and control this PC's media, volume and power.")
            }
            Row {
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 10
                visible: panel.state_ === "comparing"
                Button { variant: "outline"; text: qsTr("They don't match"); onClicked: Pairing.confirm(false) }
                Button { objectName: "codesMatch"; enabled: panel.answerReady; text: qsTr("Codes match"); onClicked: Pairing.confirm(true) }
            }
        }

        // ---- Outcome ----
        Column {
            width: parent.width
            spacing: 12
            visible: panel.state_ === "paired" || panel.state_ === "failed"
            Avatar {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 56; height: 56
                emphasized: panel.state_ === "paired"
                iconPath: panel.state_ === "paired" ? Icons.check : Icons.warning
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "body"
                muted: panel.state_ === "failed"
                text: {
                    if (panel.state_ === "paired")
                        return Pairing.peerKind === "pc" ? qsTr("%1 is paired with this PC, as a PC.").arg(Pairing.peerName)
                            : Pairing.peerKind === "phone" ? qsTr("%1 is paired with this PC, as a phone or tablet.").arg(Pairing.peerName)
                            : qsTr("%1 is paired with this PC.").arg(Pairing.peerName)
                    switch (Pairing.failure) {
                    // From a device before 0.1.8, "They don't match" and Cancel look the same.
                    case "rejected": return qsTr("Pairing was cancelled or the codes didn't match, so nothing was paired. Try again.")
                    case "declined": return qsTr("Pairing was declined on one of the devices.")
                    case "cancelled": return qsTr("Pairing was cancelled on the other device.")
                    case "unreachable": return qsTr("Couldn't reach the phone. Make sure both devices are on the same network.")
                    case "not_pairing": return qsTr("The other device isn't ready to pair. Open its pairing screen, then try again.")
                    case "expired": return qsTr("The code expired.")
                    default: return qsTr("Something went wrong. Try again.")
                    }
                }
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: panel.state_ === "failed"
                text: qsTr("Try again")
                iconPath: Icons.refresh
                onClicked: { panel.showNearby = false; Pairing.start() }
            }
        }

        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: panel.cancellable && panel.state_ !== "paired"
            variant: "text"
            text: qsTr("Cancel")
            onClicked: panel.cancelled()
        }
    }
}
