// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// "iPhone over Bluetooth (Preview)": sets one iPhone up (find it, compare a
// number, allow it on the iPhone, test) and says afterwards how it stands,
// with what to do about it. Opened by IphoneBluetooth.open(device).
Sheet {
    id: sheet
    objectName: "iphoneBluetoothSheet"
    cardWidth: 500

    readonly property string device: IphoneBluetooth.shown
    readonly property string name: {
        if (DeviceList.revision < 0) return ""
        const row = DeviceList.rowOf(device)
        return row >= 0 ? DeviceList.deviceNameAt(row) : qsTr("this iPhone")
    }
    // How the bridge stands; null when it isn't set up.
    readonly property var bridge: {
        void IphoneBluetooth.revision
        return parsed(device.length > 0 ? IphoneBluetooth.view(device) : "")
    }
    // The setup going on for this iPhone, if one is.
    readonly property var setup: {
        const s = parsed(IphoneBluetooth.setup)
        return s && s.device === device ? s : null
    }
    readonly property string step: setup ? setup.step : ""
    function parsed(json) {
        try { return json.length > 0 ? JSON.parse(json) : null } catch (e) { return null }
    }

    readonly property bool connected: bridge !== null && (bridge.status === "connected" || bridge.status === "noNotifications")
    // It never gave a notification: what's left to do on the iPhone shows.
    readonly property bool untested: bridge !== null && !bridge.worked && !bridge.heard

    // The state in one sentence, and what to do about it.
    readonly property var words: {
        const b = bridge
        if (!b) return ({ title: "", hint: "" })
        switch (b.status) {
        case "noBluetooth":
            return { title: qsTr("This PC has no Bluetooth."), hint: qsTr("A small USB Bluetooth adapter adds it.") }
        case "bluetoothOff":
            return { title: qsTr("Bluetooth is off on this PC."), hint: qsTr("Turn it on and %1 connects by itself.").arg(name) }
        case "notPaired":
            return { title: qsTr("%1 isn't paired with this PC anymore.").arg(name),
                     hint: qsTr("Pair it again. If this PC is still in the iPhone's Bluetooth list, remove it there first.") }
        case "away":
            return { title: qsTr("%1 isn't in range, or its Bluetooth is off.").arg(name),
                     hint: qsTr("It connects by itself when it's back.") }
        case "noNotifications":
            return { title: qsTr("%1 is connected but shows no notifications.").arg(name),
                     hint: qsTr("Remove the pairing on both sides, then pair again. On the iPhone: Settings › Bluetooth, ⓘ next to this PC, Forget This Device.") }
        case "connected":
            if (b.notifications === "blocked")
                return { title: qsTr("%1 doesn't allow this PC its notifications yet.").arg(name), hint: "" }
            if (b.notifications !== "on")
                return { title: qsTr("Connected. Looking for its notifications."), hint: "" }
            return untested ? { title: qsTr("Connected. No notification has come yet."), hint: "" }
                            : { title: qsTr("Connected. Notifications come in."), hint: "" }
        }
        return { title: qsTr("Connecting."), hint: "" }
    }
    // Its texts, contacts and calls: null while that's off.
    readonly property var texts: bridge && bridge.texts ? bridge.texts : null
    readonly property bool textsBlocked: texts !== null && (texts.texts === "blocked" || texts.calls === "blocked")
    readonly property string textsWords: {
        if (texts === null)
            return qsTr("Read and send its recent texts on this PC, and see its contacts and calls. Group texts, pictures and older texts stay on the iPhone.")
        if (textsBlocked)
            return qsTr("On the iPhone, in Settings › Bluetooth, tap ⓘ next to this PC and turn on Show Notifications and Sync Contacts. Then press Try now here.")
        if (texts.texts === "on" || texts.calls === "on")
            return texts.here ? qsTr("On. Texts are in Messages, calls and contacts in Calls.") : qsTr("On. It connects by itself when the iPhone is near.")
        return qsTr("Asking the iPhone. It may ask you to allow it.")
    }
    // Its calls through this PC: null while that's off.
    readonly property var calls: bridge && bridge.calls ? bridge.calls : null
    readonly property string callsWords: {
        if (calls === null)
            return qsTr("Dial, answer and talk through this PC's speakers and microphone. Your iPhone's calls then sound here whenever it's in range.")
        if (calls.calls === "blocked")
            return qsTr("This PC's sound system can't do it. It needs PipeWire 1.4 or later.")
        if (calls.calls !== "on")
            return qsTr("Connecting. If it takes long, turn Bluetooth off and on again on the iPhone.")
        return calls.here ? qsTr("On. Calls ring and sound on this PC.") : qsTr("On. It connects by itself when the iPhone is near.")
    }
    readonly property bool showsSteps: connected && bridge.status === "connected"
        && (untested || bridge.notifications === "blocked")

    function reasonText(reason) {
        switch (reason) {
        case "bluetooth": return qsTr("This PC's Bluetooth is off or missing. Turn it on and try again.")
        case "declined": return qsTr("The pairing was declined, or the numbers didn't match.")
        case "timedOut": return qsTr("Nobody answered in time.")
        case "notFound": return qsTr("The iPhone wasn't found. Keep its Settings › Bluetooth page open and stay near.")
        case "knownThere": return qsTr("The iPhone still has this PC in its Bluetooth list. Remove it there, then try again.")
        }
        return qsTr("Pairing didn't work. Pair it in your system's Bluetooth settings, then choose it here.")
    }

    onDeviceChanged: opened = device.length > 0
    Component.onCompleted: opened = device.length > 0
    onDismissed: IphoneBluetooth.close()

    // Phone Link can be closed or started while this is open.
    Timer {
        interval: 5000
        repeat: true
        running: sheet.opened
        onTriggered: IphoneBluetooth.checkPhoneLink()
    }

    component Step: Row {
        property int number
        property string words
        width: parent ? parent.width : 0
        spacing: 12
        Rectangle {
            width: 24; height: 24
            radius: Theme.graphite ? Theme.radiusSm : 12
            color: Theme.graphite ? "transparent" : Theme.secondaryContainer
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            Txt {
                anchors.centerIn: parent
                role: "caption"
                text: String(parent.parent.number)
                color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
            }
        }
        Txt {
            width: parent.width - 36
            anchors.verticalCenter: parent.verticalCenter
            wrapMode: Text.WordWrap
            text: parent.words
        }
    }

    // What works, one line each.
    component Part: Row {
        id: part
        property string title
        property string state
        spacing: 8
        StatusDot { anchors.verticalCenter: parent.verticalCenter; online: part.state === "on" }
        Txt {
            role: "bodySmall"
            text: part.state === "on" ? part.title : part.title + " · " + (part.state === "blocked" ? qsTr("not allowed yet") : qsTr("not there yet"))
            muted: part.state !== "on"
        }
    }

    Column {
        width: parent.width
        spacing: 16

        Row {
            width: parent.width
            spacing: 10
            Txt {
                id: heading
                width: Math.min(implicitWidth, parent.width - preview.width - 10)
                role: "headline"
                wrapMode: Text.WordWrap
                text: qsTr("iPhone over Bluetooth")
            }
            StatusChip {
                id: preview
                anchors.verticalCenter: parent.verticalCenter
                kind: "limited"
                text: qsTr("Preview")
            }
        }

        // ---- Not set up, and nothing going on ----
        Column {
            objectName: "intro"
            visible: sheet.bridge === null && sheet.setup === null
            width: parent.width
            spacing: 12
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                text: qsTr("See %1's notifications, calls, music and battery on this PC, without opening NectarLink on it.").arg(sheet.name)
            }
            Txt {
                objectName: "limits"
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Bluetooth can't do everything: no replies to notifications, no pictures, and a call's sound stays on the iPhone. It reaches about a room or two, and what came while the iPhone was away shows only if it's still there. Anyone who sees this PC's screen can read them.")
            }
            Step { number: 1; words: qsTr("On the iPhone, open Settings › Bluetooth and leave that page open.") }
            Step { number: 2; words: qsTr("Press Find the iPhone here, and choose it.") }
        }

        // ---- Setting it up ----
        Column {
            objectName: "looking"
            visible: sheet.step === "looking"
            width: parent.width
            spacing: 10
            Row {
                width: parent.width
                spacing: 10
                Spinner { anchors.verticalCenter: parent.verticalCenter }
                Txt {
                    width: parent.width - 30
                    wrapMode: Text.WordWrap
                    text: qsTr("Looking for phones near this PC")
                }
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Keep Settings › Bluetooth open on the iPhone.")
            }
            ListView {
                objectName: "foundPhones"
                width: parent.width
                height: Math.min(contentHeight, 220)
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: sheet.step === "looking" ? sheet.setup.phones : []
                delegate: ListRow {
                    id: found
                    required property var modelData
                    width: ListView.view.width
                    iconPath: StrokeIcons.settingsPhone
                    title: modelData.name.length > 0 ? modelData.name : modelData.address
                    description: modelData.paired ? qsTr("Paired with this PC already") : ""
                    Button {
                        objectName: "choose:" + found.modelData.address
                        variant: "tonal"
                        size: "sm"
                        text: qsTr("Choose")
                        Accessible.name: qsTr("Choose %1").arg(found.title)
                        onClicked: IphoneBluetooth.choose(found.modelData.address)
                    }
                }
            }
        }
        Row {
            objectName: "pairing"
            visible: sheet.step === "pairing"
            width: parent.width
            spacing: 10
            Spinner { anchors.verticalCenter: parent.verticalCenter }
            Txt {
                width: parent.width - 30
                wrapMode: Text.WordWrap
                text: qsTr("Pairing. Tap Pair on the iPhone when it asks.")
            }
        }
        Column {
            objectName: "code"
            visible: sheet.step === "code"
            width: parent.width
            spacing: 14
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                text: digits.visible ? qsTr("Does the iPhone show this number?") : qsTr("Pair with this iPhone?")
            }
            CodeDigits {
                id: digits
                anchors.horizontalCenter: parent.horizontalCenter
                visible: code.length > 0
                code: sheet.setup ? sheet.setup.code : ""
            }
        }
        Txt {
            objectName: "failed"
            visible: sheet.step === "failed"
            width: parent.width
            wrapMode: Text.WordWrap
            text: sheet.reasonText(sheet.setup ? sheet.setup.reason : "")
        }

        // ---- How it stands ----
        Column {
            objectName: "status"
            visible: sheet.bridge !== null && sheet.setup === null
            width: parent.width
            spacing: 12
            Row {
                width: parent.width
                spacing: 10
                StatusDot { id: dot; y: (statusTitle.height / statusTitle.lineCount - height) / 2; online: sheet.connected && sheet.bridge.status === "connected" && !sheet.untested }
                Column {
                    width: parent.width - dot.width - 10
                    spacing: 4
                    Txt { id: statusTitle; objectName: "statusTitle"; width: parent.width; wrapMode: Text.WordWrap; text: sheet.words.title }
                    Txt {
                        objectName: "statusHint"
                        visible: text.length > 0
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: sheet.words.hint
                    }
                }
            }
            Flow {
                visible: sheet.connected
                width: parent.width
                spacing: 16
                Part { title: qsTr("Notifications and calls"); state: sheet.bridge ? sheet.bridge.notifications : "" }
                Part { title: qsTr("Music"); state: sheet.bridge ? sheet.bridge.media : "" }
                Part {
                    title: sheet.bridge && sheet.bridge.level !== null && sheet.bridge.level !== undefined
                        ? qsTr("Battery %1%").arg(sheet.bridge.level) : qsTr("Battery")
                    state: sheet.bridge ? sheet.bridge.battery : ""
                }
            }
            Column {
                objectName: "phoneSteps"
                visible: sheet.showsSteps
                width: parent.width
                spacing: 10
                Step { number: 1; words: qsTr("On the iPhone, in Settings › Bluetooth, tap ⓘ next to this PC and turn on Share System Notifications. If it isn't there, wait a minute.") }
                Step { number: 2; words: qsTr("In Settings › Notifications, set Show Previews to Always. Otherwise a locked iPhone keeps the words to itself.") }
                Step { number: 3; words: qsTr("Test it: have someone send you a message. It shows here within seconds.") }
            }
        }

        // ---- Its texts, contacts and recent calls ----
        Row {
            objectName: "textsRow"
            visible: sheet.bridge !== null && sheet.setup === null
            width: parent.width
            spacing: 12
            Column {
                width: parent.width - textsToggle.width - 12
                spacing: 4
                Txt { width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Texts, contacts and recent calls") }
                Txt {
                    objectName: "textsWords"
                    width: parent.width
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                    text: sheet.textsWords
                }
            }
            Toggle {
                id: textsToggle
                objectName: "textsToggle"
                anchors.verticalCenter: parent.verticalCenter
                checked: sheet.texts !== null
                label: qsTr("Texts, contacts and recent calls")
                onToggled: (on) => IphoneBluetooth.setTexts(sheet.device, on)
            }
        }

        // ---- Its calls through this PC ----
        Row {
            objectName: "callsRow"
            visible: sheet.bridge !== null && sheet.setup === null && Boolean(sheet.bridge.canCall)
            width: parent.width
            spacing: 12
            Column {
                width: parent.width - callsToggle.width - 12
                spacing: 4
                Txt { width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Calls through this PC") }
                Txt {
                    objectName: "callsWords"
                    width: parent.width
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                    text: sheet.callsWords
                }
            }
            Toggle {
                id: callsToggle
                objectName: "callsToggle"
                anchors.verticalCenter: parent.verticalCenter
                checked: sheet.calls !== null
                label: qsTr("Calls through this PC")
                onToggled: (on) => IphoneBluetooth.setCalls(sheet.device, on)
            }
        }

        Button {
            objectName: "systemSettings"
            visible: sheet.step === "failed" || (sheet.setup === null && sheet.bridge !== null
                && (sheet.bridge.status === "bluetoothOff" || sheet.bridge.status === "noNotifications"))
            variant: "tonal"
            size: "sm"
            iconPath: Icons.bluetooth
            text: qsTr("Bluetooth settings")
            onClicked: IphoneBluetooth.openSystemSettings()
        }

        // Phone Link: the user's to close, never ours.
        Rectangle {
            objectName: "phoneLink"
            visible: IphoneBluetooth.phoneLink
            width: parent.width
            height: phoneLinkColumn.implicitHeight + 24
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            Column {
                id: phoneLinkColumn
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.margins: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Txt {
                    width: parent.width
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    text: qsTr("Phone Link is running and may interrupt the connection. You can close it and turn off its start with Windows.")
                }
                Button {
                    objectName: "openStartup"
                    variant: "text"
                    size: "sm"
                    text: qsTr("Open its startup setting")
                    onClicked: IphoneBluetooth.openStartupSettings()
                }
            }
        }
    }

    footer: Item {
        anchors.fill: parent
        Button {
            objectName: "bluetoothRemove"
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            variant: "text"
            visible: sheet.bridge !== null && sheet.setup === null
            text: qsTr("Turn off")
            onClicked: IphoneBluetooth.remove(sheet.device)
        }
        Row {
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Button {
                objectName: "bluetoothClose"
                variant: "text"
                text: sheet.setup !== null ? qsTr("Cancel") : qsTr("Close")
                visible: sheet.step !== "code"
                onClicked: sheet.setup !== null ? IphoneBluetooth.stopLooking() : IphoneBluetooth.close()
            }
            Button {
                objectName: "bluetoothRetry"
                variant: "tonal"
                visible: sheet.setup === null && sheet.bridge !== null
                    && (sheet.bridge.status === "away" || sheet.showsSteps || sheet.textsBlocked)
                text: qsTr("Try now")
                onClicked: IphoneBluetooth.retry()
            }
            Button {
                objectName: "bluetoothFind"
                visible: sheet.step === "failed" || (sheet.setup === null && (sheet.bridge === null
                    || sheet.bridge.status === "notPaired" || sheet.bridge.status === "noNotifications"))
                text: sheet.step === "failed" ? qsTr("Try again") : sheet.bridge === null ? qsTr("Find the iPhone") : qsTr("Pair again")
                onClicked: IphoneBluetooth.look(sheet.device)
            }
            Button {
                objectName: "codeDiffers"
                variant: "text"
                visible: sheet.step === "code"
                text: digits.visible ? qsTr("It's another number") : qsTr("Cancel")
                onClicked: IphoneBluetooth.answer(false)
            }
            Button {
                objectName: "codeSame"
                visible: sheet.step === "code"
                // The question may have come up under the pointer.
                armAfterMs: 500
                text: digits.visible ? qsTr("Same number") : qsTr("Pair")
                onClicked: IphoneBluetooth.answer(true)
            }
        }
    }
}
