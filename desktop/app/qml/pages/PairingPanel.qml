// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized

    // While a code shows, whether a phone could get in at all: from the phone
    // a closed firewall looks like nothing is there.
    readonly property bool hosting: running && state_ === "hosting"
    // Nobody joined for a while: worth saying what might be in the way.
    property bool waitedLong: false
    onHostingChanged: waitedLong = false
    readonly property string inTheWay: Pairing.blocker.length > 0 ? Pairing.blocker
        : waitedLong && Pairing.vpn.length > 0 ? "vpn" : ""
    // Asks before Windows' setting for that network is changed.
    property bool asksPrivate: false
    readonly property bool canMakePrivate: inTheWay === "public" && Pairing.publicNetwork.length > 0
    // About one network: another one is another question.
    readonly property string privateOne: canMakePrivate ? Pairing.publicNetwork : ""
    onPrivateOneChanged: asksPrivate = false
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

    // The code shows, or is about to.
    readonly property bool scanning: !showNearby && (state_ === "hosting" || state_ === "starting" || state_ === "idle")

    // What to do on the phone, a sentence to a line.
    component HowTo: Column {
        property int align: Text.AlignLeft
        spacing: 2
        Repeater {
            model: [qsTr("Open NectarLink on your phone and scan this code."), qsTr("Keep both on the same network.")]
            delegate: Txt {
                required property string modelData
                width: parent.width
                horizontalAlignment: parent.align
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: modelData
            }
        }
    }

    // The code, or a spinner in its place until it's there: nothing moves when it comes.
    component PairingCode: Item {
        id: codeRoom
        property real room: 224
        implicitWidth: qr.width; implicitHeight: qr.height
        QrCode {
            id: qr
            anchors.horizontalCenter: parent.horizontalCenter
            width: panel.state_ === "hosting" ? fitting(codeRoom.room) : codeRoom.room
            height: width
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
        id: content
        width: parent.width
        spacing: panel.compact ? 12 : 16
        Glides {}

        // ---- Header ----
        Item {
            width: parent.width
            // Not from the children's own `visible`: that's false while this one is.
            readonly property bool titled: !panel.compact || panel.state_ === "comparing" || panel.state_ === "paired" || panel.state_ === "failed" || panel.showNearby
            readonly property bool closable: panel.cancellable && panel.state_ !== "paired"
            // The title's height: the button is taller, and would push what follows away from it.
            height: titled ? title.implicitHeight : closeButton.height
            visible: titled || closable
            Txt {
                id: title
                objectName: "pairingTitle"
                anchors.verticalCenter: parent.verticalCenter
                anchors.horizontalCenter: parent.horizontalCenter
                width: parent.width - 2 * (closeButton.width + 8)
                horizontalAlignment: Text.AlignHCenter
                role: "displaySmall"
                size: 22
                wrapMode: Text.WordWrap
                visible: parent.titled
                text: {
                    switch (panel.state_) {
                    case "comparing": return qsTr("Check the code")
                    case "paired": return qsTr("Paired")
                    case "failed": return qsTr("Pairing didn't work")
                    default: return panel.showNearby ? qsTr("Pair nearby") : qsTr("Scan with your phone")
                    }
                }
            }
            IconButton {
                id: closeButton
                objectName: "pairingClose"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: parent.closable
                iconPath: Icons.close
                label: qsTr("Cancel")
                onClicked: panel.cancelled()
            }
        }

        // ---- QR code ----
        Column {
            width: parent.width
            spacing: 16
            visible: panel.scanning && !panel.compact
            // For a phone aimed at it, there and still at once.
            readonly property bool holdsStill: true

            HowTo { width: parent.width; align: Text.AlignHCenter }
            PairingCode { objectName: "pairingCode"; anchors.horizontalCenter: parent.horizontalCenter; room: 224 }
        }

        // ---- Compact horizontal QR layout (used in Walkthrough Step 4) ----
        Row {
            width: parent.width
            spacing: 24
            visible: panel.scanning && panel.compact
            readonly property bool holdsStill: true

            PairingCode { id: compactCode; anchors.verticalCenter: parent.verticalCenter; room: 172 }

            Column {
                width: Math.max(180, parent.width - compactCode.width - parent.spacing)
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8

                Txt {
                    width: parent.width
                    role: "title"
                    wrapMode: Text.WordWrap
                    text: qsTr("Scan with your phone")
                }
                HowTo { width: parent.width }
                Item { width: 1; height: 2 }
                Button {
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.wifi
                    text: qsTr("Pair nearby")
                    onClicked: panel.showNearby = true
                }
            }
        }

        // ---- A device that asks to pair ----
        // Under the code, so that stays where it is for a phone aimed at it.
        PairingNotice {
            objectName: "pairingAsk"
            width: parent.width
            visible: Pairing.asking && !panel.showNearby
            iconPath: Icons.phone
            emphasized: true
            strong: true
            text: qsTr("%1 wants to pair").arg(Pairing.askName.length > 0 ? Pairing.askName : qsTr("Another device"))
            IconButton { objectName: "pairingIgnore"; iconPath: Icons.close; label: qsTr("Ignore"); compact: true; onClicked: Pairing.ignoreAsk() }
            Button { objectName: "pairingCompare"; variant: "fill"; size: "sm"; text: qsTr("Compare codes"); onClicked: Pairing.compareAsk() }
        }

        // ---- What keeps phones out ----
        // Not beside a device that asks: that one got through.
        PairingNotice {
            objectName: "pairingBlocker"
            width: parent.width
            visible: panel.hosting && !panel.showNearby && !Pairing.asking && panel.inTheWay.length > 0
            iconPath: panel.inTheWay === "network" ? Icons.wifi : Icons.warning
            text: {
                switch (panel.inTheWay) {
                case "firewall":
                case "elsewhere": return qsTr("This PC's firewall may block your phone.")
                case "public": return panel.asksPrivate
                    ? qsTr("Set %1 to Private? That's for every app on this PC, and only right at home or at work. Windows asks for an administrator.").arg(Pairing.publicNetwork)
                    : qsTranslate("Doctor", "On public networks, other devices can't find this PC. If it's your home or work network, set it to Private.")
                case "network": return qsTr("This PC isn't on a network. Connect it to the same Wi-Fi or router as your phone.")
                case "vpn": return qsTr("Phone can't connect? A VPN is on (%1). Turn it off while you pair.").arg(Pairing.vpn)
                default: return ""
                }
            }
            Button {
                objectName: "pairingAllow"
                visible: panel.inTheWay === "firewall"
                enabled: !Pairing.reachBusy
                variant: "fill"
                size: "sm"
                text: qsTr("Allow")
                onClicked: Pairing.allowInFirewall()
            }
            Button {
                objectName: "pairingPrivateCancel"
                visible: panel.asksPrivate
                variant: "tonal"
                size: "sm"
                text: qsTr("Cancel")
                onClicked: panel.asksPrivate = false
            }
            Button {
                objectName: "pairingPrivate"
                visible: panel.canMakePrivate
                enabled: !Pairing.reachBusy
                variant: "fill"
                size: "sm"
                text: qsTr("Set to Private")
                onClicked: {
                    if (panel.asksPrivate)
                        Pairing.makePrivate()
                    panel.asksPrivate = !panel.asksPrivate
                }
            }
            Button {
                objectName: "pairingNetworkSettings"
                visible: panel.inTheWay === "public" && !panel.canMakePrivate
                variant: "fill"
                size: "sm"
                text: qsTranslate("DoctorSheet", "Open settings")
                onClicked: Diagnostics.doctorFix("network-settings")
            }
            // Linux, on a network NectarLink's own rules aren't for: allowing it again does nothing.
            Button {
                objectName: "pairingFirewallSettings"
                visible: panel.inTheWay === "elsewhere"
                variant: "fill"
                size: "sm"
                text: qsTranslate("DoctorSheet", "Open settings")
                onClicked: Diagnostics.doctorFix("firewall-settings")
            }
        }

        // ---- Other ways ----
        // Two of one width and height, whatever the language.
        Row {
            objectName: "pairingOtherWays"
            width: parent.width
            spacing: 8
            visible: panel.scanning && !panel.compact
            readonly property real each: (width - spacing) / 2
            readonly property real tallest: Math.max(nearbyButton.implicitHeight, installButton.implicitHeight)
            Button {
                id: nearbyButton
                width: parent.each; height: parent.tallest
                variant: "tonal"
                size: "sm"
                wraps: true
                iconPath: Icons.wifi
                text: qsTr("Pair nearby")
                onClicked: panel.showNearby = true
            }
            // For phones where installing from a browser is blocked, or simply easier.
            Button {
                id: installButton
                objectName: "pairingInstall"
                width: parent.each; height: parent.tallest
                variant: "tonal"
                size: "sm"
                wraps: true
                iconPath: Icons.usb
                text: qsTranslate("WalkthroughPage", "Install over USB")
                onClicked: {
                    AppController.triggerHighlight("settings:install_phone")
                    // The page opens under this window.
                    panel.cancelled()
                }
            }
        }

        // ---- Nearby devices ----
        Column {
            width: parent.width
            spacing: 10
            visible: panel.showNearby && (panel.state_ === "hosting" || panel.state_ === "starting")
            Glides {}

            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: qsTr("During setup on your phone, pick this PC under “Nearby PCs”. After setup, tap “Pair a PC”, then “Pair nearby instead”. For a PC, open this page there too.")
            }
            Repeater {
                model: SyncModel { rows: Pairing.nearby }
                delegate: Rectangle {
                    required property string json
                    readonly property var modelData: JSON.parse(json)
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
                variant: "tonal"
                size: "sm"
                iconPath: Icons.qr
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
            // The code is there to be read, not to be waited for.
            readonly property bool holdsStill: true
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("Does %1 show the same code? If not, don't pair. Someone else may be trying to connect.")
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
                width: Math.min(parent.width, 432)
                spacing: 8
                visible: panel.state_ === "comparing"
                readonly property real each: (width - spacing) / 2
                readonly property real tallest: Math.max(noMatch.implicitHeight, match.implicitHeight)
                Button {
                    id: noMatch
                    width: parent.each; height: parent.tallest
                    variant: "outline"
                    wraps: true
                    text: qsTr("They don't match")
                    onClicked: Pairing.confirm(false)
                }
                Button {
                    id: match
                    objectName: "codesMatch"
                    width: parent.each; height: parent.tallest
                    wraps: true
                    enabled: panel.answerReady
                    text: qsTr("Codes match")
                    onClicked: Pairing.confirm(true)
                }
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
                        return qsTr("%1 is paired.").arg(Pairing.peerName)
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
    }
}
